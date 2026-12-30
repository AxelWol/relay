//! The account key as a file: one more way to sign in, for a USB stick or a safe.
//!
//! The file holds a random secret of its own, not the account key. Making a new file therefore
//! ends the use of an older one, exactly like a new recovery code does.

use crate::{CryptoError, Key, Result, vault::{Secret, new_credential, unlock}};
use relay_proto::{B64, CredentialKind, KdfParams, UserAddr};
use serde::{Deserialize, Serialize};

const FORMAT: &str = "relay-key-1";

#[derive(Serialize, Deserialize)]
struct File {
    format: String,
    user: UserAddr,
    created: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    secret: Option<B64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    protected: Option<Protected>,
}
/// The secret, sealed with a passphrase.
#[derive(Serialize, Deserialize)]
struct Protected {
    salt: B64,
    kdf: KdfParams,
    sealed: B64,
}

/// A key file that was read. `secret` signs in as [`CredentialKind::KeyFile`].
pub struct Opened {
    pub user: UserAddr,
    pub secret: Key,
}

/// Writes a file for `secret`. `created` is a date for people who find the file years later.
pub fn write(user: &UserAddr, secret: &Key, created: &str, passphrase: Option<&str>) -> Result<String> {
    let mut f = File { format: FORMAT.into(), user: user.clone(), created: created.into(), secret: None, protected: None };
    match passphrase.filter(|p| !p.is_empty()) {
        Some(p) => {
            let c = new_credential(user, secret, CredentialKind::KeyFile, "", Secret::Password(p), None)?;
            f.protected = Some(Protected { salt: c.salt, kdf: c.kdf, sealed: c.sealed_account_key });
        }
        None => f.secret = Some(secret.as_bytes().as_slice().into()),
    }
    serde_json::to_string_pretty(&f).map(|s| s + "\n").map_err(|_| CryptoError::Malformed("key file"))
}

/// Whether the file needs a passphrase. Fails if it is no key file at all.
pub fn needs_passphrase(text: &str) -> Result<bool> {
    Ok(parse(text)?.protected.is_some())
}
fn parse(text: &str) -> Result<File> {
    let f: File = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_| CryptoError::Malformed("this is not a key file of Relay"))?;
    if f.format != FORMAT || f.secret.is_some() == f.protected.is_some() {
        return Err(CryptoError::Malformed("this key file is damaged or from a newer version"));
    }
    Ok(f)
}
pub fn read(text: &str, passphrase: Option<&str>) -> Result<Opened> {
    let f = parse(text)?;
    let secret = match (f.secret, f.protected) {
        (Some(s), _) => Key::from_slice(&s.0)?,
        (_, Some(p)) => unlock(&f.user, Secret::Password(passphrase.unwrap_or_default()), &p.salt.0, &p.kdf)?.open_account_key(&f.user, &p.sealed)?,
        _ => return Err(CryptoError::Malformed("key file")),
    };
    Ok(Opened { user: f.user, secret })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_can_be_read_again_and_a_passphrase_protects_them() {
        let (u, k): (UserAddr, _) = ("@anna:a.org".parse().unwrap(), Key::generate());
        let open = write(&u, &k, "2027-01-01", None).unwrap();
        assert!(!needs_passphrase(&open).unwrap());
        let o = read(&format!("\u{feff}{open}"), None).unwrap();
        assert!(o.user == u && o.secret == k);

        let safe = write(&u, &k, "2027-01-01", Some("drei kleine Wörter")).unwrap();
        assert!(needs_passphrase(&safe).unwrap() && !safe.contains("secret"));
        assert!(read(&safe, Some("drei kleine Wörter")).unwrap().secret == k);
        assert!(matches!(read(&safe, Some("falsch")), Err(CryptoError::Decrypt)));
        assert!(read(&safe, None).is_err());
        assert!(matches!(read("{}", None), Err(CryptoError::Malformed(_))));
        assert!(read("Hallo", None).is_err());
    }
}
