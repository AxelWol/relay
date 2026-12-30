//! Optional recovery by the organisation, off by default.
//!
//! The recovery key exists only as shares held by different administrators (Shamir's scheme,
//! BSI TR-02102-1 chapter 7). A server that is broken into therefore gains nothing.

use crate::{CryptoError, Result, primitives::{random, random_array}};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

/// Multiplication in GF(2^8) without secret-dependent branches or table lookups.
fn mul(mut a: u8, mut b: u8) -> u8 {
    let mut r = 0;
    for _ in 0..8 {
        r ^= a & 0u8.wrapping_sub(b & 1);
        a = (a << 1) ^ (0x1b & 0u8.wrapping_sub(a >> 7));
        b >>= 1;
    }
    r
}
fn inv(a: u8) -> u8 {
    // a^254
    let mut r = 1;
    let mut p = a;
    for bit in 0..8 {
        if 254u8 >> bit & 1 == 1 {
            r = mul(r, p);
        }
        p = mul(p, p);
    }
    r
}

/// One administrator's part. Useless alone.
#[derive(Clone, PartialEq, Eq)]
pub struct Share {
    pub threshold: u8,
    pub index: u8,
    /// Tells shares of different setups apart.
    pub set: [u8; 4],
    data: Zeroizing<Vec<u8>>,
}

pub fn split(secret: &[u8], threshold: u8, shares: u8) -> Result<Vec<Share>> {
    if threshold < 2 || shares < threshold {
        return Err(CryptoError::UnsafeParameters("at least two people must be needed for recovery"));
    }
    let set = random_array();
    let coeff: Vec<Zeroizing<Vec<u8>>> = (1..threshold).map(|_| Zeroizing::new(random(secret.len()))).collect();
    Ok((1..=shares).map(|x| {
        let data = secret.iter().enumerate().map(|(i, s)| {
            // Horner's method, highest coefficient first.
            mul(coeff.iter().rev().fold(0, |acc, c| mul(acc, x) ^ c[i]), x) ^ s
        }).collect::<Vec<u8>>();
        Share { threshold, index: x, set, data: data.into() }
    }).collect())
}

pub fn combine(shares: &[Share]) -> Result<Zeroizing<Vec<u8>>> {
    let first = shares.first().ok_or(CryptoError::Malformed("no shares"))?;
    if shares.iter().any(|s| s.set != first.set || s.data.len() != first.data.len() || s.threshold != first.threshold) {
        return Err(CryptoError::Malformed("the shares belong to different recovery keys"));
    }
    let mut idx: Vec<u8> = shares.iter().map(|s| s.index).collect();
    idx.sort_unstable();
    idx.dedup();
    if idx.len() != shares.len() {
        return Err(CryptoError::Malformed("the same share was given twice"));
    }
    if shares.len() < first.threshold as usize {
        return Err(CryptoError::Malformed("not enough shares"));
    }
    let mut out = Zeroizing::new(vec![0u8; first.data.len()]);
    for s in shares {
        let l = shares.iter().filter(|o| o.index != s.index)
            .fold(1u8, |acc, o| mul(acc, mul(o.index, inv(o.index ^ s.index))));
        for (o, d) in out.iter_mut().zip(s.data.iter()) {
            *o ^= mul(*d, l);
        }
    }
    Ok(out)
}

impl std::fmt::Display for Share {
    /// `relay-share-<threshold>-<index>-<set>-<data>-<checksum>` in hex.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
        let body = format!("relay-share-{}-{}-{}-{}", self.threshold, self.index, hex(&self.set), hex(&self.data));
        write!(f, "{body}-{}", hex(&Sha256::digest(body.as_bytes())[..4]))
    }
}
impl std::fmt::Debug for Share {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Share({} of set {:02x?})", self.index, self.set)
    }
}
impl std::str::FromStr for Share {
    type Err = CryptoError;
    fn from_str(s: &str) -> Result<Self> {
        let bad = CryptoError::Malformed("this is not a valid recovery share");
        let s = s.trim();
        let Some((body, sum)) = s.rsplit_once('-') else { return Err(bad) };
        let unhex = |h: &str| -> Option<Vec<u8>> {
            (h.is_ascii() && h.len().is_multiple_of(2))
                .then(|| (0..h.len()).step_by(2).map(|i| u8::from_str_radix(&h[i..i + 2], 16).ok()).collect())?
        };
        if unhex(sum).as_deref() != Some(&Sha256::digest(body.as_bytes())[..4]) {
            return Err(CryptoError::Malformed("the recovery share has a typing mistake"));
        }
        let p: Vec<&str> = body.split('-').collect();
        let ["relay", "share", t, i, set, data] = p[..] else { return Err(bad) };
        match (t.parse(), i.parse(), unhex(set).and_then(|v| v.try_into().ok()), unhex(data)) {
            (Ok(threshold), Ok(index), Some(set), Some(data)) if index > 0 =>
                Ok(Self { threshold, index, set, data: data.into() }),
            _ => Err(bad),
        }
    }
}

#[cfg(feature = "mls")]
pub use org::*;

#[cfg(feature = "mls")]
mod org {
    use super::*;
    use crate::{Key, suite::Suite};
    use relay_proto::{B64, UserAddr};

    fn info(user: &UserAddr) -> Vec<u8> {
        crate::primitives::encode(&[b"relay org recovery v1", user.to_string().as_bytes()])
    }

    /// Creates the organisation's recovery key and immediately splits it. Returns the public key
    /// for the server and the shares for the administrators.
    pub fn setup(suite: Suite, threshold: u8, shares: u8) -> Result<(B64, Vec<Share>)> {
        // 64 bytes: X-Wing and P-384 both derive their keys from a seed of any length >= 32.
        let seed = Zeroizing::new(random_array::<64>());
        let pair = suite.hpke_keypair(&seed[..])?;
        Ok((pair.public.into(), split(&seed[..], threshold, shares)?))
    }
    pub fn seal_for_org(suite: Suite, org_key: &B64, user: &UserAddr, account_key: &Key) -> Result<B64> {
        suite.hpke_seal(&org_key.0, &info(user), account_key.as_bytes()).map(B64)
    }
    pub fn open_with_shares(suite: Suite, shares: &[Share], user: &UserAddr, sealed: &B64) -> Result<Key> {
        let pair = suite.hpke_keypair(&combine(shares)?)?;
        Key::from_slice(&suite.hpke_open(&pair.private, &info(user), &sealed.0)?)
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use relay_proto::CryptoProfile;

        #[test]
        fn two_of_three_admins_recover_an_account_but_one_cannot() {
            for p in [CryptoProfile::HybridPq, CryptoProfile::BsiC1] {
                let s = Suite(p);
                let (pk, sh) = setup(s, 2, 3).unwrap();
                let (u, k): (UserAddr, _) = ("@anna:a.org".parse().unwrap(), Key::generate());
                let sealed = seal_for_org(s, &pk, &u, &k).unwrap();
                for pair in [[0, 1], [0, 2], [1, 2], [2, 0]] {
                    let sel = pair.map(|i| sh[i].clone());
                    assert_eq!(open_with_shares(s, &sel, &u, &sealed).unwrap(), k);
                }
                assert!(open_with_shares(s, &sh[..1], &u, &sealed).is_err());
                assert!(open_with_shares(s, &sh[..2], &"@bob:a.org".parse().unwrap(), &sealed).is_err());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn field_arithmetic() {
        assert_eq!(mul(0x57, 0x83), 0xc1); // FIPS 197, section 4.2
        for a in 1..=255u8 {
            assert_eq!(mul(a, inv(a)), 1);
        }
    }

    #[test]
    fn any_threshold_subset_recovers() {
        let secret = random(64);
        let s = split(&secret, 3, 5).unwrap();
        for a in 0..5 { for b in a + 1..5 { for c in b + 1..5 {
            assert_eq!(*combine(&[s[a].clone(), s[b].clone(), s[c].clone()]).unwrap(), secret);
        }}}
        assert_eq!(*combine(&s).unwrap(), secret);
        assert!(combine(&s[..2]).is_err());
        assert!(combine(&[s[0].clone(), s[0].clone(), s[1].clone()]).is_err());
        let other = split(&secret, 3, 5).unwrap();
        assert!(combine(&[s[0].clone(), s[1].clone(), other[2].clone()]).is_err());
        assert!(split(&secret, 1, 3).is_err(), "one person alone must never be enough");
    }

    #[test]
    fn shares_survive_paper_and_catch_typos() {
        let s = split(b"0123456789abcdef", 2, 3).unwrap();
        let t = s[1].to_string();
        assert!(t.parse::<Share>().unwrap() == s[1]);
        let mut bad = t.clone().into_bytes();
        let i = t.len() / 2;
        bad[i] = if bad[i] == b'0' { b'1' } else { b'0' };
        assert!(String::from_utf8(bad).unwrap().parse::<Share>().is_err());
        assert!("hello".parse::<Share>().is_err());
        assert!("relay-share-ü".parse::<Share>().is_err());
    }
}
