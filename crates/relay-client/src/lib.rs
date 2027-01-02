//! The part of a Relay client that is the same everywhere.
//!
//! The React app uses it through WebAssembly, the Rust app and bots use it directly. User
//! interfaces ask for a [`view::Snapshot`] and [`view::Timeline`]s and call the methods of
//! [`Client`]; they never touch keys.

pub mod avatar;
pub mod backup;
pub mod client;
mod cards;
pub mod channel;
pub mod format;
pub mod http;
pub mod prefs;
pub mod state;
pub mod storage;
pub mod transcript;
pub mod view;
pub mod people;
pub mod lock;
pub mod measure;
pub mod scam;
pub mod scrub;
mod zip;
#[cfg(target_arch = "wasm32")]
pub mod web;

pub use relay_crypto::Key;
pub use client::{Client, EarlierKeys, Login, NewStart, Register, Registered, Reset, Secret};
pub use storage::{MemoryStorage, Storage};

use relay_crypto::CryptoError;
use relay_proto::{ApiError, ErrorCode};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{}", .0.message)]
    Api(ApiError),
    #[error("no connection to the server")]
    Offline(String),
    #[error(transparent)]
    Crypto(#[from] CryptoError),
    /// The identity key of a person is not the one this device knows.
    #[error("the security key of {0} has changed")]
    IdentityChanged(String),
    #[error("this device is waiting to be let into the encrypted channel")]
    Waiting,
    #[error("{1}")]
    Invalid(&'static str, &'static str),
    /// Something on a card does not belong there. Contains the entry.
    #[error("{1}")]
    Card(&'static str, String),
    #[error("this device could not save its data: {0}")]
    Storage(String),
}
impl Error {
    /// Stable name for translations.
    pub fn code(&self) -> String {
        match self {
            Self::Api(e) => serde_json::to_value(e.code).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default(),
            Self::Offline(_) => "offline".into(),
            Self::Crypto(CryptoError::Decrypt) => "wrong_secret".into(),
            Self::Crypto(_) => "crypto".into(),
            Self::IdentityChanged(_) => "identity_changed".into(),
            Self::Waiting => "waiting".into(),
            Self::Invalid(c, _) | Self::Card(c, _) => (*c).into(),
            Self::Storage(_) => "storage".into(),
        }
    }
    pub(crate) fn is(&self, c: ErrorCode) -> bool {
        matches!(self, Self::Api(e) if e.code == c)
    }
}
pub type Result<T, E = Error> = std::result::Result<T, E>;
