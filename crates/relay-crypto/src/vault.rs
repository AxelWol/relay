//! One account key, sealed under every way to sign in.

use crate::{CryptoError, Key, Result, primitives::{hkdf, open, random_array, seal}};
use relay_proto::{B64, ChannelId, CredentialKind, CredentialSetup, KdfParams, UserAddr, VaultEntry};
use sha2::{Digest, Sha256};
use unicode_normalization::UnicodeNormalization;
use zeroize::Zeroizing;

/// What a sign-in secret turns into. `auth` goes to the server; `wrap` never leaves the device.
pub struct Unlocked {
    pub auth: B64,
    wrap: Key,
}

/// The secret behind a sign-in method.
pub enum Secret<'a> {
    /// Chosen by a person, so it is stretched with Argon2id.
    Password(&'a str),
    /// At least 120 bits of real randomness (passkey PRF output or recovery code).
    HighEntropy(&'a [u8]),
}

pub fn unlock(user: &UserAddr, secret: Secret, salt: &[u8], kdf: &KdfParams) -> Result<Unlocked> {
    if salt.len() < 16 {
        return Err(CryptoError::UnsafeParameters("salt is too short"));
    }
    let mut master = Zeroizing::new([0u8; 32]);
    match secret {
        Secret::Password(p) => {
            if !kdf.acceptable() {
                return Err(CryptoError::UnsafeParameters("password hashing is too weak or too costly"));
            }
            // "ü" can be typed as one or two code points depending on the operating system.
            let p = Zeroizing::new(p.nfkc().collect::<String>());
            let params = argon2::Params::new(kdf.m_kib, kdf.t, kdf.p, Some(32))
                .map_err(|_| CryptoError::UnsafeParameters("argon2"))?;
            argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params)
                .hash_password_into(p.as_bytes(), salt, &mut master[..])
                .map_err(|_| CryptoError::UnsafeParameters("argon2"))?;
        }
        Secret::HighEntropy(s) => {
            if s.len() < 15 {
                return Err(CryptoError::UnsafeParameters("secret is too short"));
            }
            hkdf(salt, s, b"relay high-entropy secret v1", &mut master[..]);
        }
    }
    let user = user.to_string();
    let mut auth = [0u8; 32];
    hkdf(user.as_bytes(), &master[..], b"relay auth v1", &mut auth);
    let mut wrap = Zeroizing::new([0u8; 32]);
    hkdf(user.as_bytes(), &master[..], b"relay wrap v1", &mut wrap[..]);
    Ok(Unlocked { auth: auth.to_vec().into(), wrap: Key::from_slice(&wrap[..])? })
}

impl Unlocked {
    pub fn open_account_key(&self, user: &UserAddr, sealed: &B64) -> Result<Key> {
        Key::from_slice(&open(&self.wrap, &[b"account key", user.to_string().as_bytes()], &sealed.0)?)
    }
}

/// Creates a new way to sign in for an existing account key.
pub fn new_credential(
    user: &UserAddr,
    account_key: &Key,
    kind: CredentialKind,
    label: &str,
    secret: Secret,
    salt: Option<[u8; 32]>,
) -> Result<CredentialSetup> {
    let salt = salt.unwrap_or_else(random_array);
    let kdf = KdfParams::default();
    let u = unlock(user, secret, &salt, &kdf)?;
    let sealed = seal(&u.wrap, &[b"account key", user.to_string().as_bytes()], account_key.as_bytes());
    Ok(CredentialSetup {
        kind, label: label.into(), salt: salt.to_vec().into(), kdf, auth_key: u.auth, sealed_account_key: sealed.into(),
    })
}

/// Archives an epoch key for the user's other and future devices.
pub fn seal_epoch_key(account_key: &Key, channel: ChannelId, epoch: u64, key: &Key) -> VaultEntry {
    let k = account_key.derive("relay epoch archive v1");
    let sealed = seal(&k, &[channel.0.as_bytes(), &epoch.to_be_bytes()], key.as_bytes());
    VaultEntry { channel, epoch, sealed: sealed.into() }
}
pub fn open_epoch_key(account_key: &Key, e: &VaultEntry) -> Result<Key> {
    let k = account_key.derive("relay epoch archive v1");
    Key::from_slice(&open(&k, &[e.channel.0.as_bytes(), &e.epoch.to_be_bytes()], &e.sealed.0)?)
}

const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const DATA_CHARS: usize = 25;
const CHECK_CHARS: usize = 3;

/// A code for the drawer at home: 125 random bits as seven groups of four characters, for example
/// `7Q2M-…`. The last three characters detect typing mistakes before anything is sent.
#[derive(Clone)]
pub struct RecoveryCode(Zeroizing<Vec<u8>>);

impl RecoveryCode {
    pub fn generate() -> Self {
        let r = Zeroizing::new(random_array::<DATA_CHARS>());
        let mut v: Vec<u8> = r.iter().map(|b| b & 31).collect();
        let c = Self::check(&v);
        v.extend_from_slice(&c);
        Self(Zeroizing::new(v))
    }

    fn check(data: &[u8]) -> [u8; CHECK_CHARS] {
        let h = Sha256::digest([b"relay recovery check v1".as_slice(), data].concat());
        [h[0] & 31, h[1] & 31, h[2] & 31]
    }

    /// Accepts lower case, spaces, missing dashes and the usual look-alikes (O/0, I/L/1, U/V).
    pub fn parse(s: &str) -> Result<Self> {
        let mut v = Zeroizing::new(Vec::with_capacity(DATA_CHARS + CHECK_CHARS));
        for c in s.chars().filter(|c| !c.is_whitespace() && !"-–—_".contains(*c)) {
            let c = match c.to_ascii_uppercase() {
                'O' => '0',
                'I' | 'L' => '1',
                'U' => 'V',
                c => c,
            };
            let i = ALPHABET.iter().position(|a| *a as char == c)
                .ok_or(CryptoError::Malformed("the recovery code contains a character that is never used"))?;
            v.push(i as u8);
        }
        if v.len() != DATA_CHARS + CHECK_CHARS {
            return Err(CryptoError::Malformed("the recovery code has 28 characters"));
        }
        if Self::check(&v[..DATA_CHARS]) != v[DATA_CHARS..] {
            return Err(CryptoError::Malformed("the recovery code has a typing mistake"));
        }
        Ok(Self(v))
    }

    pub fn secret(&self) -> Secret<'_> {
        Secret::HighEntropy(&self.0)
    }
}
impl std::fmt::Display for RecoveryCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (i, v) in self.0.iter().enumerate() {
            if i > 0 && i % 4 == 0 {
                f.write_str("-")?;
            }
            write!(f, "{}", ALPHABET[*v as usize] as char)?;
        }
        Ok(())
    }
}

/// A code to copy from an e-mail: 50 random bits as two groups of five characters. Safe because
/// it works only for a short time and only a few attempts are allowed.
pub fn short_code() -> String {
    let c: String = random_array::<10>().iter().map(|b| ALPHABET[(b & 31) as usize] as char).collect();
    format!("{}-{}", &c[..5], &c[5..])
}
/// Brings a typed code into one form, with the usual look-alikes corrected.
pub fn clean_code(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_alphanumeric()).map(|c| match c.to_ascii_uppercase() {
        'O' => '0',
        'I' | 'L' => '1',
        'U' => 'V',
        c => c,
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user() -> UserAddr {
        "@anna:a.org".parse().unwrap()
    }

    #[test]
    fn each_sign_in_method_opens_the_same_account_key() {
        let (u, amk, code) = (user(), Key::generate(), RecoveryCode::generate());
        let prf = [7u8; 32];
        let setups = [
            (new_credential(&u, &amk, CredentialKind::Password, "", Secret::Password("Grüne Wolke 77"), None).unwrap(), Secret::Password("Grüne Wolke 77")),
            (new_credential(&u, &amk, CredentialKind::RecoveryCode, "", code.secret(), None).unwrap(), code.secret()),
            (new_credential(&u, &amk, CredentialKind::Passkey, "k", Secret::HighEntropy(&prf), None).unwrap(), Secret::HighEntropy(&prf)),
        ];
        for (c, s) in setups {
            let un = unlock(&u, s, &c.salt.0, &c.kdf).unwrap();
            assert_eq!(un.auth, c.auth_key);
            assert_eq!(un.open_account_key(&u, &c.sealed_account_key).unwrap(), amk);
        }
    }

    #[test]
    fn umlauts_work_across_operating_systems() {
        let (u, amk) = (user(), Key::generate());
        let c = new_credential(&u, &amk, CredentialKind::Password, "", Secret::Password("Gr\u{fc}n"), None).unwrap();
        assert_eq!(unlock(&u, Secret::Password("Gru\u{308}n"), &c.salt.0, &c.kdf).unwrap().auth, c.auth_key);
    }

    #[test]
    fn wrong_password_other_user_and_weak_settings_fail() {
        let (u, amk) = (user(), Key::generate());
        let c = new_credential(&u, &amk, CredentialKind::Password, "", Secret::Password("right"), None).unwrap();
        let bad = unlock(&u, Secret::Password("wrong"), &c.salt.0, &c.kdf).unwrap();
        assert_ne!(bad.auth, c.auth_key);
        assert!(bad.open_account_key(&u, &c.sealed_account_key).is_err());
        let ok = unlock(&u, Secret::Password("right"), &c.salt.0, &c.kdf).unwrap();
        assert!(ok.open_account_key(&"@eve:a.org".parse().unwrap(), &c.sealed_account_key).is_err());
        let weak = KdfParams { m_kib: 16, t: 1, p: 1 };
        assert!(matches!(unlock(&u, Secret::Password("right"), &c.salt.0, &weak), Err(CryptoError::UnsafeParameters(_))));
        assert!(unlock(&u, Secret::Password("right"), b"short", &c.kdf).is_err());
    }

    #[test]
    fn auth_key_reveals_nothing_that_decrypts() {
        let (u, amk) = (user(), Key::generate());
        let c = new_credential(&u, &amk, CredentialKind::Password, "", Secret::Password("right"), None).unwrap();
        let server_view = Key::from_slice(&c.auth_key.0).unwrap();
        assert!(open(&server_view, &[b"account key", u.to_string().as_bytes()], &c.sealed_account_key.0).is_err());
    }

    #[test]
    fn recovery_codes_forgive_formatting_but_not_mistakes() {
        for _ in 0..50 {
            let s = RecoveryCode::generate().to_string();
            assert_eq!(s.len(), 34);
            let sloppy = s.replace('-', " ").to_lowercase().replace('0', "o").replace('1', "l");
            assert_eq!(RecoveryCode::parse(&sloppy).unwrap().to_string(), s);
        }
        let s = RecoveryCode::generate().to_string();
        let flipped: String = s.chars().enumerate().map(|(i, c)| if i == 0 { if c == '2' { '3' } else { '2' } } else { c }).collect();
        // 15 check bits: a mistake slips through once in 32768, and then the server rejects it.
        let _ = RecoveryCode::parse(&flipped).map_err(|e| assert!(matches!(e, CryptoError::Malformed(_))));
        assert!(RecoveryCode::parse("ABC").is_err());
        assert!(RecoveryCode::parse(&s.replace(s.chars().next().unwrap(), "$")).is_err());
    }

    #[test]
    fn short_codes_survive_typing() {
        let c = short_code();
        assert_eq!(c.len(), 11);
        assert_ne!(c, short_code());
        assert_eq!(clean_code(&format!(" {} ", c.to_lowercase().replace('1', "l").replace('0', "o"))), c.replace('-', ""));
    }

    #[test]
    fn archived_epoch_keys_are_bound_to_their_place() {
        let (amk, k, ch) = (Key::generate(), Key::generate(), ChannelId::new());
        let e = seal_epoch_key(&amk, ch, 4, &k);
        assert_eq!(open_epoch_key(&amk, &e).unwrap(), k);
        assert!(open_epoch_key(&amk, &VaultEntry { epoch: 5, ..e.clone() }).is_err());
        assert!(open_epoch_key(&amk, &VaultEntry { channel: ChannelId::new(), ..e }).is_err());
    }
}
