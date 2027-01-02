//! One conversation for everybody. Each encrypted message says, signed by its sender, which events
//! the sender had seen before. A running hash makes that short: whoever has the same events in the
//! same order gets the same hash.
//!
//! The hash covers what never changes. Deleted and expired messages leave their digest behind, and
//! what a server may rewrite later (names in old membership events, the content of old group
//! changes) is not part of it.

use crate::primitives::encode;
use relay_proto::{ChannelId, EventId};
use sha2::{Digest, Sha256};

pub type Hash = [u8; 32];

/// What stays of an encrypted message when it is erased.
pub fn digest(epoch: u64, ciphertext: &[u8]) -> Hash {
    Sha256::new().chain_update(epoch.to_be_bytes()).chain_update(ciphertext).finalize().into()
}
/// The running hash before the first event after position `from`.
pub fn start(channel: ChannelId, from: i64) -> Hash {
    Sha256::digest(encode(&[b"relay log v1", channel.0.as_bytes(), &from.to_be_bytes()])).into()
}
/// Adds one event. `kind` is `encrypted` also for an erased message. `what`: the digest of a message,
/// the 16 bytes of the target for the marker of a deletion, nothing for everything else.
pub fn step(before: &Hash, seq: i64, id: EventId, kind: &str, what: &[u8]) -> Hash {
    Sha256::digest(encode(&[before, &seq.to_be_bytes(), id.0.as_bytes(), kind.as_bytes(), what])).into()
}
/// A short number that two people can read to each other: 20 digits in groups of five.
pub fn number(h: &Hash) -> String {
    let mut okm = [0; 20];
    crate::primitives::hkdf(b"", h, b"relay conversation number v1", &mut okm);
    okm.chunks(5).map(|c| format!("{:05}", c.iter().fold(0u64, |a, b| (a << 8) | *b as u64) % 100_000)).collect::<Vec<_>>().join(" ")
}
/// Checksum of a file as it was before encryption.
pub fn checksum(data: &[u8]) -> Hash {
    Sha256::digest(data).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_change_gives_another_hash() {
        let (c, a, b) = (ChannelId::new(), EventId::new(), EventId::new());
        let run = |v: &[(i64, EventId, &str, Hash)]| v.iter().fold(start(c, 0), |h, (s, i, k, d)| step(&h, *s, *i, k, d));
        let (x, y) = (digest(1, b"x"), digest(1, b"y"));
        let all = [(1, a, "encrypted", x), (2, b, "encrypted", y)];
        let good = run(&all);
        assert_eq!(good, run(&all));
        for bad in [vec![all[0]], vec![all[1]], vec![(1, b, "encrypted", y), (2, a, "encrypted", x)], vec![(1, a, "encrypted", y), (2, b, "encrypted", x)], vec![(1, a, "deleted", x), all[1]]] {
            assert_ne!(good, run(&bad));
        }
        assert_ne!(start(c, 0), start(c, 1));
        assert_ne!(digest(1, b"x"), digest(2, b"x"));
        assert_eq!(number(&good).len(), 23);
        assert_ne!(number(&good), number(&start(c, 0)));
    }
}
