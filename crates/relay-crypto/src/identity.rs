//! Who is who: one identity key per account, which certifies the account's devices.

use crate::{CryptoError, Key, Result, primitives::{encode, open, seal}, suite::{SigningKey, Suite}};
use relay_proto::{B64, DeviceCertificate, DeviceId, UserAddr};
use sha2::{Digest, Sha384, Sha512};

/// The secrets of an account. They exist in clear only on the user's devices.
#[derive(Clone)]
pub struct Account {
    pub user: UserAddr,
    pub key: Key,
    pub identity: SigningKey,
    pub suite: Suite,
}

impl Account {
    pub fn create(user: UserAddr, suite: Suite) -> Result<Self> {
        Ok(Self { user, key: Key::generate(), identity: suite.generate_signing_key()?, suite })
    }

    pub fn sealed_identity(&self) -> B64 {
        let user = self.user.to_string();
        seal(&self.key, &[b"identity", user.as_bytes(), &self.identity.public], &self.identity.private).into()
    }

    /// Rebuilds the account after sign-in. The public key is part of the seal, so a server cannot
    /// swap it.
    pub fn restore(user: UserAddr, suite: Suite, key: Key, identity_key: &B64, sealed_identity: &B64) -> Result<Self> {
        let private = open(&key, &[b"identity", user.to_string().as_bytes(), &identity_key.0], &sealed_identity.0)?;
        Ok(Self { user, key, identity: SigningKey { private, public: identity_key.0.clone() }, suite })
    }

    pub fn certify(&self, device: DeviceId, device_key: &[u8]) -> Result<DeviceCertificate> {
        let signature = self.suite.sign("device", &[&tbs(&self.user, device, device_key)], &self.identity)?;
        Ok(DeviceCertificate {
            user: self.user.clone(),
            device,
            device_key: device_key.into(),
            identity_key: self.identity.public.clone().into(),
            signature: signature.into(),
        })
    }
}

fn tbs(user: &UserAddr, device: DeviceId, key: &[u8]) -> Vec<u8> {
    encode(&[user.to_string().as_bytes(), device.0.as_bytes(), key])
}

/// Checks that the identity key named in the certificate really vouches for the device.
pub fn verify_certificate(suite: Suite, c: &DeviceCertificate) -> Result<()> {
    suite.verify("device", &[&tbs(&c.user, c.device, &c.device_key.0)], &c.identity_key.0, &c.signature.0)
        .map_err(|_| CryptoError::UntrustedMember(c.user.to_string()))
}

/// Short form of an identity key, enough to recognise it again.
pub fn fingerprint(key: &[u8]) -> [u8; FINGERPRINT] {
    let d = Sha384::digest(encode(&[b"relay known key v1", key]));
    std::array::from_fn(|i| d[i])
}
pub const FINGERPRINT: usize = 16;

/// Sixty digits that two people compare to rule out an impostor. Same result on both sides.
pub fn safety_number(a: (&UserAddr, &[u8]), b: (&UserAddr, &[u8])) -> String {
    let mut parts = [half(a.0, a.1), half(b.0, b.1)];
    parts.sort();
    let digits = parts.concat();
    digits.as_bytes().chunks(5).map(|c| std::str::from_utf8(c).expect("digits")).collect::<Vec<_>>().join(" ")
}

fn half(user: &UserAddr, key: &[u8]) -> String {
    let user = user.to_string();
    let mut h: Vec<u8> = Sha512::digest(encode(&[b"relay safety number v1", user.as_bytes(), key])).to_vec();
    // Makes searching for a look-alike number more expensive.
    for _ in 0..5200 {
        h = Sha512::digest([&h[..], key].concat()).to_vec();
    }
    h.chunks(5).take(6).map(|c| {
        let n = c.iter().fold(0u64, |a, b| (a << 8) | *b as u64);
        format!("{:05}", n % 100_000)
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use relay_proto::CryptoProfile;

    fn suites() -> [Suite; 2] {
        [Suite(CryptoProfile::HybridPq), Suite(CryptoProfile::BsiC1)]
    }

    #[test]
    fn account_survives_a_round_trip_through_the_server() {
        for s in suites() {
            let a = Account::create("@anna:a.org".parse().unwrap(), s).unwrap();
            let (pk, sealed) = (B64(a.identity.public.clone()), a.sealed_identity());
            let b = Account::restore(a.user.clone(), s, a.key.clone(), &pk, &sealed).unwrap();
            assert_eq!(b.identity.private, a.identity.private);
            let other = Account::create(a.user.clone(), s).unwrap();
            assert!(Account::restore(a.user.clone(), s, a.key.clone(), &other.identity.public.into(), &sealed).is_err(), "swapped key");
        }
    }

    #[test]
    fn certificates_bind_user_device_and_key() {
        for s in suites() {
            let a = Account::create("@anna:a.org".parse().unwrap(), s).unwrap();
            let dev = s.generate_signing_key().unwrap();
            let c = a.certify(DeviceId::new(), &dev.public).unwrap();
            verify_certificate(s, &c).unwrap();
            let eve = Account::create("@eve:a.org".parse().unwrap(), s).unwrap();
            for bad in [
                DeviceCertificate { user: eve.user.clone(), ..c.clone() },
                DeviceCertificate { device: DeviceId::new(), ..c.clone() },
                DeviceCertificate { device_key: eve.identity.public.clone().into(), ..c.clone() },
                DeviceCertificate { identity_key: eve.identity.public.clone().into(), ..c.clone() },
            ] {
                assert!(verify_certificate(s, &bad).is_err());
            }
        }
    }

    #[test]
    fn safety_numbers_agree_and_change_with_the_key() {
        let (a, b): (UserAddr, UserAddr) = ("@anna:a.org".parse().unwrap(), "@bob:b.org".parse().unwrap());
        let n = safety_number((&a, b"ka"), (&b, b"kb"));
        assert_eq!(n, safety_number((&b, b"kb"), (&a, b"ka")));
        assert_eq!(n.split(' ').count(), 12);
        assert!(n.chars().all(|c| c.is_ascii_digit() || c == ' '));
        assert_ne!(n, safety_number((&a, b"ka"), (&b, b"kc")));
    }
}
