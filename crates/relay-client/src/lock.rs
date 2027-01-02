//! The lock of the app on one device. It keeps curious people out who get hold of an open device.
//! It does not encrypt anything: that is the work of the operating system and its keychain.

use crate::{Error, Result};
use base64::{Engine, engine::general_purpose::STANDARD};
use relay_crypto::{primitives::random_array, vault};
use relay_proto::{KdfParams, UserAddr};

/// Shortest code for the lock.
pub const MIN_PIN: usize = 4;

fn stretch(pin: &str, salt: &[u8]) -> Result<Vec<u8>> {
    let who = UserAddr::new("lock", "device").map_err(|_| Error::Invalid("unknown", "address"))?;
    Ok(vault::unlock(&who, vault::Secret::Password(pin), salt, &KdfParams::default())?.auth.0)
}
/// What the device keeps to recognise the code. It is slow to try all codes with it.
pub fn make(pin: &str) -> Result<String> {
    if pin.chars().count() < MIN_PIN { return Err(Error::Invalid("pin_short", "the code is too short")) }
    let salt: [u8; 16] = random_array();
    Ok(format!("{}.{}", STANDARD.encode(salt), STANDARD.encode(stretch(pin, &salt)?)))
}
pub fn check(kept: &str, pin: &str) -> bool {
    let parts = kept.split_once('.').and_then(|(s, h)| Some((STANDARD.decode(s).ok()?, STANDARD.decode(h).ok()?)));
    parts.is_some_and(|(salt, hash)| stretch(pin, &salt).is_ok_and(|h| h == hash))
}
/// Seconds to wait after so many wrong codes in a row.
pub fn pause(wrong: u32) -> u32 { if wrong < 5 { 0 } else { (30 << (wrong - 5).min(7)).min(3600) } }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_right_code() {
        let kept = make("4711").unwrap();
        assert!(check(&kept, "4711") && !check(&kept, "4712") && !check("", "4711") && !check("x.y", ""));
        assert_ne!(kept, make("4711").unwrap());
        assert_eq!(make("123").unwrap_err().code(), "pin_short");
        assert_eq!([0, 4, 5, 6, 40].map(pause), [0, 0, 30, 60, 3600]);
    }
}
