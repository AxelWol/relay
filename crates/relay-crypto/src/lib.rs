//! Cryptography for Relay.
//!
//! The design in one paragraph: every account owns a random *account key*. It is sealed separately
//! under each way to sign in (password, passkey, recovery code), so one sign-in unlocks everything.
//! Encrypted channels use MLS (RFC 9420) to agree on one *epoch key* per membership state. Messages
//! are sealed with the epoch key, and epoch keys are archived under the account key. That is why a
//! new device can read the whole history without asking another device for anything.
//!
//! See `docs/security/cryptography.md` for the reasoning and the limits of this design.

pub mod attachment;
pub mod keyfile;
pub mod log;
pub mod primitives;
pub mod recovery;
pub mod totp;
pub mod vault;

#[cfg(feature = "mls")]
pub mod group;
#[cfg(feature = "mls")]
pub mod identity;
#[cfg(feature = "mls")]
pub mod message;
#[cfg(feature = "mls")]
pub mod suite;

pub use primitives::{Key, random, random_array};

#[derive(Debug, thiserror::Error)]
pub enum CryptoError {
    /// Wrong key or altered data. Deliberately does not say which.
    #[error("decryption failed: wrong key or altered data")]
    Decrypt,
    #[error("signature check failed")]
    Signature,
    #[error("malformed data: {0}")]
    Malformed(&'static str),
    #[error("the server asked for unsafe settings: {0}")]
    UnsafeParameters(&'static str),
    #[error("someone unexpected is in the encryption group: {0}")]
    UntrustedMember(String),
    #[error("not part of this encryption group")]
    NoGroup,
    #[error("encryption group: {0}")]
    Group(String),
}
pub type Result<T, E = CryptoError> = std::result::Result<T, E>;
