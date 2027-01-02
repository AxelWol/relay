use crate::*;
use chrono::{DateTime, Utc};
use hmac::{Hmac, KeyInit, Mac};
use relay_crypto::{primitives, random, totp};
use relay_proto::*;
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, Row, postgres::PgRow, types::Json};
use uuid::Uuid;

pub const SESSION_DAYS: i32 = 30;
pub const MAX_KEY_PACKAGES: i64 = 100;
/// Key packages are valid for 84 days. Devices replace them after this time…
const RENEW_KEYS_DAYS: i32 = 60;
/// … and nobody gets one that is older than this.
const USE_KEYS_DAYS: i32 = 83;
/// With fewer single-use ones than this, a device sends new ones.
pub const FEW_KEYS: i64 = 20;

#[derive(Debug, Clone)]
pub struct User {
    pub id: Uuid,
    pub info: UserInfo,
}

#[derive(Debug, Clone)]
pub struct Session {
    pub user: User,
    pub device: Option<DeviceId>,
    pub token_hash: Vec<u8>,
}

#[derive(Debug)]
pub enum LoginOutcome {
    Ok { user: Box<User>, sealed_account_key: B64, sealed_identity: B64, identity_key: B64 },
    /// Same answer for unknown users and wrong passwords. `warn`: the owner should hear of it.
    Denied { warn: Option<Uuid> },
    TotpNeeded,
    Locked,
}

pub fn token_hash(token: &str) -> Vec<u8> {
    Sha256::digest(token.as_bytes()).to_vec()
}
pub(crate) fn avatar(r: &PgRow) -> Result<Option<Avatar>> {
    Ok(r.try_get::<Option<&str>, _>("avatar")?.and_then(|a| a.parse().ok()))
}

pub fn new_token() -> String {
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    URL_SAFE_NO_PAD.encode(random(32))
}

impl Store {
    pub(crate) fn mac(&self, purpose: &str, data: &[&[u8]]) -> Vec<u8> {
        let mut m = Hmac::<Sha256>::new_from_slice(self.mac_key.as_bytes()).expect("any key length works");
        m.update(&primitives::encode(&[purpose.as_bytes()]));
        m.update(&primitives::encode(data));
        m.finalize().into_bytes().to_vec()
    }

    pub(crate) fn user_row(&self, r: &PgRow) -> Result<User> {
        Ok(User {
            id: r.try_get("id")?,
            info: UserInfo {
                user: self.addr(r.try_get("username")?)?,
                display_name: r.try_get("display_name")?,
                role: parse(r.try_get("role")?)?,
                deactivated: r.try_get("deactivated")?,
                avatar: avatar(r)?,
            },
        })
    }

    pub(crate) async fn insert_credential(&self, c: &mut PgConnection, user: Uuid, s: &CredentialSetup) -> Result<()> {
        if s.auth_key.0.len() != 32 || s.salt.0.len() != 32 || !s.kdf.acceptable() || s.label.len() > 512 {
            return Err(StoreError::invalid("invalid sign-in method"));
        }
        let sealed = primitives::seal(&self.seal_key, &[b"credential", user.as_bytes()], &s.sealed_account_key.0);
        sqlx::query("INSERT INTO credentials (id,user_id,kind,label,salt,kdf,auth_mac,sealed_key) VALUES ($1,$2,$3,$4,$5,$6,$7,$8)")
            .bind(Uuid::now_v7()).bind(user).bind(s.kind.as_str()).bind(&s.label).bind(&s.salt.0).bind(Json(s.kdf))
            .bind(self.mac("auth", &[user.as_bytes(), &s.auth_key.0])).bind(sealed)
            .execute(c).await?;
        Ok(())
    }

    /// Creates an account. Without `open`, a valid invitation is needed.
    pub async fn register(&self, r: &RegisterRequest, open: Registration) -> Result<User> {
        let addr = self.addr(&r.username)?;
        let name = clean_name(&r.display_name).unwrap_or_else(|| addr.name().to_owned());
        if !r.credentials.iter().any(|c| c.kind == CredentialKind::RecoveryCode) || r.credentials.len() < 2 || r.credentials.len() > 5 {
            return Err(StoreError::invalid("an account needs a sign-in method and a recovery code"));
        }
        if r.device.certificate.user != addr || r.device.certificate.device != r.device.id || r.device.certificate.identity_key != r.identity_key {
            return Err(StoreError::invalid("the device certificate does not match the account"));
        }
        if [WELCOME_BOT, SYSTEM].contains(&addr.name()) {
            return Err(StoreError::Conflict("this username is taken".into()));
        }
        let mut tx = self.pool.begin().await?;
        let (role, team, group) = match &r.invite {
            Some(token) => {
                let row = sqlx::query("UPDATE invites SET uses_left = uses_left - 1 WHERE token_hash = $1 AND uses_left > 0 AND expires_at > now() RETURNING role, team_id, group_id")
                    .bind(token_hash(token)).fetch_optional(&mut *tx).await?
                    .ok_or(StoreError::Forbidden("this invitation is not valid any more"))?;
                (parse::<ServerRole>(row.try_get("role")?)?, row.try_get::<Option<Uuid>, _>("team_id")?, row.try_get::<Option<Uuid>, _>("group_id")?)
            }
            None if open == Registration::Member => (ServerRole::Member, None, None),
            None if open == Registration::Newcomer => (ServerRole::Newcomer, None, None),
            None => return Err(StoreError::Forbidden("an invitation is needed to join this server")),
        };
        let id = Uuid::new_v4();
        let n = sqlx::query("INSERT INTO users (id,username,display_name,role,identity_key,sealed_identity,org_recovery) VALUES ($1,$2,$3,$4,$5,$6,$7) ON CONFLICT (username) DO NOTHING")
            .bind(id).bind(addr.name()).bind(&name).bind(role.as_str()).bind(&r.identity_key.0).bind(&r.sealed_identity.0)
            .bind(r.org_recovery.as_ref().map(|b| &b.0)).execute(&mut *tx).await?.rows_affected();
        if n == 0 {
            return Err(StoreError::Conflict("this username is taken".into()));
        }
        for c in &r.credentials {
            self.insert_credential(&mut tx, id, c).await?;
        }
        if let Some(t) = team {
            sqlx::query("INSERT INTO team_members (team_id,user_id,role,own_role) VALUES ($1,$2,'member','member')").bind(t).bind(id).execute(&mut *tx).await?;
        }
        insert_device(&mut tx, id, &r.device).await?;
        if let Some(g) = group {
            self.join_groups(&mut tx, &[g], &[id], &addr).await?;
        }
        if matches!(role, ServerRole::Member | ServerRole::Admin) {
            self.join_default_groups(&mut tx, &[id]).await?;
        }
        tx.commit().await?;
        Ok(User { id, info: UserInfo { user: addr, display_name: name, role, deactivated: false, avatar: None } })
    }

    pub async fn user(&self, username: &str) -> Result<User> {
        let r = sqlx::query("SELECT id,username,display_name,role,deactivated,avatar FROM users WHERE username = $1 AND NOT erased")
            .bind(username).fetch_optional(&self.pool).await?.ok_or(StoreError::NotFound)?;
        self.user_row(&r)
    }

    pub async fn users(&self, query: &str, limit: i64) -> Result<Vec<User>> {
        let like = format!("%{}%", query.replace(['\\', '%', '_'], ""));
        sqlx::query("SELECT id,username,display_name,role,deactivated,avatar FROM users WHERE NOT erased AND (username ILIKE $1 OR display_name ILIKE $1) ORDER BY username LIMIT $2")
            .bind(like).bind(limit).fetch_all(&self.pool).await?.iter().map(|r| self.user_row(r)).collect()
    }

    /// People as `viewer` may see them: the picture and who administers the server only with a
    /// common channel or team, unless somebody shows them to everybody.
    pub async fn people(&self, viewer: &User, query: &str, limit: i64) -> Result<Vec<UserInfo>> {
        let like = format!("%{}%", query.replace(['\\', '%', '_'], ""));
        sqlx::query("SELECT id,username,display_name,role,deactivated,avatar, (id = $3 OR coalesce(privacy->>'profile', $4) = 'everybody'
                 OR EXISTS (SELECT 1 FROM channel_members m JOIN channel_members n USING (channel_id) WHERE m.member = '@' || username || ':' || $5 AND n.member = $6)
                 OR EXISTS (SELECT 1 FROM team_members m JOIN team_members n USING (team_id) WHERE m.user_id = users.id AND n.user_id = $3)) AS known
             FROM users WHERE NOT erased AND NOT deactivated AND (username ILIKE $1 OR display_name ILIKE $1) ORDER BY username <> $7, username LIMIT $2")
            .bind(like).bind(limit).bind(viewer.id).bind(self.usual_privacy().profile.as_str()).bind(&self.server).bind(viewer.info.user.to_string()).bind(query).fetch_all(&self.pool).await?.iter().map(|r| {
                let i = self.user_row(r)?.info;
                Ok(if r.try_get("known")? { i } else { UserInfo { avatar: None, role: if i.role == ServerRole::Admin { ServerRole::Member } else { i.role }, ..i } })
            }).collect()
    }

    /// One person as `viewer` may see them. Guests find only people they have something to do with.
    pub async fn person(&self, viewer: &User, username: &str) -> Result<Profile> {
        let info = self.people(viewer, username, 1000).await?.into_iter().find(|i| i.user.name() == username).ok_or(StoreError::NotFound)?;
        let (since, known): (DateTime<Utc>, bool) = sqlx::query_as("SELECT date_trunc('day', created_at, 'UTC'), username = $2 OR EXISTS (SELECT 1 FROM channel_members m JOIN channel_members n USING (channel_id) WHERE m.member = '@' || username || ':' || $3 AND n.member = '@' || $2 || ':' || $3) FROM users WHERE username = $1")
            .bind(username).bind(viewer.info.user.name()).bind(&self.server).fetch_one(&self.pool).await?;
        if viewer.info.role.is_limited() && !known { return Err(StoreError::NotFound); }
        Ok(Profile { user: info, since: Some(since) })
    }

    /// What a client needs to derive its keys. Unknown users get plausible, stable answers so the
    /// response does not reveal who has an account.
    pub async fn prelogin(&self, username: &str) -> Result<PreloginResponse> {
        let rows = sqlx::query("SELECT kind,label,salt,kdf FROM credentials c JOIN users u ON u.id = c.user_id WHERE username = $1 AND NOT deactivated AND NOT erased ORDER BY kind")
            .bind(username).fetch_all(&self.pool).await?;
        let mut credentials = rows.iter().map(|r| Ok(PreloginCredential {
            kind: parse(r.try_get("kind")?)?,
            label: r.try_get("label")?,
            salt: r.try_get::<Vec<u8>, _>("salt")?.into(),
            kdf: r.try_get::<Json<KdfParams>, _>("kdf")?.0,
        })).collect::<Result<Vec<_>>>()?;
        if credentials.is_empty() {
            credentials = [CredentialKind::Password, CredentialKind::RecoveryCode].map(|kind| PreloginCredential {
                kind, label: String::new(), kdf: KdfParams::default(),
                salt: self.mac("fake salt", &[username.as_bytes(), kind.as_str().as_bytes()]).into(),
            }).into();
        }
        Ok(PreloginResponse { credentials })
    }

    /// `network`: where the attempt comes from. Somebody who guesses in one network does not lock
    /// the owner out in another. Names that nobody has get the same answers after the same work.
    pub async fn login(&self, r: &LoginRequest, network: &str) -> Result<LoginOutcome> {
        let name = r.username.to_ascii_lowercase();
        let mut tx = self.pool.begin().await?;
        let tries = self.tries(&mut tx, &name, network).await?;
        if tries.locked {
            tx.commit().await?;
            return Ok(LoginOutcome::Locked);
        }
        let u = sqlx::query("SELECT * FROM users WHERE username = $1 AND NOT erased FOR UPDATE").bind(&name).fetch_optional(&mut *tx).await?;
        let id: Uuid = u.as_ref().map_or(Ok(Uuid::nil()), |u| u.try_get("id"))?;
        let mac = self.mac("auth", &[id.as_bytes(), &r.auth_key.0]);
        let creds = sqlx::query("SELECT auth_mac, sealed_key FROM credentials WHERE user_id = $1 AND kind = $2")
            .bind(id).bind(r.kind.as_str()).fetch_all(&mut *tx).await?;
        let mut hit: Option<Vec<u8>> = None;
        for c in &creds {
            if primitives::constant_time_eq(&c.try_get::<Vec<u8>, _>("auth_mac")?, &mac) {
                hit = Some(c.try_get("sealed_key")?);
            }
        }
        let Some((u, hit)) = u.zip(hit) else {
            let warn = self.tried_wrong(&mut tx, &tries).await?.then_some(id).filter(|i| !i.is_nil());
            tx.commit().await?;
            return Ok(LoginOutcome::Denied { warn });
        };
        let mut denied = u.try_get("deactivated")?;
        let mut totp_step: i64 = u.try_get("totp_last_step")?;
        if !denied && let Some(sealed) = u.try_get::<Option<Vec<u8>>, _>("totp_secret")? {
            let Some(code) = &r.totp else {
                tx.commit().await?;
                return Ok(LoginOutcome::TotpNeeded);
            };
            let secret = self.open_totp(id, &sealed)?;
            match totp::verify(&secret, code, Utc::now().timestamp() as u64, totp_step as u64) {
                Some(s) => totp_step = s as i64,
                None => denied = true,
            }
        }
        if denied {
            let warn = self.tried_wrong(&mut tx, &tries).await?.then_some(id);
            tx.commit().await?;
            return Ok(LoginOutcome::Denied { warn });
        }
        self.tried_right(&mut tx, &tries).await?;
        sqlx::query("UPDATE users SET totp_last_step = $2 WHERE id = $1").bind(id).bind(totp_step).execute(&mut *tx).await?;
        tx.commit().await?;
        let sealed = primitives::open(&self.seal_key, &[b"credential", id.as_bytes()], &hit)
            .map_err(|_| StoreError::Corrupt("sealed account key; is this the right server key?".into()))?;
        Ok(LoginOutcome::Ok {
            user: Box::new(self.user_row(&u)?),
            sealed_account_key: sealed.to_vec().into(),
            sealed_identity: u.try_get::<Vec<u8>, _>("sealed_identity")?.into(),
            identity_key: u.try_get::<Vec<u8>, _>("identity_key")?.into(),
        })
    }

    /// Confirms a sensitive action by asking for the sign-in secret again.
    pub async fn check_secret(&self, user: Uuid, kind: CredentialKind, auth_key: &B64) -> Result<bool> {
        let mac = self.mac("auth", &[user.as_bytes(), &auth_key.0]);
        let rows = sqlx::query("SELECT auth_mac FROM credentials WHERE user_id = $1 AND kind = $2").bind(user).bind(kind.as_str()).fetch_all(&self.pool).await?;
        let mut ok = false;
        for r in rows {
            ok |= primitives::constant_time_eq(&r.try_get::<Vec<u8>, _>("auth_mac")?, &mac);
        }
        Ok(ok)
    }

    /// Adds a sign-in method, or replaces the password or recovery code. Other sessions end.
    pub async fn set_credential(&self, s: &Session, c: &CredentialSetup) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        if c.kind != CredentialKind::Passkey {
            sqlx::query("DELETE FROM credentials WHERE user_id = $1 AND kind = $2").bind(s.user.id).bind(c.kind.as_str()).execute(&mut *tx).await?;
        } else {
            let n: i64 = sqlx::query_scalar("SELECT count(*) FROM credentials WHERE user_id = $1").bind(s.user.id).fetch_one(&mut *tx).await?;
            if n >= 10 {
                return Err(StoreError::invalid("there are already ten sign-in methods"));
            }
        }
        self.insert_credential(&mut tx, s.user.id, c).await?;
        if c.kind == CredentialKind::Password || c.kind == CredentialKind::RecoveryCode {
            sqlx::query("DELETE FROM sessions WHERE user_id = $1 AND token_hash <> $2").bind(s.user.id).bind(&s.token_hash).execute(&mut *tx).await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Lets the admin tool store a recovery code after two administrators opened the account key.
    pub async fn replace_recovery_code(&self, user: Uuid, c: &CredentialSetup) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("DELETE FROM credentials WHERE user_id = $1 AND kind = 'recovery_code'").bind(user).execute(&mut *tx).await?;
        self.insert_credential(&mut tx, user, c).await?;
        let name: String = sqlx::query_scalar("UPDATE users SET totp_secret = NULL WHERE id = $1 RETURNING username").bind(user).fetch_one(&mut *tx).await?;
        self.forget_tries(&mut tx, &[name]).await?;
        sqlx::query("DELETE FROM sessions WHERE user_id = $1").bind(user).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }
    pub async fn org_recovery_blob(&self, user: Uuid) -> Result<Option<B64>> {
        let v: Option<Vec<u8>> = sqlx::query_scalar("SELECT org_recovery FROM users WHERE id = $1").bind(user).fetch_one(&self.pool).await?;
        Ok(v.map(B64))
    }
    pub async fn set_org_recovery_blob(&self, user: Uuid, blob: Option<&B64>) -> Result<()> {
        sqlx::query("UPDATE users SET org_recovery = $2 WHERE id = $1").bind(user).bind(blob.map(|b| &b.0)).execute(&self.pool).await?;
        Ok(())
    }

    /// When the organisation gives up recovery, nothing it could still open must remain.
    pub async fn clear_org_recovery(&self) -> Result<()> {
        sqlx::query("UPDATE users SET org_recovery = NULL").execute(&self.pool).await?;
        Ok(())
    }

    pub async fn remove_passkey(&self, user: Uuid, label: &str) -> Result<()> {
        let n = sqlx::query("DELETE FROM credentials WHERE user_id = $1 AND kind = 'passkey' AND label = $2 AND EXISTS (SELECT 1 FROM credentials WHERE user_id = $1 AND kind = 'password')")
            .bind(user).bind(label).execute(&self.pool).await?.rows_affected();
        if n == 0 { Err(StoreError::NotFound) } else { Ok(()) }
    }

    pub(crate) fn open_totp(&self, user: Uuid, sealed: &[u8]) -> Result<Vec<u8>> {
        primitives::open(&self.seal_key, &[b"totp", user.as_bytes()], sealed).map(|z| z.to_vec()).map_err(|_| StoreError::Corrupt("two-factor secret".into()))
    }
    pub async fn enable_totp(&self, user: Uuid, secret: &[u8], code: &str) -> Result<()> {
        let step = totp::verify(secret, code, Utc::now().timestamp() as u64, 0).ok_or(StoreError::WrongCode)?;
        sqlx::query("UPDATE users SET totp_secret = $2, totp_last_step = $3 WHERE id = $1").bind(user)
            .bind(primitives::seal(&self.seal_key, &[b"totp", user.as_bytes()], secret)).bind(step as i64).execute(&self.pool).await?;
        Ok(())
    }
    pub async fn disable_totp(&self, user: Uuid) -> Result<()> {
        sqlx::query("UPDATE users SET totp_secret = NULL WHERE id = $1").bind(user).execute(&self.pool).await?;
        Ok(())
    }
    pub async fn has_totp(&self, user: Uuid) -> Result<bool> {
        Ok(sqlx::query_scalar("SELECT totp_secret IS NOT NULL FROM users WHERE id = $1").bind(user).fetch_one(&self.pool).await?)
    }

    pub async fn create_session(&self, user: Uuid, device: Option<DeviceId>, label: &str) -> Result<String> {
        let token = new_token();
        // Whoever gets a session has just proved who they are.
        sqlx::query("INSERT INTO sessions (token_hash,user_id,device_id,label,expires_at,confirmed_at) VALUES ($1,$2,$3,$4, now() + make_interval(days => $5), now())")
            .bind(token_hash(&token)).bind(user).bind(device.map(|d| d.0)).bind(label.chars().take(100).collect::<String>()).bind(self.session_days())
            .execute(&self.pool).await?;
        Ok(token)
    }

    pub async fn session(&self, token: &str) -> Result<Session> {
        let h = token_hash(token);
        // Sliding expiry, written at most once an hour.
        let r = sqlx::query("SELECT u.id,username,display_name,role,deactivated,avatar,s.device_id, s.last_used < now() - interval '1 hour' AS stale
             FROM sessions s JOIN users u ON u.id = s.user_id WHERE token_hash = $1 AND expires_at > now() AND NOT deactivated AND NOT erased")
            .bind(&h).fetch_optional(&self.pool).await?.ok_or(StoreError::NotFound)?;
        let device: Option<Uuid> = r.try_get("device_id")?;
        if r.try_get("stale")? {
            sqlx::query("UPDATE sessions SET last_used = now(), expires_at = now() + make_interval(days => $2) WHERE token_hash = $1").bind(&h).bind(self.session_days()).execute(&self.pool).await?;
            sqlx::query("UPDATE devices SET last_seen = now() WHERE id = $1").bind(device).execute(&self.pool).await?;
        }
        Ok(Session { user: self.user_row(&r)?, device: device.map(DeviceId), token_hash: h })
    }

    pub async fn end_session(&self, token_hash: &[u8]) -> Result<()> {
        sqlx::query("DELETE FROM sessions WHERE token_hash = $1").bind(token_hash).execute(&self.pool).await?;
        Ok(())
    }
    pub async fn end_all_sessions(&self, user: Uuid) -> Result<u64> {
        Ok(sqlx::query("DELETE FROM sessions WHERE user_id = $1").bind(user).execute(&self.pool).await?.rows_affected())
    }

    /// Registers the device of a fresh session.
    pub async fn add_device(&self, s: &Session, d: &DeviceSetup) -> Result<()> {
        let identity: Vec<u8> = sqlx::query_scalar("SELECT identity_key FROM users WHERE id = $1").bind(s.user.id).fetch_one(&self.pool).await?;
        if s.device.is_some() || d.certificate.user != s.user.info.user || d.certificate.device != d.id || d.certificate.identity_key.0 != identity {
            return Err(StoreError::invalid("the device certificate does not match the account"));
        }
        let mut tx = self.pool.begin().await?;
        Self::room_for_device(&mut tx, s.user.id).await?;
        insert_device(&mut tx, s.user.id, d).await?;
        sqlx::query("UPDATE sessions SET device_id = $2 WHERE token_hash = $1").bind(&s.token_hash).bind(d.id.0).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }
    pub async fn devices(&self, s: &Session) -> Result<Vec<DeviceInfo>> {
        sqlx::query("SELECT id,name,created_at,last_seen FROM devices WHERE user_id = $1 ORDER BY last_seen DESC").bind(s.user.id).fetch_all(&self.pool).await?
            .iter().map(|r| {
                let id = DeviceId(r.try_get("id")?);
                Ok(DeviceInfo { id, name: r.try_get("name")?, created_at: r.try_get("created_at")?, last_seen: r.try_get("last_seen")?, current: s.device == Some(id) })
            }).collect()
    }
    /// Signs a device out for good. Returns its name.
    pub async fn remove_device(&self, user: Uuid, d: DeviceId) -> Result<String> {
        sqlx::query_scalar("DELETE FROM devices WHERE id = $1 AND user_id = $2 RETURNING name").bind(d.0).bind(user).fetch_optional(&self.pool).await?.ok_or(StoreError::NotFound)
    }
    pub async fn rename_device(&self, user: Uuid, d: DeviceId, name: &str) -> Result<()> {
        let name = clean_name(name).ok_or_else(|| StoreError::invalid("the name is empty or too long"))?;
        let n = sqlx::query("UPDATE devices SET name = $3 WHERE id = $1 AND user_id = $2").bind(d.0).bind(user).bind(name).execute(&self.pool).await?.rows_affected();
        if n == 0 { Err(StoreError::NotFound) } else { Ok(()) }
    }

    pub async fn add_key_packages(&self, device: DeviceId, up: &KeyPackageUpload) -> Result<i64> {
        if up.packages.len() as i64 > MAX_KEY_PACKAGES || up.packages.iter().chain(&up.last_resort).any(|p| p.0.len() > 16 * 1024) {
            return Err(StoreError::invalid("too many or too large key packages"));
        }
        let mut tx = self.pool.begin().await?;
        if up.replace {
            sqlx::query("DELETE FROM key_packages WHERE device_id = $1").bind(device.0).execute(&mut *tx).await?;
        }
        if let Some(l) = &up.last_resort {
            sqlx::query("DELETE FROM key_packages WHERE device_id = $1 AND last_resort").bind(device.0).execute(&mut *tx).await?;
            sqlx::query("INSERT INTO key_packages (id,device_id,package,last_resort) VALUES ($1,$2,$3,true)").bind(Uuid::now_v7()).bind(device.0).bind(&l.0).execute(&mut *tx).await?;
        }
        for p in &up.packages {
            sqlx::query("INSERT INTO key_packages (id,device_id,package) VALUES ($1,$2,$3)").bind(Uuid::now_v7()).bind(device.0).bind(&p.0).execute(&mut *tx).await?;
        }
        // Keep only the newest; this also clears out packages about to expire.
        sqlx::query("DELETE FROM key_packages WHERE NOT last_resort AND device_id = $1 AND (created_at < now() - make_interval(days => $3) OR id NOT IN (SELECT id FROM key_packages WHERE device_id = $1 AND NOT last_resort ORDER BY id DESC LIMIT $2))")
            .bind(device.0).bind(MAX_KEY_PACKAGES).bind(RENEW_KEYS_DAYS).execute(&mut *tx).await?;
        tx.commit().await?;
        self.key_package_count(device).await
    }
    /// How many single-use ones are left that will not expire soon. Zero if the reusable one is old
    /// or was handed out, so that the device replaces that, too; at most once an hour, or others
    /// could keep a device busy.
    pub async fn key_package_count(&self, device: DeviceId) -> Result<i64> {
        Ok(sqlx::query_scalar("SELECT CASE WHEN bool_or(last_resort AND (NOT fresh OR used_at IS NOT NULL AND created_at < now() - interval '1 hour')) THEN 0 ELSE count(*) FILTER (WHERE fresh AND NOT last_resort) END FROM (SELECT last_resort, used_at, created_at, created_at > now() - make_interval(days => $2) AS fresh FROM key_packages WHERE device_id = $1) k")
            .bind(device.0).bind(RENEW_KEYS_DAYS).fetch_one(&self.pool).await?)
    }

    /// Hands out one key package per device. Single-use ones are handed out only once. A device
    /// without any that is still valid is left out. Not `once`: somebody asks so often that they
    /// get only the reusable ones, so that enough single-use ones are left for others.
    pub async fn claim_keys(&self, username: &str, once: bool) -> Result<ClaimedKeys> {
        let mut tx = self.pool.begin().await?;
        let u = sqlx::query("SELECT id, identity_key FROM users WHERE username = $1 AND NOT deactivated AND NOT erased").bind(username).fetch_optional(&mut *tx).await?.ok_or(StoreError::NotFound)?;
        let ids: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM devices WHERE user_id = $1 ORDER BY id").bind(u.try_get::<Uuid, _>("id")?).fetch_all(&mut *tx).await?;
        let mut devices = vec![];
        for d in ids {
            let single: Option<Vec<u8>> = if !once { None } else { sqlx::query_scalar("DELETE FROM key_packages WHERE id = (SELECT id FROM key_packages WHERE device_id = $1 AND NOT last_resort AND created_at > now() - make_interval(days => $2) ORDER BY id LIMIT 1 FOR UPDATE SKIP LOCKED) RETURNING package")
                .bind(d).bind(USE_KEYS_DAYS).fetch_optional(&mut *tx).await? };
            let p = match single {
                Some(p) => Some(p),
                None => sqlx::query_scalar("UPDATE key_packages SET used_at = coalesce(used_at, now()) WHERE device_id = $1 AND last_resort AND created_at > now() - make_interval(days => $2) RETURNING package").bind(d).bind(USE_KEYS_DAYS).fetch_optional(&mut *tx).await?,
            };
            devices.extend(p.map(|p: Vec<u8>| ClaimedDevice { device: DeviceId(d), key_package: p.into() }));
        }
        let identity_key = u.try_get::<Vec<u8>, _>("identity_key")?.into();
        tx.commit().await?;
        Ok(ClaimedKeys { user: self.addr(username)?, identity_key, devices })
    }

    pub async fn put_vault(&self, user: Uuid, entries: &[VaultEntry]) -> Result<()> {
        if entries.len() > 1000 || entries.iter().any(|e| e.sealed.0.len() > 256) {
            return Err(StoreError::invalid("invalid key archive"));
        }
        let mut tx = self.pool.begin().await?;
        for e in entries {
            // First one wins: a later, faulty client cannot destroy a working key.
            sqlx::query("INSERT INTO vault (user_id,channel_id,epoch,sealed) VALUES ($1,$2,$3,$4) ON CONFLICT DO NOTHING")
                .bind(user).bind(e.channel.0).bind(e.epoch as i64).bind(&e.sealed.0).execute(&mut *tx).await?;
        }
        tx.commit().await?;
        Ok(())
    }
    pub async fn preferences(&self, user: Uuid) -> Result<SealedPreferences> {
        let r = sqlx::query("SELECT preferences, preferences_version FROM users WHERE id = $1").bind(user).fetch_one(&self.pool).await?;
        Ok(SealedPreferences { version: r.try_get("preferences_version")?, sealed: r.try_get::<Option<Vec<u8>>, _>("preferences")?.map(Into::into) })
    }
    /// Stores the next version. Of two devices that change the same version, the second has to
    /// fetch the change of the first.
    pub async fn set_preferences(&self, u: &User, p: &SealedPreferences) -> Result<()> {
        let Some(sealed) = p.sealed.as_ref().filter(|s| s.0.len() <= 700 * 1024) else { return Err(StoreError::invalid("missing or too many settings")) };
        let mut tx = self.pool.begin().await?;
        let n = sqlx::query("UPDATE users SET preferences = $2, preferences_version = $3 WHERE id = $1 AND preferences_version = $3 - 1").bind(u.id).bind(&sealed.0).bind(p.version).execute(&mut *tx).await?.rows_affected();
        if n == 0 {
            return Err(StoreError::Conflict("another device changed the settings".into()));
        }
        notify_person(&mut tx, &u.info.user).await?;
        tx.commit().await?;
        Ok(())
    }
    pub async fn vault(&self, user: Uuid) -> Result<Vec<VaultEntry>> {
        sqlx::query("SELECT channel_id,epoch,sealed FROM vault WHERE user_id = $1 ORDER BY channel_id, epoch").bind(user).fetch_all(&self.pool).await?.iter().map(|r| Ok(VaultEntry {
            channel: ChannelId(r.try_get("channel_id")?), epoch: r.try_get::<i64, _>("epoch")? as u64, sealed: r.try_get::<Vec<u8>, _>("sealed")?.into(),
        })).collect()
    }

    pub async fn create_invite(&self, by: &str, role: ServerRole, team: Option<TeamId>, group: Option<GroupId>, uses: i32, days: i32) -> Result<(String, DateTime<Utc>)> {
        if !(1..=1000).contains(&uses) || !(1..=90).contains(&days) {
            return Err(StoreError::invalid("an invitation allows 1 to 1000 uses and 1 to 90 days"));
        }
        let token = new_token();
        let exp = sqlx::query_scalar("INSERT INTO invites (token_hash,role,team_id,created_by,uses_left,expires_at,group_id) VALUES ($1,$2,$3,$4,$5, now() + make_interval(days => $6), $7) RETURNING expires_at")
            .bind(token_hash(&token)).bind(role.as_str()).bind(team.map(|t| t.0)).bind(by).bind(uses).bind(days).bind(group.map(|g| g.0)).fetch_one(&self.pool).await?;
        Ok((token, exp))
    }
}

pub(crate) async fn insert_device(c: &mut PgConnection, user: Uuid, d: &DeviceSetup) -> Result<()> {
    let name = clean_name(&d.name).unwrap_or_else(|| "Device".into());
    sqlx::query("INSERT INTO devices (id,user_id,name,certificate) VALUES ($1,$2,$3,$4)").bind(d.id.0).bind(user).bind(name).bind(Json(&d.certificate)).execute(c).await?;
    Ok(())
}

/// Trims a display name and removes characters that can disguise text, such as direction overrides.
pub(crate) fn clean_name(s: &str) -> Option<String> {
    let s: String = s.chars().filter(|c| !c.is_control() && !matches!(*c as u32, 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x206F | 0xFEFF)).collect();
    let s = s.trim();
    (!s.is_empty() && s.chars().count() <= 80).then(|| s.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_cannot_hide_text() {
        assert_eq!(clean_name(" Jörg\u{202E}gro.live ").as_deref(), Some("Jörggro.live"));
        assert_eq!(clean_name("\u{200B} "), None);
        assert_eq!(clean_name(&"x".repeat(81)), None);
    }
}
