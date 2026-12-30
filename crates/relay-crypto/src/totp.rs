//! Time-based one-time passwords (RFC 6238, SHA-1, 6 digits, 30 seconds): what every authenticator app supports.

use crate::primitives::{constant_time_eq, random};
use hmac::{Hmac, KeyInit, Mac};
use sha1::Sha1;

const STEP: u64 = 30;

pub fn new_secret() -> Vec<u8> {
    random(20)
}

fn code(secret: &[u8], counter: u64) -> String {
    let mut m = Hmac::<Sha1>::new_from_slice(secret).expect("any key length works");
    m.update(&counter.to_be_bytes());
    let h = m.finalize().into_bytes();
    let o = (h[19] & 15) as usize;
    let n = u32::from_be_bytes([h[o] & 0x7f, h[o + 1], h[o + 2], h[o + 3]]) % 1_000_000;
    format!("{n:06}")
}

pub fn code_at(secret: &[u8], unix_time: u64) -> String {
    code(secret, unix_time / STEP)
}

/// Accepts one step of clock difference. Returns the step used, which must be stored: a code whose
/// step is not greater than `last_used` was already spent.
pub fn verify(secret: &[u8], input: &str, unix_time: u64, last_used: u64) -> Option<u64> {
    let input: String = input.chars().filter(|c| !c.is_whitespace()).collect();
    let now = unix_time / STEP;
    let mut hit = None;
    for step in now.saturating_sub(1)..=now + 1 {
        if constant_time_eq(code(secret, step).as_bytes(), input.as_bytes()) && step > last_used {
            hit = Some(step);
        }
    }
    hit
}

pub fn base32(data: &[u8]) -> String {
    const A: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
    let (mut out, mut buf, mut bits) = (String::new(), 0u32, 0);
    for b in data {
        buf = (buf << 8) | *b as u32;
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(A[(buf >> bits) as usize & 31] as char);
        }
    }
    if bits > 0 {
        out.push(A[(buf << (5 - bits)) as usize & 31] as char);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc_6238_vectors() {
        let s = b"12345678901234567890";
        for (t, c) in [(59, "287082"), (1111111109, "081804"), (1111111111, "050471"), (1234567890, "005924"), (2000000000, "279037")] {
            assert_eq!(code_at(s, t), c);
        }
    }

    #[test]
    fn codes_work_once_and_only_near_their_time() {
        let s = new_secret();
        let step = verify(&s, &code_at(&s, 3000), 3010, 0).unwrap();
        assert!(verify(&s, &code_at(&s, 3000), 3010, step).is_none(), "replay");
        assert!(verify(&s, &code_at(&s, 3000), 3100, 0).is_none(), "expired");
        assert!(verify(&s, "000", 3000, 0).is_none());
    }

    #[test]
    fn rfc_4648_base32() {
        assert_eq!(base32(b"foobar"), "MZXW6YTBOI");
        assert_eq!(base32(b"fo"), "MZXQ");
    }
}
