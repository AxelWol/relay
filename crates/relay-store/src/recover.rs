//! A new start for people who lost every way to open their account key.
//!
//! Proving the e-mail address gives the account back, but not the old account key, because the
//! server never had it. The old sealed keys are set aside: with the old password, recovery code or
//! key file, their owner can still open earlier messages.
//!
//! The same happens when a device was stolen. Then the account key is not lost but known to
//! somebody else, and the app takes everything along to the new one.

use crate::*;
use chrono::{DateTime, Utc};
use relay_crypto::{primitives, totp};
use relay_proto::*;
use sqlx::{PgConnection, Row, types::Json};
use uuid::Uuid;

#[derive(Debug)]
pub enum ResetOutcome {
    Ok(Box<User>),
    Denied,
    TotpNeeded,
}
/// Keys from before a new start.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Retired {
    pub id: Uuid,
    pub at: DateTime<Utc>,
    pub methods: Vec<PreloginCredential>,
}
#[derive(Debug, Clone, serde::Serialize)]
pub struct RetiredKeys {
    pub sealed_account_key: B64,
    /// Shows that the messages signed with it were really written by this person.
    pub identity_key: B64,
    pub sealed_identity: B64,
    pub vault: Vec<VaultEntry>,
}

/// What became of the second factor. Comes with its last time step.
enum Second {
    Fine(i64),
    Wrong,
    Missing,
}
fn check_fresh(k: &FreshKeys, addr: &UserAddr) -> Result<()> {
    if !k.credentials.iter().any(|c| c.kind == CredentialKind::RecoveryCode) || !(2..=5).contains(&k.credentials.len()) {
        return Err(StoreError::invalid("an account needs a sign-in method and a recovery code"));
    }
    if k.device.certificate.user != *addr || k.device.certificate.device != k.device.id || k.device.certificate.identity_key != k.identity_key {
        return Err(StoreError::invalid("the device certificate does not match the account"));
    }
    Ok(())
}

impl Store {
    pub async fn reset_account(&self, r: &ResetRequest) -> Result<ResetOutcome> {
        let addr = self.addr(&r.username)?;
        check_fresh(&r.keys, &addr)?;
        let mut tx = self.pool.begin().await?;
        let Some(u) = sqlx::query("SELECT * FROM users WHERE username = $1 AND NOT deactivated AND NOT erased FOR UPDATE").bind(addr.name()).fetch_optional(&mut *tx).await? else {
            // The same work as for an account with a wrong code.
            self.try_code(&mut tx, Uuid::nil(), CodeFor::Password, &r.code).await?;
            return Ok(ResetOutcome::Denied);
        };
        let id: Uuid = u.try_get("id")?;
        if self.try_code(&mut tx, id, CodeFor::Password, &r.code).await?.is_none() {
            tx.commit().await?;
            return Ok(ResetOutcome::Denied);
        }
        // An e-mail account alone must not be enough if somebody asked for more.
        let step = match self.second_factor(&u, id, r.totp.as_deref())? {
            Second::Fine(s) => s,
            // The attempt counts, unless the code was simply not asked for yet.
            Second::Wrong => { tx.commit().await?; return Ok(ResetOutcome::Denied) }
            Second::Missing => return Ok(ResetOutcome::TotpNeeded),
        };
        self.start_anew(&mut tx, id, &addr, &r.keys, step).await?;
        tx.commit().await?;
        Ok(ResetOutcome::Ok(Box::new(self.user_row(&u)?)))
    }

    /// New keys for somebody who is signed in, proved with the recovery code or the key file.
    pub async fn new_identity(&self, who: &User, r: &NewIdentity) -> Result<ResetOutcome> {
        let addr = &who.info.user;
        if !matches!(r.kind, CredentialKind::RecoveryCode | CredentialKind::KeyFile) {
            return Err(StoreError::invalid("this needs the recovery code or the key file"));
        }
        check_fresh(&r.keys, addr)?;
        let mut tx = self.pool.begin().await?;
        let u = sqlx::query("SELECT * FROM users WHERE id = $1 AND NOT deactivated AND NOT erased FOR UPDATE").bind(who.id).fetch_optional(&mut *tx).await?.ok_or(StoreError::NotFound)?;
        if u.try_get::<Vec<u8>, _>("identity_key")? == r.keys.identity_key.0 {
            return Err(StoreError::invalid("these are the old keys"));
        }
        if !self.check_secret(who.id, r.kind, &r.auth_key).await? { return Ok(ResetOutcome::Denied) }
        let step = match self.second_factor(&u, who.id, r.totp.as_deref())? {
            Second::Fine(s) => s,
            Second::Wrong => return Ok(ResetOutcome::Denied),
            Second::Missing => return Ok(ResetOutcome::TotpNeeded),
        };
        self.start_anew(&mut tx, who.id, addr, &r.keys, step).await?;
        tx.commit().await?;
        Ok(ResetOutcome::Ok(Box::new(self.user_row(&u)?)))
    }

    /// Checks the code of the authenticator app, if the account has one.
    fn second_factor(&self, u: &sqlx::postgres::PgRow, id: Uuid, code: Option<&str>) -> Result<Second> {
        let last: i64 = u.try_get("totp_last_step")?;
        let Some(sealed) = u.try_get::<Option<Vec<u8>>, _>("totp_secret")? else { return Ok(Second::Fine(last)) };
        let Some(code) = code else { return Ok(Second::Missing) };
        Ok(totp::verify(&self.open_totp(id, &sealed)?, code, Utc::now().timestamp() as u64, last as u64).map_or(Second::Wrong, |s| Second::Fine(s as i64)))
    }

    /// Sets the old keys aside, signs everything out and puts the new keys in their place.
    async fn start_anew(&self, tx: &mut PgConnection, id: Uuid, addr: &UserAddr, k: &FreshKeys, step: i64) -> Result<()> {
        let old = Uuid::now_v7();
        sqlx::query("INSERT INTO retired_keys (id,user_id,identity_key,sealed_identity) SELECT $1,id,identity_key,sealed_identity FROM users WHERE id = $2").bind(old).bind(id).execute(&mut *tx).await?;
        sqlx::query("INSERT INTO retired_credentials (retired,kind,salt,kdf,auth_mac,sealed_key) SELECT $1,kind,salt,kdf,auth_mac,sealed_key FROM credentials WHERE user_id = $2 AND kind <> 'passkey'").bind(old).bind(id).execute(&mut *tx).await?;
        sqlx::query("INSERT INTO retired_vault (retired,channel_id,epoch,sealed) SELECT $1,channel_id,epoch,sealed FROM vault WHERE user_id = $2").bind(old).bind(id).execute(&mut *tx).await?;
        for q in ["DELETE FROM credentials WHERE user_id = $1", "DELETE FROM vault WHERE user_id = $1", "DELETE FROM sessions WHERE user_id = $1", "DELETE FROM devices WHERE user_id = $1", "DELETE FROM email_codes WHERE user_id = $1"] {
            sqlx::query(q).bind(id).execute(&mut *tx).await?;
        }
        sqlx::query("UPDATE users SET identity_key = $2, sealed_identity = $3, org_recovery = $4, preferences = NULL, preferences_version = 0, totp_last_step = $5 WHERE id = $1")
            .bind(id).bind(&k.identity_key.0).bind(&k.sealed_identity.0).bind(k.org_recovery.as_ref().map(|b| &b.0)).bind(step).execute(&mut *tx).await?;
        self.forget_tries(tx, &[addr.name().to_owned()]).await?;
        for c in &k.credentials {
            self.insert_credential(tx, id, c).await?;
        }
        insert_device(tx, id, &k.device).await?;
        // Tell the encrypted conversations. Their members decide whether to let the new keys in.
        let ch: Vec<Uuid> = sqlx::query_scalar("SELECT c.id FROM channels c JOIN channel_members m ON m.channel_id = c.id WHERE m.member = $1 AND c.level <> 'open' AND c.hub = $2 ORDER BY c.id FOR UPDATE OF c").bind(addr.to_string()).bind(&self.server).fetch_all(&mut *tx).await?;
        let a = Actor { addr: addr.clone(), role: ServerRole::Member, device: None };
        for c in ch {
            self.append(tx, ChannelId(c), &a, EventId::new(), EventKind::Membership, serde_json::to_value(MembershipPayload::NewKeys { user: addr.clone() })?, None).await?;
            bump(tx, ChannelId(c)).await?;
        }
        Ok(())
    }

    pub async fn retired(&self, user: Uuid) -> Result<Vec<Retired>> {
        let mut out = vec![];
        for r in sqlx::query("SELECT id, retired_at FROM retired_keys WHERE user_id = $1 ORDER BY retired_at DESC").bind(user).fetch_all(&self.pool).await? {
            let id: Uuid = r.try_get("id")?;
            let methods = sqlx::query("SELECT kind,salt,kdf FROM retired_credentials WHERE retired = $1 ORDER BY kind").bind(id).fetch_all(&self.pool).await?.iter().map(|r| Ok(PreloginCredential {
                kind: parse(r.try_get("kind")?)?, label: String::new(), salt: r.try_get::<Vec<u8>, _>("salt")?.into(), kdf: r.try_get::<Json<KdfParams>, _>("kdf")?.0,
            })).collect::<Result<_>>()?;
            out.push(Retired { id, at: r.try_get("retired_at")?, methods });
        }
        Ok(out)
    }
    /// Gives out old sealed keys to somebody who knows the old secret.
    pub async fn open_retired(&self, user: Uuid, id: Uuid, kind: CredentialKind, auth_key: &B64) -> Result<RetiredKeys> {
        let mac = self.mac("auth", &[user.as_bytes(), &auth_key.0]);
        let rows = sqlx::query("SELECT auth_mac, sealed_key, identity_key, sealed_identity FROM retired_credentials c JOIN retired_keys k ON k.id = c.retired WHERE k.id = $1 AND k.user_id = $2 AND kind = $3").bind(id).bind(user).bind(kind.as_str()).fetch_all(&self.pool).await?;
        for r in rows {
            if primitives::constant_time_eq(&r.try_get::<Vec<u8>, _>("auth_mac")?, &mac) {
                let key = primitives::open(&self.seal_key, &[b"credential", user.as_bytes()], r.try_get("sealed_key")?).map_err(|_| StoreError::Corrupt("sealed account key".into()))?;
                let vault = sqlx::query("SELECT channel_id,epoch,sealed FROM retired_vault WHERE retired = $1").bind(id).fetch_all(&self.pool).await?.iter().map(|r| Ok(VaultEntry {
                    channel: ChannelId(r.try_get("channel_id")?), epoch: r.try_get::<i64, _>("epoch")? as u64, sealed: r.try_get::<Vec<u8>, _>("sealed")?.into(),
                })).collect::<Result<_>>()?;
                return Ok(RetiredKeys { sealed_account_key: key.to_vec().into(), identity_key: r.try_get::<Vec<u8>, _>("identity_key")?.into(), sealed_identity: r.try_get::<Vec<u8>, _>("sealed_identity")?.into(), vault });
            }
        }
        Err(StoreError::Forbidden("this does not fit the earlier keys"))
    }
    pub async fn forget_retired(&self, user: Uuid, id: Uuid) -> Result<()> {
        let n = sqlx::query("DELETE FROM retired_keys WHERE id = $1 AND user_id = $2").bind(id).bind(user).execute(&self.pool).await?.rows_affected();
        if n == 0 { Err(StoreError::NotFound) } else { Ok(()) }
    }
}
