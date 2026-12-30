use crate::{CryptoError, Result};
use aes_gcm::{Aes256Gcm, KeyInit, aead::{Aead, Payload}};
use hkdf::Hkdf;
use sha2::Sha384;
use subtle::ConstantTimeEq;
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

pub fn random_array<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    // Continuing without randomness would silently destroy all guarantees.
    getrandom::fill(&mut b).expect("the operating system provides no secure randomness");
    b
}

pub fn random(len: usize) -> Vec<u8> {
    let mut b = vec![0u8; len];
    getrandom::fill(&mut b).expect("the operating system provides no secure randomness");
    b
}

/// 256-bit symmetric key. Wiped from memory when dropped and never printed.
#[derive(Clone, Zeroize, ZeroizeOnDrop)]
pub struct Key([u8; 32]);

impl Key {
    pub fn generate() -> Self {
        Self(random_array())
    }
    pub fn from_slice(b: &[u8]) -> Result<Self> {
        b.try_into().map(Self).map_err(|_| CryptoError::Malformed("key length"))
    }
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
    /// Independent key for one purpose.
    pub fn derive(&self, purpose: &str) -> Self {
        let mut out = [0u8; 32];
        hkdf(&[], &self.0, purpose.as_bytes(), &mut out);
        Self(out)
    }
}
impl std::fmt::Debug for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Key(..)")
    }
}
impl PartialEq for Key {
    fn eq(&self, other: &Self) -> bool {
        self.0.ct_eq(&other.0).into()
    }
}
impl Eq for Key {}

pub fn hkdf(salt: &[u8], secret: &[u8], info: &[u8], out: &mut [u8]) {
    Hkdf::<Sha384>::new(Some(salt), secret).expand(info, out).expect("output length is fixed and small");
}

/// Encodes fields so that no two different lists give the same bytes.
pub fn encode(fields: &[&[u8]]) -> Vec<u8> {
    let mut v = Vec::with_capacity(fields.iter().map(|f| f.len() + 4).sum());
    for f in fields {
        v.extend_from_slice(&(f.len() as u32).to_be_bytes());
        v.extend_from_slice(f);
    }
    v
}

const SALT: usize = 32;
const COMMIT: usize = 32;

struct OneTime {
    cipher: Aes256Gcm,
    nonce: [u8; 12],
    commitment: [u8; COMMIT],
}

/// A fresh key and nonce per message: no counters to keep and no nonce that could repeat.
fn one_time(key: &Key, salt: &[u8]) -> OneTime {
    let mut okm = Zeroizing::new([0u8; 32 + 12 + COMMIT]);
    hkdf(salt, &key.0, b"relay seal v1", &mut okm[..]);
    OneTime {
        cipher: Aes256Gcm::new_from_slice(&okm[..32]).expect("32-byte key"),
        nonce: okm[32..44].try_into().expect("12 bytes"),
        commitment: okm[44..].try_into().expect("32 bytes"),
    }
}

/// Authenticated encryption: `salt(32) || key commitment(32) || AES-256-GCM ciphertext`.
///
/// The commitment binds the ciphertext to one key. Plain GCM does not, which would let a sender
/// craft one message that reads differently for different people.
pub fn seal(key: &Key, context: &[&[u8]], plaintext: &[u8]) -> Vec<u8> {
    let salt = random_array::<SALT>();
    let k = one_time(key, &salt);
    let ct = k.cipher
        .encrypt(&k.nonce.into(), Payload { msg: plaintext, aad: &encode(context) })
        .expect("message is far below the AES-GCM limit");
    [&salt[..], &k.commitment, &ct].concat()
}

pub fn open(key: &Key, context: &[&[u8]], sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    if sealed.len() < SALT + COMMIT + 16 {
        return Err(CryptoError::Decrypt);
    }
    let k = one_time(key, &sealed[..SALT]);
    if !bool::from(k.commitment.ct_eq(&sealed[SALT..SALT + COMMIT])) {
        return Err(CryptoError::Decrypt);
    }
    k.cipher
        .decrypt(&k.nonce.into(), Payload { msg: &sealed[SALT + COMMIT..], aad: &encode(context) })
        .map(Zeroizing::new)
        .map_err(|_| CryptoError::Decrypt)
}

pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.ct_eq(b).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seals_and_opens() {
        let k = Key::generate();
        let s = seal(&k, &[b"ctx", b"1"], b"hello");
        assert_eq!(&open(&k, &[b"ctx", b"1"], &s).unwrap()[..], b"hello");
    }

    #[test]
    fn every_flipped_byte_is_detected() {
        let k = Key::generate();
        let s = seal(&k, &[b"ctx"], b"hello");
        for i in 0..s.len() {
            let mut bad = s.clone();
            bad[i] ^= 1;
            assert!(open(&k, &[b"ctx"], &bad).is_err(), "byte {i}");
        }
        assert!(open(&k, &[b"ctx"], &s[..s.len() - 1]).is_err());
        assert!(open(&k, &[b"ctx"], &[]).is_err());
    }

    #[test]
    fn context_and_key_are_bound() {
        let (k, k2) = (Key::generate(), Key::generate());
        let s = seal(&k, &[b"ab", b"c"], b"x");
        assert!(open(&k, &[b"a", b"bc"], &s).is_err(), "field boundaries must matter");
        assert!(open(&k2, &[b"ab", b"c"], &s).is_err());
    }

    #[test]
    fn same_message_never_looks_the_same() {
        let k = Key::generate();
        assert_ne!(seal(&k, &[], b"x"), seal(&k, &[], b"x"));
    }

    #[test]
    fn hkdf_sha384_known_answer() {
        // RFC 5869 test case 1 input, checked against OpenSSL's HKDF-SHA-384.
        let mut out = [0u8; 42];
        hkdf(&(0u8..=0x0c).collect::<Vec<_>>(), &[0x0b; 22], &(0xf0u8..=0xf9).collect::<Vec<_>>(), &mut out);
        let hex: String = out.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(hex, "9b5097a86038b805309076a44b3a9f38063e25b516dcbf369f394cfab43685f748b6457763e4f0204fc5");
    }

    #[test]
    fn debug_output_hides_keys() {
        assert_eq!(format!("{:?}", Key::generate()), "Key(..)");
    }
}
