//! Protects signing in: counts wrong attempts, asks for a fresh proof before sensitive changes, and
//! tells the owner of an account what has changed.

use crate::{channels::notify_person, *};
use relay_proto::*;
use sqlx::{PgConnection, Row};
use uuid::Uuid;

/// Wrong attempts from one network before it has to wait. The pause doubles up to an hour.
const FREE_ATTEMPTS: i32 = 5;
/// Wrong attempts in an hour from everywhere, before only networks get through from which the person
/// has signed in before.
const FROM_EVERYWHERE: i32 = 100;
/// For so long somebody does not have to prove again who they are.
pub const CONFIRMED_MINUTES: i32 = 5;
pub const MAX_DEVICES: i64 = 20;

/// Where the attempts for one name from one network are counted. The same for names nobody has.
pub(crate) struct Tries {
    name: Vec<u8>,
    net: Vec<u8>,
    pub locked: bool,
}

impl Store {
    fn name_mac(&self, username: &str) -> Vec<u8> {
        self.mac("tries name", &[username.as_bytes()])
    }
    /// Attempts for the same name wait for each other, so that many at once do not count as one.
    pub(crate) async fn tries(&self, c: &mut PgConnection, username: &str, network: &str) -> Result<Tries> {
        let (name, net) = (self.name_mac(username), self.mac("tries net", &[network.as_bytes()]));
        sqlx::query("INSERT INTO sign_in_tries (name_mac,net_mac) VALUES ($1,''), ($1,$2) ON CONFLICT DO NOTHING").bind(&name).bind(&net).execute(&mut *c).await?;
        let rows = sqlx::query("SELECT net_mac = '' AS everywhere, failed, coalesce(locked_until > now(), false) AS locked, coalesce(good_at > now() - interval '30 days', false) AS known, at > now() - interval '1 hour' AS fresh
             FROM sign_in_tries WHERE name_mac = $1 AND net_mac IN ('', $2) ORDER BY net_mac FOR UPDATE").bind(&name).bind(&net).fetch_all(c).await?;
        let (mut locked, mut known, mut flood) = (false, false, false);
        for r in rows {
            if r.try_get("everywhere")? {
                flood = r.try_get("fresh")? && r.try_get::<i32, _>("failed")? >= FROM_EVERYWHERE;
            } else {
                (locked, known) = (r.try_get("locked")?, r.try_get("known")?);
            }
        }
        Ok(Tries { name, net, locked: locked || (flood && !known) })
    }
    /// Returns whether the owner should hear about it.
    pub(crate) async fn tried_wrong(&self, c: &mut PgConnection, t: &Tries) -> Result<bool> {
        // Here: a day without attempts is a new start. Everywhere: counted by the hour.
        let failed: i32 = sqlx::query_scalar("UPDATE sign_in_tries SET failed = CASE WHEN at < now() - interval '1 day' THEN 1 ELSE failed + 1 END, at = now() WHERE name_mac = $1 AND net_mac = $2 RETURNING failed").bind(&t.name).bind(&t.net).fetch_one(&mut *c).await?;
        let secs = if failed < FREE_ATTEMPTS { 0 } else { (30i64 << (failed - FREE_ATTEMPTS).min(7)).min(3600) };
        sqlx::query("UPDATE sign_in_tries SET locked_until = CASE WHEN $3 > 0 THEN now() + make_interval(secs => $3) END WHERE name_mac = $1 AND net_mac = $2").bind(&t.name).bind(&t.net).bind(secs as f64).execute(&mut *c).await?;
        let all: i32 = sqlx::query_scalar("UPDATE sign_in_tries SET failed = CASE WHEN at < now() - interval '1 hour' THEN 1 ELSE failed + 1 END, at = CASE WHEN at < now() - interval '1 hour' THEN now() ELSE at END WHERE name_mac = $1 AND net_mac = '' RETURNING failed").bind(&t.name).fetch_one(c).await?;
        Ok(failed == FREE_ATTEMPTS + 3 || all == FROM_EVERYWHERE)
    }
    pub(crate) async fn tried_right(&self, c: &mut PgConnection, t: &Tries) -> Result<()> {
        sqlx::query("UPDATE sign_in_tries SET failed = 0, locked_until = NULL, good_at = now(), at = now() WHERE name_mac = $1 AND net_mac = $2").bind(&t.name).bind(&t.net).execute(c).await?;
        Ok(())
    }
    /// A new start, for example after an administrator has helped.
    pub(crate) async fn forget_tries(&self, c: &mut PgConnection, usernames: &[String]) -> Result<()> {
        let macs: Vec<Vec<u8>> = usernames.iter().map(|n| self.name_mac(n)).collect();
        sqlx::query("DELETE FROM sign_in_tries WHERE name_mac = ANY($1)").bind(macs).execute(c).await?;
        Ok(())
    }

    /// The person has just proved with this session who they are.
    pub async fn confirmed(&self, s: &Session) -> Result<()> {
        sqlx::query("UPDATE sessions SET confirmed_at = now() WHERE token_hash = $1").bind(&s.token_hash).execute(&self.pool).await?;
        Ok(())
    }
    pub async fn is_confirmed(&self, s: &Session) -> Result<bool> {
        Ok(sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM sessions WHERE token_hash = $1 AND confirmed_at > now() - make_interval(mins => $2))").bind(&s.token_hash).bind(CONFIRMED_MINUTES).fetch_one(&self.pool).await?)
    }

    /// Notes a change for its owner. `device`: where it was done.
    pub async fn note(&self, user: Uuid, kind: NoteKind, detail: &str, device: Option<DeviceId>) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        // One of a kind is enough for the same moment, and a long list helps nobody.
        sqlx::query("DELETE FROM security_notes WHERE user_id = $1 AND kind = $2 AND detail = $3").bind(user).bind(kind.as_str()).bind(detail).execute(&mut *tx).await?;
        sqlx::query("INSERT INTO security_notes (id,user_id,kind,detail,device) VALUES ($1,$2,$3,$4,$5)").bind(Uuid::now_v7()).bind(user).bind(kind.as_str()).bind(detail.chars().take(100).collect::<String>()).bind(device.map(|d| d.0)).execute(&mut *tx).await?;
        sqlx::query("DELETE FROM security_notes WHERE user_id = $1 AND id NOT IN (SELECT id FROM security_notes WHERE user_id = $1 ORDER BY at DESC LIMIT 20)").bind(user).execute(&mut *tx).await?;
        let name: String = sqlx::query_scalar("SELECT username FROM users WHERE id = $1").bind(user).fetch_one(&mut *tx).await?;
        notify_person(&mut tx, &self.addr(&name)?).await?;
        tx.commit().await?;
        Ok(())
    }
    pub async fn notes(&self, user: Uuid) -> Result<Vec<SecurityNote>> {
        sqlx::query("SELECT id, kind, detail, device, at FROM security_notes WHERE user_id = $1 ORDER BY at").bind(user).fetch_all(&self.pool).await?.iter().map(|r| Ok(SecurityNote {
            id: r.try_get("id")?, kind: parse(r.try_get("kind")?)?, detail: r.try_get("detail")?, device: r.try_get::<Option<Uuid>, _>("device")?.map(DeviceId), at: r.try_get("at")?,
        })).collect()
    }
    pub async fn note_seen(&self, u: &User, id: Uuid) -> Result<()> {
        let mut c = self.pool.acquire().await?;
        let n = sqlx::query("DELETE FROM security_notes WHERE id = $1 AND user_id = $2").bind(id).bind(u.id).execute(&mut *c).await?.rows_affected();
        if n == 0 { return Err(StoreError::NotFound); }
        notify_person(&mut c, &u.info.user).await
    }

    /// Makes room for one more device. Whoever reaches the limit loses the one that was unused longest.
    pub(crate) async fn room_for_device(c: &mut PgConnection, user: Uuid) -> Result<()> {
        sqlx::query("SELECT id FROM users WHERE id = $1 FOR UPDATE").bind(user).execute(&mut *c).await?;
        let n: i64 = sqlx::query_scalar("SELECT count(*) FROM devices WHERE user_id = $1").bind(user).fetch_one(&mut *c).await?;
        if n < MAX_DEVICES { return Ok(()); }
        let gone = sqlx::query("DELETE FROM devices WHERE id = (SELECT id FROM devices WHERE user_id = $1 AND last_seen < now() - interval '30 days' ORDER BY last_seen LIMIT 1)").bind(user).execute(c).await?.rows_affected();
        if gone > 0 { Ok(()) } else { Err(StoreError::Conflict(format!("an account has at most {MAX_DEVICES} devices; please sign out one that you do not use"))) }
    }
}
