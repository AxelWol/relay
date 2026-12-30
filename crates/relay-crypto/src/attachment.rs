//! File encryption in independent chunks, so a video can start playing, or be resumed, without
//! downloading and checking all of it first.

use crate::{CryptoError, Key, Result};
use aes_gcm::{Aes256Gcm, KeyInit, aead::{Aead, Payload}};

/// Plaintext bytes per chunk.
pub const CHUNK: usize = 1024 * 1024;
const TAG: usize = 16;
/// Ciphertext bytes per full chunk.
pub const SEALED_CHUNK: usize = CHUNK + TAG;

/// Encrypts or decrypts one file. The key must never be used for a second file.
pub struct FileCipher(Aes256Gcm);

/// Chunk number and end marker in the nonce make reordering, dropping and truncating detectable.
fn nonce(index: u64, last: bool) -> [u8; 12] {
    let mut n = [0u8; 12];
    n[..8].copy_from_slice(&index.to_be_bytes());
    n[11] = last as u8;
    n
}

impl FileCipher {
    pub fn new(key: &Key) -> Self {
        let k = key.derive("relay file v1");
        Self(Aes256Gcm::new_from_slice(k.as_bytes()).expect("32-byte key"))
    }
    pub fn seal_chunk(&self, index: u64, last: bool, plain: &[u8]) -> Vec<u8> {
        debug_assert!(plain.len() <= CHUNK);
        self.0.encrypt(&nonce(index, last).into(), Payload { msg: plain, aad: b"" }).expect("chunk is small")
    }
    pub fn open_chunk(&self, index: u64, last: bool, sealed: &[u8]) -> Result<Vec<u8>> {
        self.0.decrypt(&nonce(index, last).into(), Payload { msg: sealed, aad: b"" }).map_err(|_| CryptoError::Decrypt)
    }
}

/// Size of the encrypted file. An empty file still has one (empty) chunk.
pub fn sealed_size(plain: u64) -> u64 {
    plain + plain.div_ceil(CHUNK as u64).max(1) * TAG as u64
}

pub fn seal_file(key: &Key, plain: &[u8]) -> Vec<u8> {
    let c = FileCipher::new(key);
    if plain.is_empty() {
        return c.seal_chunk(0, true, b"");
    }
    let n = plain.len().div_ceil(CHUNK);
    let mut out = Vec::with_capacity(sealed_size(plain.len() as u64) as usize);
    for (i, p) in plain.chunks(CHUNK).enumerate() {
        out.extend(c.seal_chunk(i as u64, i + 1 == n, p));
    }
    out
}

pub fn open_file(key: &Key, sealed: &[u8]) -> Result<Vec<u8>> {
    if sealed.is_empty() {
        return Err(CryptoError::Decrypt);
    }
    let c = FileCipher::new(key);
    let n = sealed.len().div_ceil(SEALED_CHUNK);
    let mut out = Vec::with_capacity(sealed.len());
    for (i, s) in sealed.chunks(SEALED_CHUNK).enumerate() {
        out.extend(c.open_chunk(i as u64, i + 1 == n, s)?);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_at_chunk_boundaries() {
        let k = Key::generate();
        for len in [0, 1, CHUNK - 1, CHUNK, CHUNK + 1, 2 * CHUNK, 2 * CHUNK + 5] {
            let data: Vec<u8> = (0..len).map(|i| i as u8).collect();
            let s = seal_file(&k, &data);
            assert_eq!(s.len() as u64, sealed_size(len as u64));
            assert_eq!(open_file(&k, &s).unwrap(), data, "length {len}");
        }
    }

    #[test]
    fn truncation_reordering_and_changes_are_detected() {
        let k = Key::generate();
        let s = seal_file(&k, &vec![1u8; 3 * CHUNK]);
        assert!(open_file(&k, &s[..2 * SEALED_CHUNK]).is_err(), "cut at a chunk boundary");
        let mut swapped = s[SEALED_CHUNK..2 * SEALED_CHUNK].to_vec();
        swapped.extend_from_slice(&s[..SEALED_CHUNK]);
        swapped.extend_from_slice(&s[2 * SEALED_CHUNK..]);
        assert!(open_file(&k, &swapped).is_err());
        let mut bad = s.clone();
        bad[SEALED_CHUNK + 9] ^= 1;
        assert!(open_file(&k, &bad).is_err());
        assert!(open_file(&Key::generate(), &s).is_err());
        assert!(open_file(&k, &[]).is_err());
    }

    #[test]
    fn chunks_can_be_read_in_any_order() {
        let k = Key::generate();
        let data: Vec<u8> = (0..2 * CHUNK + 10).map(|i| (i / 7) as u8).collect();
        let s = seal_file(&k, &data);
        let c = FileCipher::new(&k);
        assert_eq!(c.open_chunk(1, false, &s[SEALED_CHUNK..2 * SEALED_CHUNK]).unwrap(), data[CHUNK..2 * CHUNK]);
    }
}
