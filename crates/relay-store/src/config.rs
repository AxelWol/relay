//! Settings shared by the server and the admin tool, read from environment variables. Each secret
//! can also come from a file (`..._FILE`), which is how Docker passes secrets.

use base64::{Engine, engine::general_purpose::STANDARD};
use relay_crypto::Key;
use relay_proto::{CryptoProfile, Registration, valid_server_name};
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct Config {
    pub server: String,
    pub display_name: String,
    pub database_url: String,
    pub master_key: Key,
    pub listen: String,
    pub data_dir: PathBuf,
    pub profile: CryptoProfile,
    /// Who can sign up without an invitation. Administrators can change it later in the settings.
    pub registration: Registration,
    pub max_upload: u64,
    pub imprint_url: Option<String>,
    pub privacy_url: Option<String>,
    /// Take the client address from `X-Forwarded-For`. Only correct behind a reverse proxy.
    pub trust_proxy: bool,
    pub audit_days: i32,
    /// Sustained requests per minute and person on all devices together; short bursts may use a
    /// quarter of it at once.
    pub requests_per_minute: f64,
    /// What one person can do in a certain time.
    pub limits: Limits,
    /// Defaults for privacy, and limits for what people store and whom they write to.
    pub rules: crate::Rules,
    /// New accounts per hour from one network address. Raise it while a whole office signs up.
    pub sign_ups_per_hour: f64,
    /// Without it, everything works except notices and new passwords by e-mail.
    pub mail: Option<Mail>,
}

/// So many at once, and then so many a minute.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rate {
    pub burst: f64,
    pub per_minute: f64,
}
/// Limits for one person. Somebody who is a little too fast is held back, not refused.
#[derive(Debug, Clone, PartialEq)]
pub struct Limits {
    /// Messages, reactions and changes of messages.
    pub send: Rate,
    /// New channels and conversations.
    pub create: Rate,
    /// Adding, removing and inviting people.
    pub add: Rate,
    /// Searching for messages, people and channels.
    pub search: Rate,
    /// Changes of the encryption of a channel.
    pub group: Rate,
    pub upload: Rate,
    /// Megabytes that changes of the encryption may take in a day.
    pub group_mb: f64,
}
impl Default for Limits {
    fn default() -> Self {
        let minute = |burst, per_minute| Rate { burst, per_minute };
        let hour = |burst, n: f64| Rate { burst, per_minute: n / 60.0 };
        Self { send: minute(30.0, 60.0), create: hour(5.0, 20.0), add: hour(50.0, 200.0), search: minute(20.0, 30.0), group: minute(20.0, 30.0), upload: minute(20.0, 30.0), group_mb: 50.0 }
    }
}
impl Limits {
    /// Reactions and other things that nobody gets a notice for, in one channel.
    pub fn unseen(&self) -> Rate {
        Rate { burst: self.send.burst / 3.0, per_minute: self.send.per_minute / 2.0 }
    }
    /// Changes of the encryption that add and remove nobody, in one channel.
    pub fn renewals(&self) -> Rate {
        Rate { burst: self.group.burst / 4.0, per_minute: self.group.per_minute / 3.0 }
    }
    /// Reads, for example, `send=30/60 create=5/20 strangers=10/3 space=5120`.
    pub fn read(text: &str, rules: &mut crate::Rules) -> Result<Self, String> {
        let mut l = Self::default();
        for part in text.split_whitespace() {
            let wrong = || format!("RELAY_LIMITS: '{part}' is not understood");
            let (name, value) = part.split_once('=').ok_or_else(wrong)?;
            let (a, b) = value.split_once('/').map_or((value, None), |(a, b)| (a, Some(b)));
            let number = |s: &str| s.parse::<u32>().map(f64::from).map_err(|_| wrong());
            let (a, b) = (number(a)?, b.map(number).transpose()?);
            let rate = |per: f64| match b {
                Some(b) if a >= 1.0 && b >= 1.0 => Ok(Rate { burst: a, per_minute: b / per }),
                _ => Err(wrong()),
            };
            match (name, b) {
                ("send", _) => l.send = rate(1.0)?,
                ("create", _) => l.create = rate(60.0)?,
                ("add", _) => l.add = rate(60.0)?,
                ("search", _) => l.search = rate(1.0)?,
                ("group", _) => l.group = rate(1.0)?,
                ("upload", _) => l.upload = rate(1.0)?,
                ("strangers", Some(b)) => rules.strangers = (a as i64, b as i64),
                ("group_mb", None) => l.group_mb = a,
                ("space", None) => rules.space = a as i64 * 1024 * 1024,
                _ => return Err(wrong()),
            }
        }
        Ok(l)
    }
}

/// How to send e-mail. The address of the mail server may contain a password, so it is never
/// shown or stored in the database.
#[derive(Clone)]
pub struct Mail {
    pub url: String,
    pub from: String,
}
impl std::fmt::Debug for Mail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Mail({})", self.from)
    }
}
impl Mail {
    fn from_env() -> Result<Option<Self>, String> {
        let Some(url) = var("RELAY_SMTP_URL")? else { return Ok(None) };
        Ok(Some(Self { url, from: need("RELAY_MAIL_FROM")? }))
    }
}

fn var(name: &str) -> Result<Option<String>, String> {
    if let Ok(path) = std::env::var(format!("{name}_FILE")) {
        return std::fs::read_to_string(&path).map(|s| Some(s.trim().to_owned()).filter(|s| !s.is_empty())).map_err(|e| format!("{name}_FILE ({path}): {e}"));
    }
    Ok(std::env::var(name).ok().filter(|s| !s.is_empty()))
}
fn need(name: &str) -> Result<String, String> {
    var(name)?.ok_or_else(|| format!("{name} is not set"))
}
fn flag(name: &str) -> Result<bool, String> {
    match var(name)?.as_deref() {
        None | Some("false" | "0" | "no") => Ok(false),
        Some("true" | "1" | "yes") => Ok(true),
        Some(x) => Err(format!("{name} must be true or false, not '{x}'")),
    }
}

pub fn parse_master_key(s: &str) -> Result<Key, String> {
    STANDARD.decode(s.trim()).ok().and_then(|b| Key::from_slice(&b).ok())
        .ok_or_else(|| "the master key must be 32 random bytes in base64; create one with: openssl rand -base64 32".into())
}

/// What applies: the settings of the administrators, and for every gap the environment.
pub trait Effective {
    fn with(&self, c: &Config) -> relay_proto::ServerSettings;
}
impl Effective for relay_proto::ServerSettings {
    fn with(&self, c: &Config) -> Self {
        let mail = c.mail.is_some();
        Self {
            display_name: Some(self.display_name.clone().unwrap_or_else(|| c.display_name.clone())),
            brand_color: self.brand_color.clone(),
            registration: Some(self.registration.unwrap_or(c.registration)),
            newcomer_days: self.newcomer_days,
            default_groups: self.default_groups.clone(),
            teams_by_admins: Some(self.teams_by_admins.unwrap_or(false)),
            channels_by_admins: Some(self.channels_by_admins.unwrap_or(false)),
            retention_days: self.retention_days,
            max_upload_mb: Some(self.max_upload_mb.unwrap_or((c.max_upload / 1024 / 1024) as u32)),
            session_days: Some(self.session_days.unwrap_or(crate::SESSION_DAYS as u32)),
            imprint_url: self.imprint_url.clone().or_else(|| c.imprint_url.clone()),
            privacy_url: self.privacy_url.clone().or_else(|| c.privacy_url.clone()),
            welcome_bot: Some(self.welcome_bot.unwrap_or(false)),
            welcome_message: self.welcome_message.clone(),
            cards: Some(self.cards.unwrap_or(true)),
            email_notices: Some(mail && self.email_notices.unwrap_or(true)),
            email_reset: Some(mail && self.email_reset.unwrap_or(true)),
            privacy: self.privacy,
        }
    }
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        let server = need("RELAY_SERVER_NAME")?;
        if !valid_server_name(&server) {
            return Err(format!("RELAY_SERVER_NAME '{server}' is not a host name"));
        }
        let registration = match var("RELAY_REGISTRATION")? {
            Some(s) => s.parse().map_err(|e| format!("RELAY_REGISTRATION: {e}"))?,
            // The older setting. Whoever nobody has vouched for starts as a newcomer today.
            None if flag("RELAY_OPEN_REGISTRATION")? => Registration::Newcomer,
            None => Registration::Invite,
        };
        let mut rules = crate::Rules { open: registration != Registration::Invite, ..Default::default() };
        let limits = Limits::read(&var("RELAY_LIMITS")?.unwrap_or_default(), &mut rules)?;
        Ok(Self {
            limits, rules, registration,
            display_name: var("RELAY_DISPLAY_NAME")?.unwrap_or_else(|| server.clone()),
            database_url: need("RELAY_DATABASE_URL")?,
            master_key: parse_master_key(&need("RELAY_MASTER_KEY")?)?,
            listen: var("RELAY_LISTEN")?.unwrap_or_else(|| "127.0.0.1:8080".into()),
            data_dir: var("RELAY_DATA_DIR")?.unwrap_or_else(|| "data".into()).into(),
            profile: var("RELAY_CRYPTO_PROFILE")?.map_or(Ok(CryptoProfile::default()), |s| s.parse())?,
            mail: Mail::from_env()?,
            max_upload: var("RELAY_MAX_UPLOAD_MB")?.map_or(Ok(200), |s| s.parse::<u64>().map_err(|e| format!("RELAY_MAX_UPLOAD_MB: {e}")))? * 1024 * 1024,
            imprint_url: var("RELAY_IMPRINT_URL")?,
            privacy_url: var("RELAY_PRIVACY_URL")?,
            trust_proxy: flag("RELAY_TRUST_PROXY")?,
            audit_days: var("RELAY_AUDIT_DAYS")?.map_or(Ok(365), |s| s.parse::<i32>().map_err(|e| format!("RELAY_AUDIT_DAYS: {e}")))?,
            requests_per_minute: var("RELAY_REQUESTS_PER_MINUTE")?.map_or(Ok(2400.0), |s| s.parse::<u32>().map(f64::from).map_err(|e| format!("RELAY_REQUESTS_PER_MINUTE: {e}")))?,
            sign_ups_per_hour: var("RELAY_SIGN_UPS_PER_HOUR")?.map_or(Ok(120.0), |s| s.parse::<u32>().map(f64::from).map_err(|e| format!("RELAY_SIGN_UPS_PER_HOUR: {e}")))?,
            server,
        })
    }

    /// The profile decides about everybody's keys, so it cannot change once accounts exist.
    pub async fn check_profile(&self, store: &crate::Store) -> crate::Result<()> {
        match store.setting::<CryptoProfile>("crypto_profile").await? {
            None => store.set_setting("crypto_profile", Some(&self.profile)).await,
            Some(p) if p == self.profile => Ok(()),
            Some(p) => Err(crate::StoreError::Invalid(format!("this database was set up with the crypto profile {}, but RELAY_CRYPTO_PROFILE says {}", p.as_str(), self.profile.as_str()))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_can_be_changed_one_by_one() {
        let mut rules = crate::Rules::default();
        let l = Limits::read("send=10/20 create=1/6  strangers=5/1 space=100 group_mb=7", &mut rules).unwrap();
        assert_eq!((l.send, l.create), (Rate { burst: 10.0, per_minute: 20.0 }, Rate { burst: 1.0, per_minute: 0.1 }));
        assert_eq!((l.search, l.group_mb, rules.strangers, rules.space), (Limits::default().search, 7.0, (5, 1), 100 << 20));
        assert_eq!(Limits::read("", &mut rules).unwrap(), Limits::default());
        for bad in ["send", "send=10", "send=0/5", "send=a/b", "sent=1/2", "space=1/2", "strangers=3", "send=-1/2"] { assert!(Limits::read(bad, &mut rules).is_err(), "{bad}"); }
    }
}
