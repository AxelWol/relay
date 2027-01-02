//! Everything Relay keeps in PostgreSQL.
//!
//! Permission checks that depend on stored state happen here, inside the same transaction as the
//! change, so two simultaneous requests cannot slip past them.

pub mod accounts;
pub mod admin;
pub mod audit;
pub mod avatars;
pub mod backup;
pub mod cards;
pub mod channels;
pub mod config;
pub mod files;
pub mod groups;
pub mod logo;
pub mod mail;
pub mod manage;
pub mod peers;
pub mod privacy;
pub mod reach;
pub mod recover;
pub mod signin;
pub mod teams;
pub mod welcome;
#[cfg(feature = "testing")]
pub mod testing;

pub use accounts::*;
pub use admin::*;
pub use audit::AuditHead;
pub use channels::*;
pub use config::{Config, Effective, Limits, Mail, Rate};
pub use files::*;
pub(crate) use groups::*;
pub use mail::*;
pub use peers::*;
pub use reach::{Accepted, Answered, Ask, Rules};
pub use recover::*;
pub use signin::{CONFIRMED_MINUTES, MAX_DEVICES};
pub use manage::ManageChannel;
pub use teams::*;

use relay_crypto::Key;
use relay_proto::{OrgRecoveryInfo, Page, ServerSettings, UserAddr};
use sqlx::{PgPool, Row, postgres::{PgPoolOptions, PgRow}};
use uuid::Uuid;
use std::{sync::{Arc, RwLock}, time::Duration};

pub use sqlx;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("not found")]
    NotFound,
    #[error("{0}")]
    Forbidden(&'static str),
    #[error("{0}")]
    Conflict(String),
    #[error("the encryption epoch is {0:?} now")]
    StaleEpoch(Option<u64>),
    #[error("the code is not correct or too old")]
    WrongCode,
    #[error("this comes from a group; change the group, or its access here")]
    ByGroup,
    #[error("{0}")]
    TooMany(String),
    #[error("{0}")]
    NoSpace(String),
    #[error("{0}")]
    Invalid(String),
    #[error("database: {0}")]
    Db(#[from] sqlx::Error),
    #[error("stored data is damaged: {0}")]
    Corrupt(String),
    #[error("file: {0}")]
    Io(#[from] std::io::Error),
}
pub type Result<T, E = StoreError> = std::result::Result<T, E>;

impl StoreError {
    pub(crate) fn invalid(m: impl Into<String>) -> Self {
        Self::Invalid(m.into())
    }
}
impl From<serde_json::Error> for StoreError {
    fn from(e: serde_json::Error) -> Self {
        Self::Corrupt(e.to_string())
    }
}

/// PostgreSQL channel used to wake up waiting clients on every server process.
pub const NOTIFY: &str = "relay_changes";

/// Every step of the database schema.
pub static MIGRATIONS: sqlx::migrate::Migrator = sqlx::migrate!();

#[derive(Clone)]
pub struct Store {
    pub pool: PgPool,
    pub server: String,
    /// Protects sign-in proofs. Lives outside the database, so a stolen dump is not enough to
    /// guess passwords.
    pub(crate) mac_key: Key,
    pub(crate) seal_key: Key,
    settings: Arc<RwLock<Arc<ServerSettings>>>,
    recovery: Arc<RwLock<Option<OrgRecoveryInfo>>>,
    logo: Arc<RwLock<Option<Arc<logo::Logo>>>>,
    /// Set when the database came out of a backup.
    pub restored: Option<String>,
    pub(crate) restored_at: Option<chrono::DateTime<chrono::Utc>>,
    /// Limits and defaults from the configuration.
    pub rules: Rules,
}

impl Store {
    pub async fn connect(url: &str, master: &Key, server: &str) -> Result<Self> {
        let pool = PgPoolOptions::new()
            .max_connections(20)
            .acquire_timeout(Duration::from_secs(10))
            .connect(url)
            .await?;
        MIGRATIONS.run(&pool).await.map_err(|e| StoreError::Db(e.into()))?;
        let mut s = Self { pool, server: server.into(), mac_key: master.derive("relay server mac v1"), seal_key: master.derive("relay server seal v1"), settings: Arc::default(), recovery: Arc::default(), logo: Arc::default(), restored: None, restored_at: None, rules: Rules::default() };
        s.reload_settings().await?;
        (s.restored, s.restored_at) = s.setting::<backup::Restored>("restored").await?.map(|r| (r.id, r.at)).unzip();
        Ok(s)
    }

    /// What administrators changed. Kept in memory; a notice from the database refreshes it.
    pub fn settings(&self) -> Arc<ServerSettings> {
        self.settings.read().unwrap_or_else(|e| e.into_inner()).clone()
    }
    pub async fn reload_settings(&self) -> Result<()> {
        let s = self.setting::<ServerSettings>("server").await?.unwrap_or_default();
        let r = self.setting("org_recovery").await?;
        let l = self.setting("logo").await?.map(Arc::new);
        *self.settings.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(s);
        *self.recovery.write().unwrap_or_else(|e| e.into_inner()) = r;
        *self.logo.write().unwrap_or_else(|e| e.into_inner()) = l;
        Ok(())
    }
    /// How this organisation can restore access to accounts, if it can. Kept in memory as well.
    pub fn org_recovery(&self) -> Option<OrgRecoveryInfo> {
        self.recovery.read().unwrap_or_else(|e| e.into_inner()).clone()
    }
    pub async fn change_settings(&self, s: &ServerSettings) -> Result<()> {
        s.check().map_err(StoreError::invalid)?;
        for g in &s.default_groups {
            self.group(*g).await?;
        }
        // From before the name was reserved. The person would be part of every conversation with the bot.
        if s.welcome_bot == Some(true) && sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE username = $1)").bind(relay_proto::WELCOME_BOT).fetch_one(&self.pool).await? {
            return Err(StoreError::Conflict(format!("somebody has the user name {}, which the bot needs", relay_proto::WELCOME_BOT)));
        }
        self.set_setting("server", Some(s)).await?;
        self.switch_community(s.cards != Some(false)).await
    }
    pub fn session_days(&self) -> i32 {
        self.settings().session_days.map_or(SESSION_DAYS, |d| d as i32)
    }

    pub fn addr(&self, username: &str) -> Result<UserAddr> {
        UserAddr::new(username, &self.server).map_err(|e| StoreError::invalid(e.to_string()))
    }

    /// Username if the address belongs to this server.
    pub fn local<'a>(&self, a: &'a UserAddr) -> Option<&'a str> {
        (a.server() == self.server).then(|| a.name())
    }

    pub async fn ping(&self) -> Result<()> {
        sqlx::query("SELECT 1").execute(&self.pool).await?;
        Ok(())
    }
}

/// Pattern that finds the text anywhere, taken literally.
pub(crate) fn like(q: &str) -> String {
    format!("%{}%", q.trim().replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"))
}
/// Rows of a query with `count(*) OVER () AS total`.
pub(crate) fn page<T>(rows: &[PgRow], f: impl Fn(&PgRow) -> Result<T>) -> Result<Page<T>> {
    let total = rows.first().map_or(Ok(0), |r| r.try_get("total"))?;
    Ok(Page { items: rows.iter().map(f).collect::<Result<_>>()?, total })
}
pub(crate) fn taken(e: sqlx::Error, message: &str) -> StoreError {
    if e.as_database_error().is_some_and(|d| d.is_unique_violation()) { StoreError::Conflict(message.into()) } else { e.into() }
}

pub(crate) fn parse<T: std::str::FromStr>(s: &str) -> Result<T>
where
    T::Err: std::fmt::Display,
{
    s.parse().map_err(|e: T::Err| StoreError::Corrupt(e.to_string()))
}
