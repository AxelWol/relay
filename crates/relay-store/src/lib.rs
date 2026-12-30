//! Everything Relay keeps in PostgreSQL.
//!
//! Permission checks that depend on stored state happen here, inside the same transaction as the
//! change, so two simultaneous requests cannot slip past them.

pub mod accounts;
pub mod admin;
pub mod channels;
pub mod config;
pub mod files;
pub mod peers;
pub mod privacy;
pub mod teams;
#[cfg(feature = "testing")]
pub mod testing;

pub use accounts::*;
pub use admin::*;
pub use channels::*;
pub use config::Config;
pub use files::*;
pub use peers::*;

use relay_crypto::Key;
use relay_proto::UserAddr;
use sqlx::{PgPool, postgres::PgPoolOptions};
use std::time::Duration;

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
    #[error("{0}")]
    Invalid(String),
    #[error("database: {0}")]
    Db(#[from] sqlx::Error),
    #[error("stored data is damaged: {0}")]
    Corrupt(String),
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

#[derive(Clone)]
pub struct Store {
    pub pool: PgPool,
    pub server: String,
    /// Protects sign-in proofs. Lives outside the database, so a stolen dump is not enough to
    /// guess passwords.
    pub(crate) mac_key: Key,
    pub(crate) seal_key: Key,
}

impl Store {
    pub async fn connect(url: &str, master: &Key, server: &str) -> Result<Self> {
        let pool = PgPoolOptions::new()
            .max_connections(20)
            .acquire_timeout(Duration::from_secs(10))
            .connect(url)
            .await?;
        sqlx::migrate!().run(&pool).await.map_err(|e| StoreError::Db(e.into()))?;
        Ok(Self { pool, server: server.into(), mac_key: master.derive("relay server mac v1"), seal_key: master.derive("relay server seal v1") })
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

pub(crate) fn parse<T: std::str::FromStr>(s: &str) -> Result<T>
where
    T::Err: std::fmt::Display,
{
    s.parse().map_err(|e: T::Err| StoreError::Corrupt(e.to_string()))
}
