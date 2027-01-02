//! How large a picture or a film is when it is shown. A small file can unpack to gigabytes and
//! bring a device to a halt, so this looks before anything is drawn.

use crate::scrub::{Part, be16, be32, be64, find, parts};

/// More than any camera makes. Also the limit for one side.
const MAX_POINTS: u64 = 220_000_000;
const MAX_SIDE: u64 = 65_535;
const MAX_FILM_SIDE: u64 = 8192;
const MAX_SECONDS: u64 = 12 * 3600;

/// `false` for pictures and films that are too large to show. What this cannot measure fits.
pub fn fits(d: &[u8]) -> bool {
    let (sides, film) = match film(d) { Some((sides, seconds)) => { if seconds > MAX_SECONDS { return false } (sides, true) } None => (picture(d), false) };
    sides.into_iter().all(|(w, h)| w.max(h) <= if film { MAX_FILM_SIDE } else { MAX_SIDE } && w * h <= MAX_POINTS)
}

fn le16(d: &[u8], at: usize) -> Option<u64> { Some(u16::from_le_bytes(d.get(at..at + 2)?.try_into().ok()?).into()) }
fn le24(d: &[u8], at: usize) -> Option<u64> { let b = d.get(at..at + 3)?; Some(u64::from(b[0]) | u64::from(b[1]) << 8 | u64::from(b[2]) << 16) }

fn picture(d: &[u8]) -> Vec<(u64, u64)> {
    let one = |v: Option<(u64, u64)>| v.into_iter().collect();
    if d.starts_with(b"\x89PNG\r\n\x1a\n") { return one((|| Some((be32(d, 16)? as u64, be32(d, 20)? as u64)))()) }
    if d.starts_with(b"GIF8") { return one((|| Some((le16(d, 6)?, le16(d, 8)?)))()) }
    if d.starts_with(&[0xff, 0xd8]) { return one(jpeg(d)) }
    if d.starts_with(b"RIFF") && d.get(8..12) == Some(b"WEBP") {
        return one((|| match d.get(12..16)? {
            b"VP8X" => Some((le24(d, 24)? + 1, le24(d, 27)? + 1)),
            b"VP8 " => Some((le16(d, 26)? & 0x3fff, le16(d, 28)? & 0x3fff)),
            b"VP8L" => { let n = le16(d, 21)? | le16(d, 23)? << 16; Some(((n & 0x3fff) + 1, (n >> 14 & 0x3fff) + 1)) }
            _ => None,
        })());
    }
    // AVIF and HEIC: every picture in the file, also the parts of a large one, says its size.
    if d.get(4..8) != Some(b"ftyp") { return vec![] }
    (|| {
        let all = parts(d, 0..d.len())?;
        let meta = find(&all, b"meta")?;
        let inner = parts(d, meta.body.start + 4..meta.body.end)?;
        let props = parts(d, find(&inner, b"iprp")?.body.clone())?;
        let list = parts(d, find(&props, b"ipco")?.body.clone())?;
        Some(list.iter().filter(|p| p.kind == *b"ispe").filter_map(|p| Some((be32(d, p.body.start + 4)? as u64, be32(d, p.body.start + 8)? as u64))).collect())
    })().unwrap_or_default()
}
fn jpeg(d: &[u8]) -> Option<(u64, u64)> {
    let mut at = 2;
    loop {
        while *d.get(at)? == 0xff && *d.get(at + 1)? == 0xff { at += 1 }
        if d[at] != 0xff { return None }
        let kind = *d.get(at + 1)?;
        match kind {
            0xc0..=0xcf if ![0xc4, 0xc8, 0xcc].contains(&kind) => return Some((be16(d, at + 7)? as u64, be16(d, at + 5)? as u64)),
            0xd9 | 0xda => return None,
            0x01 | 0xd0..=0xd8 => at += 2,
            _ => at += 2 + be16(d, at + 2)?.max(2),
        }
    }
}
/// The sides of all tracks, and how long it is.
fn film(d: &[u8]) -> Option<(Vec<(u64, u64)>, u64)> {
    d.get(4..8).filter(|k| matches!(*k, b"ftyp" | b"moov" | b"mdat" | b"wide" | b"free" | b"skip"))?;
    let all = parts(d, 0..d.len())?;
    let moov = parts(d, find(&all, b"moov")?.body.clone())?;
    let wide = |p: &Part| d.get(p.body.start) == Some(&1);
    let seconds = find(&moov, b"mvhd").and_then(|p| {
        let s = p.body.start;
        let (scale, n) = if wide(p) { (be32(d, s + 20)?, be64(d, s + 24)?) } else { (be32(d, s + 12)?, be32(d, s + 16)?) };
        // All ones: the length is not known.
        if n == u32::MAX as usize || n as u64 == u64::MAX { return None }
        (n as u64).checked_div(scale as u64)
    }).unwrap_or_default();
    let sides = moov.iter().filter(|p| p.kind == *b"trak").filter_map(|t| {
        let t = parts(d, t.body.clone())?;
        let h = find(&t, b"tkhd")?;
        let at = h.body.start + if wide(h) { 88 } else { 76 };
        Some((be16(d, at)? as u64, be16(d, at + 4)? as u64))
    }).collect();
    Some((sides, seconds))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn b(kind: &[u8; 4], body: &[u8]) -> Vec<u8> { [&(body.len() as u32 + 8).to_be_bytes(), &kind[..], body].concat() }

    #[test]
    fn pictures() {
        let png = |w: u32, h: u32| [b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".as_slice(), &w.to_be_bytes(), &h.to_be_bytes(), &[8, 6, 0, 0, 0]].concat();
        assert!(fits(&png(4000, 3000)) && fits(&png(16_320, 12_240)) && !fits(&png(60_000, 60_000)) && !fits(&png(100_000, 10)));
        assert_eq!(picture(&png(4000, 3000)), [(4000, 3000)]);
        let jpeg = |w: u16, h: u16| [&[0xff, 0xd8, 0xff, 0xe0, 0, 4, 1, 1, 0xff, 0xff, 0xc2, 0, 11, 8][..], &h.to_be_bytes(), &w.to_be_bytes(), &[1, 1, 0x11, 0]].concat();
        assert_eq!(picture(&jpeg(640, 480)), [(640, 480)]);
        assert!(!fits(&jpeg(65_000, 65_000)));
        assert_eq!(picture(b"GIF89a\x40\x01\xf0\0"), [(320, 240)]);
        let webp = |kind: &[u8], v: &[u8]| [b"RIFF\0\0\0\0WEBP", kind, &[0; 4], v].concat();
        assert_eq!(picture(&webp(b"VP8X", &[0, 0, 0, 0, 0x3f, 0x9c, 0, 0x2f, 0x75, 0])), [(40_000, 30_000)]);
        assert_eq!(picture(&webp(b"VP8 ", &[0, 0, 0, 0x9d, 1, 0x2a, 0x80, 2, 0xe0, 1])), [(640, 480)]);
        let n = 639u32 | 479 << 14;
        assert_eq!(picture(&webp(b"VP8L", &[&[0x2f], &n.to_le_bytes()[..]].concat())), [(640, 480)]);
        let avif = |w: u32, h: u32| [b(b"ftyp", b"avif\0\0\0\0"), b(b"meta", &[vec![0; 4], b(b"iprp", &b(b"ipco", &b(b"ispe", &[[0; 4], w.to_be_bytes(), h.to_be_bytes()].concat())))].concat())].concat();
        assert_eq!(picture(&avif(800, 600)), [(800, 600)]);
        assert!(!fits(&avif(40_000, 40_000)));
        // What is cut off or unknown does not stop anything.
        for d in [&b""[..], b"\xff\xd8\xff", b"GIF8", b"RIFF\0\0\0\0WEBP", b"%PDF-1.7", b"\0\0\0\x08ftyp"] { assert!(fits(d)); }
    }
    #[test]
    fn films() {
        let film = |w: u16, h: u16, seconds: u32| {
            let mut mvhd = vec![0; 100];
            mvhd[12..16].copy_from_slice(&1000u32.to_be_bytes());
            mvhd[16..20].copy_from_slice(&(seconds * 1000).to_be_bytes());
            let mut tkhd = vec![0; 84];
            tkhd[76..78].copy_from_slice(&w.to_be_bytes());
            tkhd[80..82].copy_from_slice(&h.to_be_bytes());
            [b(b"ftyp", b"isom\0\0\0\0"), b(b"moov", &[b(b"mvhd", &mvhd), b(b"trak", &b(b"tkhd", &tkhd))].concat())].concat()
        };
        assert!(fits(&film(3840, 2160, 7200)));
        assert!(!fits(&film(16_000, 9000, 10)) && !fits(&film(640, 480, 200_000)));
    }
}
