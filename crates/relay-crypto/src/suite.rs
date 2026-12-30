//! Algorithm choice, in one place, so it can change when recommendations change.

use crate::{CryptoError, Result, primitives::encode};
use openmls_rust_crypto::RustCrypto;
use openmls_traits::{crypto::OpenMlsCrypto, types::{Ciphersuite, HpkeCiphertext, SignatureScheme}};
use relay_proto::CryptoProfile;
use zeroize::Zeroizing;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Suite(pub CryptoProfile);

/// Signature key pair.
#[derive(Clone)]
pub struct SigningKey {
    pub private: Zeroizing<Vec<u8>>,
    pub public: Vec<u8>,
}

/// Key pair for encrypting to somebody (used for organisation recovery).
pub struct HpkePair {
    pub private: Zeroizing<Vec<u8>>,
    pub public: Vec<u8>,
}

impl Suite {
    pub fn mls(self) -> Ciphersuite {
        match self.0 {
            CryptoProfile::HybridPq => Ciphersuite::MLS_128_MLKEM768X25519_AES256GCM_SHA384_Ed25519,
            CryptoProfile::BsiC1 => Ciphersuite::MLS_256_DHKEMP384_AES256GCM_SHA384_P384,
        }
    }
    pub fn signature_scheme(self) -> SignatureScheme {
        self.mls().signature_algorithm()
    }

    pub fn generate_signing_key(self) -> Result<SigningKey> {
        let (private, public) = RustCrypto::default()
            .signature_key_gen(self.signature_scheme())
            .map_err(|e| CryptoError::Group(e.to_string()))?;
        Ok(SigningKey { private: private.into(), public })
    }

    /// Signs `fields` for one purpose; a signature for one purpose is invalid for any other.
    pub fn sign(self, purpose: &str, fields: &[&[u8]], key: &SigningKey) -> Result<Vec<u8>> {
        RustCrypto::default()
            .sign(self.signature_scheme(), &Self::tbs(purpose, fields), &key.private)
            .map_err(|_| CryptoError::Signature)
    }
    pub fn verify(self, purpose: &str, fields: &[&[u8]], public: &[u8], signature: &[u8]) -> Result<()> {
        RustCrypto::default()
            .verify_signature(self.signature_scheme(), &Self::tbs(purpose, fields), public, signature)
            .map_err(|_| CryptoError::Signature)
    }
    fn tbs(purpose: &str, fields: &[&[u8]]) -> Vec<u8> {
        [encode(&[b"relay signature v1", purpose.as_bytes()]), encode(fields)].concat()
    }

    pub fn hpke_keypair(self, seed: &[u8]) -> Result<HpkePair> {
        let k = RustCrypto::default()
            .derive_hpke_keypair(self.mls().hpke_config(), seed)
            .map_err(|e| CryptoError::Group(e.to_string()))?;
        Ok(HpkePair { private: k.private.to_vec().into(), public: k.public })
    }
    pub fn hpke_seal(self, public: &[u8], info: &[u8], plain: &[u8]) -> Result<Vec<u8>> {
        let c = RustCrypto::default()
            .hpke_seal(self.mls().hpke_config(), public, info, b"", plain)
            .map_err(|_| CryptoError::Malformed("recipient key"))?;
        Ok(encode(&[c.kem_output.as_slice(), c.ciphertext.as_slice()]))
    }
    pub fn hpke_open(self, private: &[u8], info: &[u8], sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
        let (kem, rest) = take(sealed).ok_or(CryptoError::Malformed("sealed box"))?;
        let (ct, _) = take(rest).ok_or(CryptoError::Malformed("sealed box"))?;
        let c = HpkeCiphertext { kem_output: kem.to_vec().into(), ciphertext: ct.to_vec().into() };
        RustCrypto::default()
            .hpke_open(self.mls().hpke_config(), &c, private, info, b"")
            .map(Zeroizing::new)
            .map_err(|_| CryptoError::Decrypt)
    }
}

fn take(b: &[u8]) -> Option<(&[u8], &[u8])> {
    let (len, rest) = b.split_at_checked(4)?;
    rest.split_at_checked(u32::from_be_bytes(len.try_into().ok()?) as usize)
}
