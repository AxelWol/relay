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
    /// Sustained requests per minute and person; short bursts may use a quarter of it at once.
    pub requests_per_minute: f64,
    /// New accounts per hour from one network address. Raise it while a whole office signs up.
    pub sign_ups_per_hour: f64,
    /// Without it, everything works except notices and new passwords by e-mail.
    pub mail: Option<Mail>,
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
        }
    }
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        let server = need("RELAY_SERVER_NAME")?;
        if !valid_server_name(&server) {
            return Err(format!("RELAY_SERVER_NAME '{server}' is not a host name"));
        }
        Ok(Self {
            display_name: var("RELAY_DISPLAY_NAME")?.unwrap_or_else(|| server.clone()),
            database_url: need("RELAY_DATABASE_URL")?,
            master_key: parse_master_key(&need("RELAY_MASTER_KEY")?)?,
            listen: var("RELAY_LISTEN")?.unwrap_or_else(|| "127.0.0.1:8080".into()),
            data_dir: var("RELAY_DATA_DIR")?.unwrap_or_else(|| "data".into()).into(),
            profile: var("RELAY_CRYPTO_PROFILE")?.map_or(Ok(CryptoProfile::default()), |s| s.parse())?,
            registration: match var("RELAY_REGISTRATION")? {
                Some(s) => s.parse().map_err(|e| format!("RELAY_REGISTRATION: {e}"))?,
                // The older setting. Whoever nobody has vouched for starts as a newcomer today.
                None if flag("RELAY_OPEN_REGISTRATION")? => Registration::Newcomer,
                None => Registration::Invite,
            },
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
