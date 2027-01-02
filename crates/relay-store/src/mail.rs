//! E-mail addresses, codes and which notices are due. Sending happens in the server.

use crate::*;
use chrono::{DateTime, Utc};
use relay_crypto::{primitives, vault};
use relay_proto::*;
use sqlx::{PgConnection, Row};
use uuid::Uuid;

/// Minutes that a code from an e-mail works.
pub const CODE_MINUTES: i32 = 30;
/// Nobody can fill somebody else's mailbox with codes.
const CODES_AN_HOUR: i64 = 3;
const CODES_A_DAY: i64 = 6;

#[derive(Debug, Clone, serde::Serialize)]
pub struct MailSettings {
    pub address: Option<String>,
    /// An address that still waits for its code.
    pub waiting: bool,
    pub language: String,
    pub notify: DefaultNotify,
}
/// Something to send to one person.
#[derive(Debug, Clone)]
pub struct Letter {
    pub address: String,
    pub language: String,
    pub name: String,
}
#[derive(Debug, Clone)]
pub struct DueNotice {
    pub to: Letter,
    /// Name of the channel, or nothing for encrypted ones and direct conversations.
    pub items: Vec<(Option<String>, i64)>,
    /// The person wants e-mails to say only that there is something new.
    pub brief: bool,
    member: String,
    before: Vec<(Uuid, i64, Option<DateTime<Utc>>)>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodeFor {
    Address,
    Password,
}
impl CodeFor {
    fn as_str(self) -> &'static str {
        match self { Self::Address => "address", Self::Password => "password" }
    }
}

/// Accepts what mail servers accept, and nothing that could smuggle in a second recipient.
fn check_address(a: &str) -> Result<String> {
    let a = a.trim();
    let ok = a.len() <= 254 && a.split_once('@').is_some_and(|(l, d)| !l.is_empty() && l.len() <= 64 && d.contains('.') && !d.starts_with(['.', '-']) && !d.ends_with('.') && !d.contains('@'))
        && !a.starts_with('-') && a.chars().all(|c| !c.is_whitespace() && !c.is_control() && !"<>,;:\"()[]\\".contains(c));
    if ok { Ok(a.to_owned()) } else { Err(StoreError::invalid("this is not an e-mail address")) }
}

impl Store {
    fn open_address(&self, user: Uuid, sealed: &[u8]) -> Result<String> {
        primitives::open(&self.seal_key, &[b"email", user.as_bytes()], sealed).ok().and_then(|b| String::from_utf8(b.to_vec()).ok()).ok_or_else(|| StoreError::Corrupt("e-mail address".into()))
    }
    pub async fn mail_settings(&self, user: Uuid) -> Result<MailSettings> {
        let r = sqlx::query("SELECT email, language, notify_app, notify_mail, EXISTS (SELECT 1 FROM email_codes WHERE user_id = id AND purpose = 'address' AND expires_at > now()) AS waiting FROM users WHERE id = $1").bind(user).fetch_one(&self.pool).await?;
        Ok(MailSettings {
            address: r.try_get::<Option<Vec<u8>>, _>("email")?.map(|s| self.open_address(user, &s)).transpose()?,
            waiting: r.try_get("waiting")?, language: r.try_get("language")?,
            notify: DefaultNotify { app: parse(r.try_get("notify_app")?)?, mail: parse(r.try_get("notify_mail")?)? },
        })
    }
    /// The address of somebody with the language for it, if there is one.
    pub async fn letter_to(&self, user: Uuid) -> Result<Option<Letter>> {
        let r = sqlx::query("SELECT email, language, display_name FROM users WHERE id = $1").bind(user).fetch_one(&self.pool).await?;
        r.try_get::<Option<Vec<u8>>, _>("email")?.map(|s| Ok(Letter { address: self.open_address(user, &s)?, language: r.try_get("language")?, name: r.try_get("display_name")? })).transpose()
    }
    /// A person who may still use this server and is still signed in, their wishes for notices,
    /// the version of their personal settings, and what they allow.
    pub async fn active(&self, s: &Session) -> Result<(User, DefaultNotify, i64, Privacy)> {
        let r = sqlx::query("SELECT id,username,display_name,role,deactivated,avatar,notify_app,notify_mail,preferences_version,privacy FROM users WHERE id = $1 AND NOT deactivated AND NOT erased
             AND EXISTS (SELECT 1 FROM sessions WHERE token_hash = $2 AND expires_at > now())").bind(s.user.id).bind(&s.token_hash).fetch_optional(&self.pool).await?.ok_or(StoreError::NotFound)?;
        Ok((self.user_row(&r)?, DefaultNotify { app: parse(r.try_get("notify_app")?)?, mail: parse(r.try_get("notify_mail")?)? }, r.try_get("preferences_version")?, self.privacy_of(&r)?))
    }
    /// The language for everything the server writes to somebody.
    pub async fn language(&self, user: Uuid) -> Result<String> {
        Ok(sqlx::query_scalar("SELECT language FROM users WHERE id = $1").bind(user).fetch_one(&self.pool).await?)
    }
    pub async fn set_language(&self, user: Uuid, language: &str) -> Result<()> {
        if language.is_empty() || language.len() > 10 || !language.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
            return Err(StoreError::invalid("unknown language"));
        }
        sqlx::query("UPDATE users SET language = $2 WHERE id = $1").bind(user).bind(language).execute(&self.pool).await?;
        Ok(())
    }
    pub async fn remove_address(&self, user: Uuid) -> Result<()> {
        sqlx::query("UPDATE users SET email = NULL, email_since = NULL, notify_mail = 'off' WHERE id = $1").bind(user).execute(&self.pool).await?;
        sqlx::query("DELETE FROM email_codes WHERE user_id = $1").bind(user).execute(&self.pool).await?;
        Ok(())
    }

    async fn new_code(&self, user: Uuid, what: CodeFor, address: Option<&str>) -> Result<Option<String>> {
        let (hour, day): (i64, i64) = sqlx::query_as("SELECT count(*) FILTER (WHERE at > now() - interval '1 hour'), count(*) FROM codes_sent WHERE user_id = $1 AND at > now() - interval '1 day'").bind(user).fetch_one(&self.pool).await?;
        if hour >= CODES_AN_HOUR || day >= CODES_A_DAY { return Ok(None); }
        let code = vault::short_code();
        let mac = self.mac("email code", &[user.as_bytes(), what.as_str().as_bytes(), vault::clean_code(&code).as_bytes()]);
        let sealed = address.map(|a| primitives::seal(&self.seal_key, &[b"email", user.as_bytes()], a.as_bytes()));
        // At most one a minute, so that nobody can flood somebody else's mailbox.
        let n = sqlx::query("INSERT INTO email_codes (user_id,purpose,code_mac,address,expires_at) VALUES ($1,$2,$3,$4, now() + make_interval(mins => $5))
             ON CONFLICT (user_id,purpose) DO UPDATE SET code_mac = EXCLUDED.code_mac, address = EXCLUDED.address, expires_at = EXCLUDED.expires_at, tries_left = 5 WHERE email_codes.expires_at < now() + make_interval(mins => $5 - 1)")
            .bind(user).bind(what.as_str()).bind(mac).bind(sealed).bind(CODE_MINUTES).execute(&self.pool).await?.rows_affected();
        if n == 0 { return Ok(None); }
        sqlx::query("INSERT INTO codes_sent (user_id) VALUES ($1)").bind(user).execute(&self.pool).await?;
        Ok(Some(code))
    }
    /// The address counts only after its owner has entered the code.
    pub async fn new_address(&self, u: &User, address: &str, language: &str) -> Result<(Letter, String)> {
        let address = check_address(address)?;
        self.set_language(u.id, language).await?;
        let code = self.new_code(u.id, CodeFor::Address, Some(&address)).await?.ok_or_else(|| StoreError::Conflict("a code was sent just now, or too many today; please wait".into()))?;
        Ok((Letter { address, language: language.into(), name: u.info.display_name.clone() }, code))
    }
    pub async fn confirm_address(&self, user: Uuid, code: &str) -> Result<()> {
        let sealed = self.use_code(user, CodeFor::Address, code).await?.ok_or(StoreError::WrongCode)?.ok_or(StoreError::NotFound)?;
        sqlx::query("UPDATE users SET email = $2, email_since = now() WHERE id = $1").bind(user).bind(sealed).execute(&self.pool).await?;
        Ok(())
    }
    /// A code for a new password, if the account exists and has a confirmed address.
    pub async fn password_code(&self, username: &str) -> Result<Option<(Uuid, Letter, String)>> {
        let r = sqlx::query("SELECT id, email, language, display_name FROM users WHERE username = $1 AND email IS NOT NULL AND NOT deactivated AND NOT erased").bind(username.to_ascii_lowercase()).fetch_optional(&self.pool).await?;
        let Some(r) = r else { return Ok(None) };
        let id: Uuid = r.try_get("id")?;
        let to = Letter { address: self.open_address(id, r.try_get("email")?)?, language: r.try_get("language")?, name: r.try_get("display_name")? };
        Ok(self.new_code(id, CodeFor::Password, None).await?.map(|c| (id, to, c)))
    }
    /// Uses a code up. `None`: wrong, too old, or tried too often.
    pub async fn use_code(&self, user: Uuid, what: CodeFor, code: &str) -> Result<Option<Option<Vec<u8>>>> {
        let mut c = self.pool.acquire().await?;
        let ok = self.try_code(&mut c, user, what, code).await?;
        if ok.is_some() {
            sqlx::query("DELETE FROM email_codes WHERE user_id = $1 AND purpose = $2").bind(user).bind(what.as_str()).execute(&mut *c).await?;
        }
        Ok(ok)
    }
    /// Checks a code and counts the attempt, without using the code up.
    pub(crate) async fn try_code(&self, c: &mut PgConnection, user: Uuid, what: CodeFor, code: &str) -> Result<Option<Option<Vec<u8>>>> {
        let r = sqlx::query("UPDATE email_codes SET tries_left = tries_left - 1 WHERE user_id = $1 AND purpose = $2 AND tries_left > 0 AND expires_at > now() RETURNING code_mac, address").bind(user).bind(what.as_str()).fetch_optional(c).await?;
        let Some(r) = r else { return Ok(None) };
        let mac = self.mac("email code", &[user.as_bytes(), what.as_str().as_bytes(), vault::clean_code(code).as_bytes()]);
        Ok(if primitives::constant_time_eq(&r.try_get::<Vec<u8>, _>("code_mac")?, &mac) { Some(r.try_get("address")?) } else { None })
    }

    // ---- Notices ----

    pub async fn set_notify(&self, u: &User, n: &DefaultNotify) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("UPDATE users SET notify_app = $2, notify_mail = $3 WHERE id = $1").bind(u.id).bind(n.app.as_str()).bind(n.mail.as_str()).execute(&mut *tx).await?;
        // Whoever turns notices on wants to hear about what comes, not about what is there.
        sqlx::query("UPDATE channel_members m SET mailed_seq = c.last_seq FROM channels c WHERE c.id = m.channel_id AND m.member = $1 AND m.notify_mail IS NULL").bind(u.info.user.to_string()).execute(&mut *tx).await?;
        notify_person(&mut tx, &u.info.user).await?;
        tx.commit().await?;
        Ok(())
    }
    pub async fn set_channel_notify(&self, channel: ChannelId, u: &UserAddr, n: &ChannelNotify) -> Result<()> {
        let mut c = self.pool.acquire().await?;
        let k = sqlx::query("UPDATE channel_members SET notify_app = $3, notify_mail = $4, mailed_seq = CASE WHEN notify_mail IS DISTINCT FROM $4 THEN (SELECT last_seq FROM channels WHERE id = $1) ELSE mailed_seq END WHERE channel_id = $1 AND member = $2")
            .bind(channel.0).bind(u.to_string()).bind(n.app.map(|n| n.as_str())).bind(n.mail.map(|n| n.as_str())).execute(&mut *c).await?.rows_affected();
        if k == 0 { Err(StoreError::NotFound) } else { notify_person(&mut c, u).await }
    }

    /// People who should get an e-mail now. They count as informed from here on; take it back with
    /// [`Self::undo_notice`] if the e-mail could not be sent.
    pub async fn due_notices(&self) -> Result<Vec<DueNotice>> {
        let mut tx = self.pool.begin().await?;
        // Several server processes must not send the same notice twice.
        if !sqlx::query_scalar::<_, bool>("SELECT pg_try_advisory_xact_lock(7236002)").fetch_one(&mut *tx).await? {
            return Ok(vec![]);
        }
        let news = "SELECT u.id AS user_id, m.member, m.channel_id, greatest(m.read_seq, m.mailed_seq) AS since, m.mailed_seq, m.mailed_at, coalesce(m.notify_mail, u.notify_mail) AS often, c.name, c.level, c.kind, least(c.message_seq, m.frozen_seq) AS message_seq, u.email, u.language, u.display_name, coalesce((u.privacy->>'mail_names')::boolean, $2) AS names
             FROM users u JOIN channel_members m ON m.member = '@' || u.username || ':' || $1 JOIN channels c ON c.id = m.channel_id
             WHERE u.email IS NOT NULL AND NOT u.deactivated AND NOT u.erased AND coalesce(m.notify_mail, u.notify_mail) <> 'off' AND least(c.message_seq, m.frozen_seq) > greatest(m.read_seq, m.mailed_seq) AND NOT c.archived";
        // Messages of blocked people are no news.
        let counted = "e.channel_id = n.channel_id AND e.seq > n.since AND e.kind IN ('message','encrypted') AND NOT EXISTS (SELECT 1 FROM blocks b WHERE b.user_id = n.user_id AND b.who IN (e.sender, substr(e.sender, strpos(e.sender, ':') + 1)))";
        // One due conversation is enough: the e-mail then mentions everything new, which means fewer e-mails.
        let sql = format!("WITH news AS ({news}), due AS (SELECT DISTINCT user_id FROM news n WHERE (mailed_at IS NULL OR mailed_at <= now() - CASE often WHEN 'hourly' THEN interval '1 hour' WHEN 'daily' THEN interval '1 day' WHEN 'weekly' THEN interval '7 days' ELSE interval '0' END)
                 AND (SELECT min(at) FROM events e WHERE {counted}) < now() - interval '1 minute' LIMIT 200)
             SELECT n.*, (SELECT count(*) FROM events e WHERE {counted}) AS n FROM news n JOIN due USING (user_id) ORDER BY n.user_id, lower(n.name), n.channel_id");
        let rows = sqlx::query(sqlx::AssertSqlSafe(sql)).bind(&self.server).bind(self.usual_privacy().mail_names).fetch_all(&mut *tx).await?;
        let mut out: Vec<DueNotice> = vec![];
        for r in rows.iter().filter(|r| r.try_get::<i64, _>("n").is_ok_and(|n| n > 0)) {
            let (user, member): (Uuid, String) = (r.try_get("user_id")?, r.try_get("member")?);
            let channel: Uuid = r.try_get("channel_id")?;
            if out.last().is_none_or(|d| d.member != member) {
                out.push(DueNotice { to: Letter { address: self.open_address(user, r.try_get("email")?)?, language: r.try_get("language")?, name: r.try_get("display_name")? }, items: vec![], brief: !r.try_get::<bool, _>("names")?, member: member.clone(), before: vec![] });
            }
            let d = out.last_mut().expect("added above");
            let open = r.try_get("names")? && r.try_get::<&str, _>("level")? == "open" && r.try_get::<&str, _>("kind")? == "channel";
            d.items.push((open.then(|| r.try_get("name")).transpose()?, r.try_get("n")?));
            d.before.push((channel, r.try_get("mailed_seq")?, r.try_get("mailed_at")?));
            sqlx::query("UPDATE channel_members SET mailed_seq = $3, mailed_at = now() WHERE channel_id = $1 AND member = $2").bind(channel).bind(&member).bind(r.try_get::<i64, _>("message_seq")?).execute(&mut *tx).await?;
        }
        tx.commit().await?;
        Ok(out)
    }
    pub async fn undo_notice(&self, d: &DueNotice) -> Result<()> {
        for (ch, seq, at) in &d.before {
            sqlx::query("UPDATE channel_members SET mailed_seq = $3, mailed_at = $4 WHERE channel_id = $1 AND member = $2").bind(ch).bind(&d.member).bind(seq).bind(at).execute(&self.pool).await?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::check_address;

    #[test]
    fn addresses_cannot_carry_anything_else() {
        assert_eq!(check_address(" anna.berger+x@mail.example.org ").unwrap(), "anna.berger+x@mail.example.org");
        for a in ["", "anna", "@example.org", "anna@", "anna@localhost", "a@b@c.org", "anna@example.org,eve@evil.org", "anna@example.org\r\nBcc: eve@evil.org", "<anna@example.org>", "-oQ@example.org"] {
            assert!(check_address(a).is_err(), "{a:?}");
        }
    }
}
