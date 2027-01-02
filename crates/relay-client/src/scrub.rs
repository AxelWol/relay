//! Takes out of files what their owner does not see: where and when a photo was taken, with which
//! device, who wrote a document. What people see stays exactly the same: nothing is encoded anew.

use std::{collections::BTreeSet, ops::Range};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Done {
    /// No kind of file that this knows, so it stays as it is.
    Unknown,
    /// Nothing about place, time and device is in there any more.
    Clean,
    /// It would be, but the file had to stay as it is: signed or locked documents, damaged files
    /// and raw photos.
    Kept,
}

/// Larger than any list of objects in a document. Stops files that unpack to gigabytes.
const MAX_UNPACKED: usize = 64 << 20;

pub fn clean(data: &mut Vec<u8>) -> Done {
    let d = &data[..];
    let new = if d.starts_with(&[0xff, 0xd8, 0xff]) {
        jpeg(d)
    } else if d.starts_with(b"\x89PNG\r\n\x1a\n") {
        png(d)
    } else if d.starts_with(b"RIFF") && d.get(8..12) == Some(b"WEBP") {
        webp(d)
    } else if matches!(d.get(4..8), Some(b"ftyp" | b"moov" | b"mdat" | b"wide" | b"free" | b"skip")) {
        let mut v = d.to_vec();
        film(&mut v).map(|()| v)
    } else if d[..d.len().min(1024)].windows(5).any(|w| w == b"%PDF-") {
        let mut v = d.to_vec();
        pdf(&mut v).map(|()| v)
    } else if d.starts_with(b"II*\0") || d.starts_with(b"MM\0*") || d.starts_with(b"II+\0") || d.starts_with(b"MM\0+") {
        None
    } else {
        return Done::Unknown;
    };
    let Some(new) = new else { return Done::Kept };
    *data = new;
    Done::Clean
}

pub(crate) fn be16(d: &[u8], at: usize) -> Option<usize> { Some(u16::from_be_bytes(d.get(at..at + 2)?.try_into().ok()?).into()) }
pub(crate) fn be32(d: &[u8], at: usize) -> Option<usize> { usize::try_from(u32::from_be_bytes(d.get(at..at.checked_add(4)?)?.try_into().ok()?)).ok() }
pub(crate) fn be64(d: &[u8], at: usize) -> Option<usize> { usize::try_from(u64::from_be_bytes(d.get(at..at.checked_add(8)?)?.try_into().ok()?)).ok() }
fn le32(d: &[u8], at: usize) -> Option<usize> { usize::try_from(u32::from_le_bytes(d.get(at..at.checked_add(4)?)?.try_into().ok()?)).ok() }

/// Which way up a picture belongs, 1 to 8. That is the only thing worth keeping.
fn orientation(tiff: &[u8]) -> Option<u8> {
    let little = tiff.starts_with(b"II");
    let n16 = |at: usize| tiff.get(at..at + 2).map(|b| { let b = [b[0], b[1]]; usize::from(if little { u16::from_le_bytes(b) } else { u16::from_be_bytes(b) }) });
    let first = if little { le32(tiff, 4)? } else { be32(tiff, 4)? };
    if first > tiff.len() { return None }
    (0..n16(first)?).map(|i| first + 2 + i * 12).find(|e| n16(*e) == Some(0x112)).and_then(|e| n16(e + 8)).and_then(|o| u8::try_from(o).ok()).filter(|o| (2..=8).contains(o))
}
/// The smallest Exif block that says nothing but that.
fn only_orientation(o: u8) -> Vec<u8> {
    let mut v = b"MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0".to_vec();
    v.extend([o, 0, 0, 0, 0, 0, 0]);
    v
}

/// Parts of a JPEG file: marker and place, from the marker to the end of the part. Picture data
/// belongs to the part before it.
fn jpeg_parts(d: &[u8]) -> Option<Vec<(u8, Range<usize>)>> {
    let (mut at, mut out) = (2, vec![]);
    loop {
        if *d.get(at)? != 0xff { return None }
        let start = at;
        while *d.get(at)? == 0xff { at += 1; }
        let m = d[at];
        at += 1;
        if m == 0xd9 { out.push((m, start..at)); return Some(out) }
        let n = be16(d, at)?;
        if n < 2 { return None }
        at += n;
        if m == 0xda {
            // Up to the next marker that is neither part of the data nor a restart.
            while !(*d.get(at)? == 0xff && !matches!(*d.get(at + 1)?, 0 | 0xff | 0xd0..=0xd7)) { at += 1; }
        }
        if at > d.len() { return None }
        out.push((m, start..at));
    }
}
fn jpeg(d: &[u8]) -> Option<Vec<u8>> {
    let parts = jpeg_parts(d)?;
    let body = |r: &Range<usize>| { let p = d[r.clone()].iter().position(|b| *b != 0xff).unwrap_or(0); &d[r.start + p + 3..r.end] };
    let turned = parts.iter().filter(|(m, _)| *m == 0xe1).find_map(|(_, r)| orientation(body(r).strip_prefix(b"Exif\0\0")?));
    let mut out = vec![0xff, 0xd8];
    let mut first = true;
    for (m, r) in parts {
        // Right after the first part (JFIF), or before anything else.
        if (!first || m != 0xe0) && let Some(o) = turned && !out.windows(6).take(64).any(|w| w == b"Exif\0\0") {
            let e = only_orientation(o);
            out.extend([0xff, 0xe1, 0, (e.len() + 8) as u8]);
            out.extend(b"Exif\0\0");
            out.extend(e);
        }
        first = false;
        // Colours need their profile (2) and the mark of Adobe (14). Everything after the end of
        // the picture, such as a short film, goes as well.
        let keep = match m { 0xe0 => body(&r).starts_with(b"JFIF\0"), 0xe2 => body(&r).starts_with(b"ICC_PROFILE\0"), 0xee => body(&r).starts_with(b"Adobe"), 0xe1..=0xef | 0xfe => false, _ => true };
        if keep { out.extend(&d[r]); }
    }
    Some(out)
}
/// For pictures inside documents, where every byte has to stay in its place.
fn jpeg_in_place(d: &mut [u8]) {
    let Some(parts) = jpeg_parts(d) else { return };
    for (m, r) in parts {
        if matches!(m, 0xe1 | 0xe3..=0xed | 0xef | 0xfe) {
            let start = r.start + d[r.clone()].iter().position(|b| *b != 0xff).unwrap_or(0) + 3;
            d[start..r.end].fill(0);
        }
    }
}

fn png(d: &[u8]) -> Option<Vec<u8>> {
    const KEEP: [&[u8]; 18] = [b"tRNS", b"gAMA", b"cHRM", b"sRGB", b"iCCP", b"cICP", b"mDCV", b"cLLI", b"sBIT", b"bKGD", b"hIST", b"pHYs", b"sPLT", b"acTL", b"fcTL", b"fdAT", b"oFFs", b"sTER"];
    let (mut at, mut out) = (8, d[..8].to_vec());
    loop {
        let (n, kind) = (be32(d, at)?, d.get(at + 4..at + 8)?);
        let end = at.checked_add(n)?.checked_add(12)?;
        let part = d.get(at..end)?;
        // A capital letter at the start: needed to show the picture.
        if kind[0].is_ascii_uppercase() || KEEP.contains(&kind) { out.extend(part); }
        if kind == b"eXIf" && let Some(o) = orientation(&part[8..part.len() - 4]) {
            let e = only_orientation(o);
            let named = [b"eXIf".as_slice(), &e].concat();
            out.extend((e.len() as u32).to_be_bytes());
            out.extend(&named);
            out.extend(crate::zip::crc(&named).to_be_bytes());
        }
        if kind == b"IEND" { return Some(out) }
        at = end;
    }
}

fn webp(d: &[u8]) -> Option<Vec<u8>> {
    let end = le32(d, 4)?.checked_add(8)?.min(d.len());
    let (mut at, mut out, mut flags) = (12, d[..12].to_vec(), None);
    let mut turned = None;
    while at + 8 <= end {
        let (kind, n) = (d.get(at..at + 4)?, le32(d, at + 4)?);
        let next = (at + 8).checked_add(n)?;
        let body = d.get(at + 8..next)?;
        match kind {
            b"VP8X" => { flags = Some(out.len() + 8); out.extend(&d[at..next]); }
            b"VP8 " | b"VP8L" | b"ALPH" | b"ANIM" | b"ANMF" | b"ICCP" => { out.extend(&d[at..next]); if n % 2 == 1 { out.push(0) } }
            b"EXIF" => turned = orientation(body.strip_prefix(b"Exif\0\0").unwrap_or(body)),
            _ => {}
        }
        at = next + n % 2;
    }
    if let Some(f) = flags {
        // 4 says that there is an XMP block, 8 the same for Exif.
        *out.get_mut(f)? &= !0b1100;
        if let Some(o) = turned {
            out[f] |= 0b1000;
            let e = only_orientation(o);
            out.extend(b"EXIF");
            out.extend((e.len() as u32).to_le_bytes());
            out.extend(e);
        }
    }
    let n = u32::try_from(out.len() - 8).ok()?;
    out[4..8].copy_from_slice(&n.to_le_bytes());
    Some(out)
}

// ---- Films, and photos that are built like them (HEIC, AVIF) ----

pub(crate) struct Part { pub kind: [u8; 4], start: usize, pub body: Range<usize> }

pub(crate) fn parts(d: &[u8], within: Range<usize>) -> Option<Vec<Part>> {
    let (mut at, mut out) = (within.start, vec![]);
    while at + 8 <= within.end {
        let kind = d.get(at + 4..at + 8)?.try_into().ok()?;
        let (head, size) = match be32(d, at)? { 0 => (8, within.end - at), 1 => (16, be64(d, at + 8)?), n => (8, n) };
        let end = at.checked_add(size)?;
        if size < head || end > within.end { return None }
        out.push(Part { kind, start: at, body: at + head..end });
        at = end;
    }
    Some(out)
}
fn blank(d: &mut [u8], p: &Part) {
    d[p.start + 4..p.start + 8].copy_from_slice(b"free");
    d[p.body.clone()].fill(0);
}
/// Every byte at most once, also if thousands of entries name the same place.
fn empty(d: &mut [u8], mut all: Vec<Range<usize>>) -> Option<()> {
    all.sort_by_key(|r| r.start);
    let mut done = 0;
    for r in all {
        if r.end > d.len() { return None }
        if r.end > done { d[r.start.max(done)..r.end].fill(0); done = r.end; }
    }
    Some(())
}
fn film(d: &mut [u8]) -> Option<()> {
    let mut private = vec![];
    for p in parts(d, 0..d.len())? {
        match &p.kind {
            b"moov" => movie(d, p.body, &mut private)?,
            b"meta" => if !photo(d, p.body.clone(), &mut private)? { blank(d, &p) },
            b"udta" | b"uuid" | b"free" | b"skip" => blank(d, &p),
            _ => {}
        }
    }
    empty(d, private)
}
/// When something was made and changed: the eight or sixteen bytes after version and flags.
fn no_times(d: &mut [u8], b: &Range<usize>) -> Option<()> {
    let n = if *d.get(b.start)? == 1 { 16 } else { 8 };
    d.get_mut(b.start + 4..b.start + 4 + n)?.fill(0);
    Some(())
}
fn movie(d: &mut [u8], within: Range<usize>, private: &mut Vec<Range<usize>>) -> Option<()> {
    for p in parts(d, within)? {
        match &p.kind {
            b"mvhd" => no_times(d, &p.body)?,
            b"trak" => track(d, &p, private)?,
            b"udta" | b"meta" | b"uuid" | b"free" | b"skip" => blank(d, &p),
            // A compressed index.
            b"cmov" => return None,
            _ => {}
        }
    }
    Some(())
}
pub(crate) fn find<'a>(all: &'a [Part], kind: &[u8; 4]) -> Option<&'a Part> { all.iter().find(|p| p.kind == *kind) }
fn track(d: &mut [u8], t: &Part, private: &mut Vec<Range<usize>>) -> Option<()> {
    for p in parts(d, t.body.clone())? {
        match &p.kind {
            b"tkhd" => no_times(d, &p.body)?,
            b"udta" | b"meta" | b"uuid" | b"free" | b"skip" => blank(d, &p),
            b"mdia" => {
                let inner = parts(d, p.body.clone())?;
                if let Some(m) = find(&inner, b"mdhd") { no_times(d, &m.body)?; }
                for x in inner.iter().filter(|x| matches!(&x.kind, b"udta" | b"uuid")) { blank(d, x); }
                let Some(h) = find(&inner, b"hdlr") else { continue };
                let kind = d.get(h.body.start + 8..h.body.start + 12)?.to_vec();
                // The name of this part often is the name of the camera.
                if let Some(name) = d.get_mut(h.body.start + 24..h.body.end) { name.fill(0); }
                let Some(stbl) = find(&inner, b"minf").and_then(|m| find(&parts(d, m.body.clone())?, b"stbl").map(|s| s.body.clone())) else { continue };
                let table = parts(d, stbl)?;
                if kind == b"vide" && let Some(s) = find(&table, b"stsd") && let Some(name) = d.get_mut(s.body.start + 58..(s.body.start + 90).min(s.body.end)) { name.fill(0); }
                // Some cameras write down where they are ten times a second.
                if kind == b"meta" {
                    private.extend(samples(d, &table)?);
                    blank(d, t);
                    return Some(());
                }
            }
            _ => {}
        }
    }
    Some(())
}
/// Where the content of a track lies.
fn samples(d: &[u8], table: &[Part]) -> Option<Vec<Range<usize>>> {
    let (Some(sizes), Some(chunks)) = (find(table, b"stsz"), find(table, b"stsc")) else { return if find(table, b"stz2").is_some() { None } else { Some(vec![]) } };
    let (places, wide) = find(table, b"stco").map(|p| (p, false)).or_else(|| find(table, b"co64").map(|p| (p, true)))?;
    let (all, count) = (be32(d, sizes.body.start + 4)?, be32(d, sizes.body.start + 8)?);
    let (runs, n) = (be32(d, chunks.body.start + 4)?, be32(d, places.body.start + 4)?);
    let (mut out, mut sample, mut run) = (vec![], 0, 0);
    for c in 0..n {
        while run + 1 < runs && be32(d, chunks.body.start + 8 + (run + 1) * 12)? <= c + 1 { run += 1; }
        let many = if runs == 0 { 0 } else { be32(d, chunks.body.start + 12 + run * 12)? };
        let at = places.body.start + 8;
        let start = if wide { be64(d, at + c * 8)? } else { be32(d, at + c * 4)? };
        let many = many.min(count - sample);
        let mut end = start;
        if all > 0 {
            // Not one by one: a damaged file can claim billions of them.
            end = end.checked_add(many.checked_mul(all)?)?;
        } else {
            for i in sample..sample + many { end = end.checked_add(be32(d, sizes.body.start + 12 + i * 4)?)?; }
        }
        sample += many;
        if end > d.len() { return None }
        out.push(start..end);
    }
    Some(out)
}
/// A number of 0, 4 or 8 bytes, as the list of places uses them.
fn number(d: &[u8], at: &mut usize, size: usize) -> Option<usize> {
    let n = match size { 0 => 0, 2 => be16(d, *at)?, 4 => be32(d, *at)?, 8 => be64(d, *at)?, _ => return None };
    *at += size;
    Some(n)
}
/// Empties what a photo says about itself. `false` if this is not the description of a photo.
fn photo(d: &mut [u8], body: Range<usize>, empty: &mut Vec<Range<usize>>) -> Option<bool> {
    // In files for QuickTime, version and flags are missing here.
    let all = match parts(d, body.start + 4..body.end) { Some(a) if find(&a, b"hdlr").is_some() => a, _ => return Some(false) };
    let (Some(list), Some(places)) = (find(&all, b"iinf"), find(&all, b"iloc")) else { return Some(false) };
    let old = *d.get(list.body.start)? == 0;
    let mut private = BTreeSet::new();
    for p in parts(d, list.body.start + if old { 6 } else { 8 }..list.body.end)?.iter().filter(|p| &p.kind == b"infe") {
        let version = *d.get(p.body.start)?;
        if version < 2 { continue }
        let (id, at) = if version == 2 { (be16(d, p.body.start + 4)?, p.body.start + 8) } else { (be32(d, p.body.start + 4)?, p.body.start + 10) };
        if matches!(d.get(at..at + 4)?, b"Exif" | b"mime" | b"uri ") { private.insert(id); }
    }
    let inner = find(&all, b"idat").map(|p| p.body.start);
    let (version, mut at) = (*d.get(places.body.start)?, places.body.start + 4);
    let s = be16(d, at)?;
    let (offset, length, base, index) = (s >> 12, s >> 8 & 15, s >> 4 & 15, if version == 0 { 0 } else { s & 15 });
    at += 2;
    let count = number(d, &mut at, if version < 2 { 2 } else { 4 })?;
    for _ in 0..count {
        let id = number(d, &mut at, if version < 2 { 2 } else { 4 })?;
        let how = if version == 0 { 0 } else { number(d, &mut at, 2)? & 15 };
        at += 2;
        let from = number(d, &mut at, base)?;
        let pieces = number(d, &mut at, 2)?;
        // Entries without any content would cost time for nothing.
        if index + offset + length == 0 && !private.contains(&id) { continue }
        for _ in 0..pieces {
            number(d, &mut at, index)?;
            let (o, n) = (number(d, &mut at, offset)?, number(d, &mut at, length)?);
            if !private.contains(&id) { continue }
            let start = from.checked_add(o)?.checked_add(match how { 0 => 0, 1 => inner?, _ => return None })?;
            // Without a length, the rest of the file would belong to it.
            if n == 0 { return None }
            empty.push(start..start.checked_add(n)?);
        }
    }
    for p in all.iter().filter(|p| matches!(&p.kind, b"udta" | b"uuid" | b"free" | b"skip")) { blank(d, p); }
    Some(true)
}

// ---- Documents ----

struct Object { number: usize, body: Range<usize>, stream: Option<Range<usize>> }

fn space(b: u8) -> bool { matches!(b, 0 | 9 | 10 | 12 | 13 | 32) }
fn skip_space(d: &[u8], mut at: usize) -> usize {
    while let Some(b) = d.get(at) {
        if *b == b'%' { while d.get(at).is_some_and(|b| !matches!(b, 10 | 13)) { at += 1; } } else if space(*b) { at += 1 } else { break }
    }
    at
}
/// The place after a text in brackets that starts at `at`.
fn after_text(d: &[u8], mut at: usize) -> usize {
    let mut deep = 0;
    while let Some(b) = d.get(at) {
        match b { b'\\' => at += 1, b'(' => deep += 1, b')' => deep -= 1, _ => {} }
        at += 1;
        if deep == 0 { break }
    }
    at.min(d.len())
}
/// The place after the value that starts at `at`: a text, a list, a name, a number or a reference.
fn after_value(d: &[u8], at: usize) -> usize {
    let mut at = skip_space(d, at);
    match d.get(at) {
        Some(b'(') => after_text(d, at),
        Some(b'<' | b'[') => {
            let mut deep = 0;
            while let Some(b) = d.get(at) {
                match b { b'(' => { at = after_text(d, at); continue } b'%' => { at = skip_space(d, at); continue } b'<' | b'[' => deep += 1, b'>' | b']' => deep -= 1, _ => {} }
                at += 1;
                if deep == 0 { break }
            }
            at
        }
        _ => {
            let word = |mut at: usize| { if d.get(at) == Some(&b'/') { at += 1; } while d.get(at).is_some_and(|b| !space(*b) && !b"()<>[]/%".contains(b)) { at += 1; } at };
            let end = word(at);
            // `12 0 R`
            reference(d, at).map_or(end, |(_, end)| end)
        }
    }
}
fn digits(d: &[u8], at: usize) -> Option<(usize, usize)> {
    let end = at + d.get(at..)?.iter().take(10).take_while(|b| b.is_ascii_digit()).count();
    Some((std::str::from_utf8(&d[at..end]).ok()?.parse().ok()?, end))
}
fn reference(d: &[u8], at: usize) -> Option<(usize, usize)> {
    let (n, at) = digits(d, skip_space(d, at))?;
    let (_, at) = digits(d, skip_space(d, at))?;
    let at = skip_space(d, at);
    (d.get(at) == Some(&b'R') && d.get(at + 1).is_none_or(|b| !b.is_ascii_alphanumeric())).then_some((n, at + 1))
}
/// Names and values of a dictionary, without what is further inside.
fn entries(d: &[u8], within: &Range<usize>) -> Vec<(Range<usize>, Range<usize>)> {
    let (mut at, mut out) = (skip_space(d, within.start), vec![]);
    if d.get(at..at + 2) != Some(b"<<") { return out }
    at += 2;
    loop {
        at = skip_space(d, at);
        if at >= within.end || d[at] != b'/' { return out }
        let mut end = at + 1;
        while d.get(end).is_some_and(|b| !space(*b) && !b"()<>[]/%".contains(b)) { end += 1; }
        let start = skip_space(d, end);
        let value = after_value(d, start);
        if value <= start { return out }
        out.push((at..end, start..value));
        at = value;
    }
}
fn entry(d: &[u8], within: &Range<usize>, name: &[u8]) -> Option<Range<usize>> {
    entries(d, within).into_iter().find(|(n, _)| &d[n.clone()] == name).map(|(_, v)| v)
}
fn seek(d: &[u8], from: usize, what: &[u8]) -> Option<usize> {
    d.get(from..)?.windows(what.len()).position(|w| w == what).map(|p| from + p)
}

fn objects(d: &[u8]) -> Vec<Object> {
    let (mut at, mut out) = (0, vec![]);
    while let Some(p) = seek(d, at, b"obj") {
        at = p + 3;
        // Before it: number and version.
        let mut i = p;
        let mut back = || {
            while i > 0 && space(d[i - 1]) { i -= 1; }
            let end = i;
            while i > 0 && d[i - 1].is_ascii_digit() { i -= 1; }
            (i < end && end - i < 11).then(|| std::str::from_utf8(&d[i..end]).ok()?.parse::<usize>().ok()).flatten()
        };
        let (Some(_), Some(number)) = (back(), back()) else { continue };
        let start = skip_space(d, at);
        let end = after_value(d, start);
        let mut o = Object { number, body: start..end, stream: None };
        let s = skip_space(d, end);
        if d.get(s..s + 6) == Some(b"stream") {
            let from = s + 6 + match d.get(s + 6..) { Some([13, 10, ..]) => 2, Some([10 | 13, ..]) => 1, _ => 0 };
            // The length may be somewhere else, or wrong. Then the next end counts.
            let told = entry(d, &o.body, b"/Length").filter(|v| reference(d, v.start).is_none()).and_then(|v| digits(d, v.start)).map(|(n, _)| from.saturating_add(n)).filter(|e| d.get(skip_space(d, *e)..).is_some_and(|r| r.starts_with(b"endstream")));
            let to = told.or_else(|| seek(d, from, b"endstream").map(|e| if e > from && d[e - 1] == 10 { if e > from + 1 && d[e - 2] == 13 { e - 2 } else { e - 1 } } else if e > from && d[e - 1] == 13 { e - 1 } else { e })).unwrap_or(d.len());
            o.stream = Some(from..to);
            at = to;
        } else {
            at = end.max(at);
        }
        out.push(o);
    }
    out
}
/// Empties all texts of a value. Brackets stay, so that every byte after them keeps its place.
fn no_text(d: &mut [u8], within: &Range<usize>) {
    let mut at = within.start;
    while at < within.end {
        match d[at] {
            b'(' => {
                let end = after_text(d, at);
                d[at + 1..end.saturating_sub(1).max(at + 1)].fill(b' ');
                at = end;
            }
            b'<' if d.get(at + 1) == Some(&b'<') => at += 2,
            b'<' => { at += 1; while at < within.end && d[at] != b'>' { d[at] = b' '; at += 1; } }
            _ => at += 1,
        }
    }
}
/// Empties the object that describes the document, and what it points to.
fn no_info(d: &mut [u8], body: &Range<usize>, more: &mut BTreeSet<usize>) {
    for (_, v) in entries(d, body) { if let Some((n, _)) = reference(d, v.start) { more.insert(n); } }
    no_text(d, body);
}
fn pdf(d: &mut [u8]) -> Option<()> {
    let all = objects(d);
    let mut heads: Vec<Range<usize>> = all.iter().filter(|o| o.stream.is_some() && entry(d, &o.body, b"/Type").is_some_and(|v| &d[v] == b"/XRef")).map(|o| o.body.clone()).collect();
    let mut at = 0;
    while let Some(p) = seek(d, at, b"trailer") {
        at = p + 7;
        // Not inside of a picture.
        if !all.iter().any(|o| o.stream.as_ref().is_some_and(|s| s.contains(&p))) { let s = skip_space(d, at); heads.push(s..after_value(d, s)); }
    }
    // Lists of smaller objects are packed.
    let packed: Vec<(&Object, Option<Vec<u8>>)> = all.iter().filter(|o| entry(d, &o.body, b"/Type").is_some_and(|v| &d[v] == b"/ObjStm")).filter_map(|o| {
        let s = d.get(o.stream.clone()?)?;
        let plain = match entry(d, &o.body, b"/Filter") {
            None => Some(s.to_vec()),
            Some(f) if matches!(&d[f.clone()], b"/FlateDecode" | b"[/FlateDecode]" | b"[ /FlateDecode ]") && entry(d, &o.body, b"/DecodeParms").is_none() => miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(s, MAX_UNPACKED).ok(),
            Some(_) => None,
        };
        Some((o, plain))
    }).collect();
    // A change would break a signature. What is locked cannot be read without its password.
    let signed = |v: &[u8], r: &Range<usize>| entry(v, r, b"/ByteRange").is_some();
    if heads.iter().any(|h| entry(d, h, b"/Encrypt").is_some()) || all.iter().any(|o| signed(d, &o.body)) { return None }
    let mut info: BTreeSet<usize> = heads.iter().filter_map(|h| reference(d, entry(d, h, b"/Info")?.start)).map(|(n, _)| n).collect();
    for h in &heads { if let Some(v) = entry(d, h, b"/Info").filter(|v| d[v.start] == b'<') { no_text(d, &v); } }

    let mut lists = vec![];
    for (o, plain) in packed {
        // Without knowing what is in there, nobody can say that the file is clean.
        let plain = plain?;
        let (n, first) = (digits(d, entry(d, &o.body, b"/N")?.start)?.0, digits(d, entry(d, &o.body, b"/First")?.start)?.0);
        let (mut at, mut inner) = (0, vec![]);
        for _ in 0..n.min(100_000) {
            let (number, a) = digits(&plain, skip_space(&plain, at))?;
            let (offset, a) = digits(&plain, skip_space(&plain, a))?;
            at = a;
            let s = first.checked_add(offset)?;
            if s >= plain.len() { return None }
            inner.push((number, s..after_value(&plain, s)));
        }
        if inner.iter().any(|(_, r)| signed(&plain, r)) { return None }
        lists.push((o, plain, inner, false));
    }
    // Texts may have a place of their own, and point no further.
    for _ in 0..2 {
        let mut more = BTreeSet::new();
        for o in all.iter().filter(|o| info.contains(&o.number) && o.stream.is_none()) { no_info(d, &o.body, &mut more); }
        for (_, plain, inner, changed) in &mut lists {
            for (_, r) in inner.iter().filter(|(n, _)| info.contains(n)) { no_info(plain, r, &mut more); *changed = true; }
        }
        info = more;
    }
    for (o, plain, _, _) in lists.iter().filter(|l| l.3) {
        let place = o.stream.clone()?;
        let new = if entry(d, &o.body, b"/Filter").is_none() { plain.clone() } else { miniz_oxide::deflate::compress_to_vec_zlib(plain, 10) };
        // Whatever comes after the end of packed data does not count.
        if new.len() > place.len() { return None }
        d[place.start..place.start + new.len()].copy_from_slice(&new);
        d[place.start + new.len()..place.end].fill(0);
    }
    for o in &all {
        let Some(s) = o.stream.clone() else { continue };
        let filter = entry(d, &o.body, b"/Filter").map(|v| d[v].to_vec());
        if entry(d, &o.body, b"/Type").is_some_and(|v| &d[v] == b"/Metadata") {
            d[s.clone()].fill(if filter.is_none() { b' ' } else { 0 });
            // Nothing, packed.
            if filter.is_some() && s.len() >= 8 { d[s.start..s.start + 8].copy_from_slice(&[0x78, 0x9c, 3, 0, 0, 0, 0, 1]); }
        } else if filter.is_some_and(|f| matches!(&f[..], b"/DCTDecode" | b"[/DCTDecode]" | b"[ /DCTDecode ]")) {
            jpeg_in_place(&mut d[s]);
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &[u8] = b"52.5200N";
    fn has(d: &[u8], what: &[u8]) -> bool { d.windows(what.len()).any(|w| w == what) }
    fn exif(o: u8) -> Vec<u8> {
        let mut v = b"II*\0\x08\0\0\0\x02\0".to_vec();
        v.extend([0x0f, 1, 2, 0, 8, 0, 0, 0, 38, 0, 0, 0]);
        v.extend([0x12, 1, 3, 0, 1, 0, 0, 0, o, 0, 0, 0]);
        v.extend([0; 4]);
        v.extend(SECRET);
        v
    }
    fn seg(m: u8, body: &[u8]) -> Vec<u8> { [&[0xff, m], &((body.len() + 2) as u16).to_be_bytes()[..], body].concat() }
    fn photo_file(o: u8) -> Vec<u8> {
        let mut v = vec![0xff, 0xd8];
        v.extend(seg(0xe0, b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0"));
        v.extend(seg(0xe1, &[b"Exif\0\0", &exif(o)[..]].concat()));
        v.extend(seg(0xe1, &[b"http://ns.adobe.com/xap/1.0/\0<x/>", SECRET].concat()));
        v.extend(seg(0xe2, b"ICC_PROFILE\0\x01\x01colours"));
        v.extend(seg(0xed, SECRET));
        v.extend(seg(0xfe, SECRET));
        v.extend(seg(0xdb, &[1; 65]));
        v.extend(seg(0xda, &[0; 6]));
        v.extend(b"\x12\xff\0\x34\xff\xd0\x56\xff\xd9");
        v
    }
    fn cleaned(v: &[u8]) -> Vec<u8> {
        let mut v = v.to_vec();
        assert!(has(&v, SECRET));
        assert_eq!(clean(&mut v), Done::Clean);
        assert!(!has(&v, SECRET), "place is still there");
        let once = v.clone();
        assert_eq!((clean(&mut v), &v), (Done::Clean, &once), "a second time changes nothing");
        v
    }

    #[test]
    fn jpeg_keeps_picture_colours_and_direction() {
        let v = photo_file(6);
        // A short film behind the picture, as phones write it.
        let c = cleaned(&[&v[..], b"ftypmp42", SECRET].concat());
        assert!(has(&c, b"ICC_PROFILE") && has(&c, b"JFIF") && c.ends_with(b"\x12\xff\0\x34\xff\xd0\x56\xff\xd9"));
        let e = c.windows(6).position(|w| w == b"Exif\0\0").unwrap();
        assert_eq!(orientation(&c[e + 6..]), Some(6));
        assert!(!has(&cleaned(&photo_file(1)), b"Exif"), "the usual direction needs no word");
        assert_eq!(clean(&mut v[..60].to_vec()), Done::Kept, "cut off");
    }
    #[test]
    fn png_and_webp() {
        let chunk = |k: &[u8], b: &[u8]| { let n = [k, b].concat(); [&(b.len() as u32).to_be_bytes()[..], &n, &crate::zip::crc(&n).to_be_bytes()].concat() };
        let p = [b"\x89PNG\r\n\x1a\n".to_vec(), chunk(b"IHDR", &[0; 13]), chunk(b"gAMA", &[1; 4]), chunk(b"eXIf", &exif(3)), chunk(b"tEXt", SECRET), chunk(b"tIME", &[1; 7]), chunk(b"IDAT", b"picture"), chunk(b"IEND", b""), SECRET.to_vec()].concat();
        let c = cleaned(&p);
        assert!(has(&c, b"picture") && has(&c, b"gAMA") && !has(&c, b"tIME"));
        let e = c.windows(4).position(|w| w == b"eXIf").unwrap();
        assert_eq!(orientation(&c[e + 4..]), Some(3));

        let part = |k: &[u8], b: &[u8]| [k, &(b.len() as u32).to_le_bytes(), b, if b.len() % 2 == 1 { &[0] } else { &[] }].concat();
        let body = [b"WEBP".to_vec(), part(b"VP8X", &[0b0010_1100, 0, 0, 0, 0, 0, 0, 0, 0, 0]), part(b"ICCP", b"colours"), part(b"VP8 ", b"picture"), part(b"EXIF", &exif(8)), part(b"XMP ", SECRET)].concat();
        let c = cleaned(&part(b"RIFF", &body));
        assert_eq!((le32(&c, 4), c[20]), (Some(c.len() - 8), 0b0010_1000));
        assert!(has(&c, b"picture") && has(&c, b"colours") && !has(&c, b"XMP "));
    }
    fn b(kind: &[u8], body: &[u8]) -> Vec<u8> { [&((body.len() + 8) as u32).to_be_bytes()[..], kind, body].concat() }
    #[test]
    fn films_keep_their_length_and_lose_place_and_time() {
        let table = |at: u32, n: u32| [b(b"stsd", &[0; 100]), b(b"stsz", &[[0; 4], n.to_be_bytes(), 1u32.to_be_bytes()].concat()), b(b"stsc", &[[0; 4], 1u32.to_be_bytes(), 1u32.to_be_bytes(), 1u32.to_be_bytes(), 1u32.to_be_bytes()].concat()), b(b"stco", &[[0; 4], 1u32.to_be_bytes(), at.to_be_bytes()].concat())].concat();
        let trak = |kind: &[u8], at: u32, n: u32| b(b"trak", &[b(b"tkhd", &[&[0; 4][..], &[7; 80]].concat()), b(b"mdia", &[b(b"mdhd", &[&[0; 4][..], &[7; 20]].concat()), b(b"hdlr", &[&[0; 8][..], kind, &[0; 12], SECRET].concat()), b(b"minf", &b(b"stbl", &table(at, n)))].concat())].concat());
        let ftyp = b(b"ftyp", b"qt  \0\0\0\0");
        let mdat = b(b"mdat", &[b"moving pictures", SECRET].concat());
        let at = (ftyp.len() + 8) as u32;
        let moov = b(b"moov", &[b(b"mvhd", &[&[0; 4][..], &[7; 96]].concat()), trak(b"vide", at, 15), trak(b"meta", at + 15, 8), b(b"udta", &b(b"\xa9xyz", SECRET)), b(b"meta", SECRET)].concat());
        let all = [ftyp, mdat, moov, b(b"uuid", SECRET)].concat();
        let c = cleaned(&all);
        assert_eq!(c.len(), all.len(), "nothing moves, or the film would no longer play");
        assert!(has(&c, b"moving pictures") && has(&c, b"vide"));
        let m = c.windows(4).position(|w| w == b"mvhd").unwrap();
        assert_eq!((&c[m + 8..m + 16], &c[m + 16..m + 20]), (&[0; 8][..], &[7; 4][..]), "only the times");
    }
    #[test]
    fn heic_photos() {
        let infe = |id: u16, kind: &[u8]| b(b"infe", &[&[2, 0, 0, 0], &id.to_be_bytes()[..], &[0, 0], kind, b"\0"].concat());
        let make = |at: u32| {
            let iloc = [&[0, 0, 0, 0, 0x44, 0, 0, 2][..], &[0, 1, 0, 0, 0, 1], &at.to_be_bytes(), &7u32.to_be_bytes(), &[0, 2, 0, 0, 0, 1], &(at + 7).to_be_bytes(), &(SECRET.len() as u32).to_be_bytes()].concat();
            let meta = b(b"meta", &[vec![0; 4], b(b"hdlr", &[0; 24]), b(b"iinf", &[&[0, 0, 0, 0, 0, 2][..], &infe(1, b"hvc1"), &infe(2, b"Exif")].concat()), b(b"iloc", &iloc)].concat());
            [b(b"ftyp", b"heic\0\0\0\0"), meta].concat()
        };
        let head = make(make(0).len() as u32 + 8);
        let all = [head, b(b"mdat", &[b"picture", SECRET].concat())].concat();
        let c = cleaned(&all);
        assert!(c.len() == all.len() && has(&c, b"picture") && has(&c, b"iloc"));
    }
    #[test]
    fn documents() {
        let pack = |v: &[u8]| miniz_oxide::deflate::compress_to_vec_zlib(v, 1);
        let stream = |n: usize, dict: &str, v: &[u8]| [format!("{n} 0 obj\n<<{dict} /Length {}>>\nstream\n", v.len()).as_bytes(), v, b"\nendstream\nendobj\n"].concat();
        let secret = std::str::from_utf8(SECRET).unwrap();
        let xmp = format!("<x:xmpmeta>{secret}</x:xmpmeta>");
        let plain = [
            format!("%PDF-1.4\n1 0 obj\n<</Type/Catalog/Metadata 4 0 R>>\nendobj\n2 0 obj\n<</Author({secret} \\) (Anna))/Title <35322e353230304e>/Creator 5 0 R/Trapped/False>>\nendobj\n5 0 obj\n({secret})\nendobj\n").into_bytes(),
            stream(4, "/Type/Metadata/Subtype/XML", xmp.as_bytes()), stream(6, "/Filter/DCTDecode", &photo_file(1)), stream(7, "", b"trailer <</Info 1 0 R>> text on the page"),
            b"trailer\n<</Root 1 0 R/Info 2 0 R>>\nstartxref\n0\n%%EOF".to_vec(),
        ].concat();
        let c = cleaned(&plain);
        assert!(c.len() == plain.len() && has(&c, b"text on the page") && has(&c, b"/Trapped/False>>") && has(&c, b"/Root 1 0 R") && has(&c, b"ICC_PROFILE"));
        assert!(!has(&c, b"Anna") && !has(&c, b"35322e") && !has(&c, b"xmpmeta"));

        // The same with packed objects, as newer programs write them.
        let info = format!("<</Author({secret})/Producer(Camera 5)>>");
        let inner = format!("2 0 3 {} {info} <</Type/Page>>", info.len() + 1);
        let first = inner.find("<<").unwrap();
        let new = |more: &str| [b"%PDF-1.7\n".to_vec(), stream(9, &format!("/Type/ObjStm/N 2/First {first}/Filter/FlateDecode"), &pack(inner.as_bytes())), stream(4, "/Type /Metadata /Filter /FlateDecode", &pack(xmp.as_bytes())), stream(8, &format!("/Type/XRef/Root 1 0 R/Info 2 0 R{more}"), b"\x01\x02"), b"startxref\n0\n%%EOF".to_vec()].concat();
        let (old, mut c) = (new(""), new(""));
        assert_eq!((clean(&mut c), c.len()), (Done::Clean, old.len()));
        let unpacked = |d: &[u8], k: &[u8]| { let o = objects(d).into_iter().find(|o| entry(d, &o.body, b"/Type").is_some_and(|v| &d[v] == k)).unwrap(); miniz_oxide::inflate::decompress_to_vec_zlib(&d[o.stream.unwrap()]).unwrap() };
        assert!(has(&unpacked(&old, b"/ObjStm"), SECRET) && has(&unpacked(&old, b"/Metadata"), SECRET));
        let o = unpacked(&c, b"/ObjStm");
        assert!(!has(&o, SECRET) && !has(&o, b"Camera") && has(&o, b"/Type/Page") && unpacked(&c, b"/Metadata").is_empty());

        let mut locked = new("/Encrypt 3 0 R");
        let mut signed = [&plain[..], b"\n10 0 obj\n<</Type/Sig/ByteRange[0 1 2 3]>>\nendobj\n"].concat();
        for v in [&mut locked, &mut signed] { let before = v.clone(); assert_eq!((clean(v), &before), (Done::Kept, &*v)); }
    }
    #[test]
    fn anything_else_stays_and_nothing_crashes() {
        for v in [&b"hello"[..], b"", b"PK\x03\x04", b"GIF89a"] { assert_eq!(clean(&mut v.to_vec()), Done::Unknown); }
        assert_eq!(clean(&mut b"II*\0\x08\0\0\0".to_vec()), Done::Kept, "raw photos");
        // Damaged files in every way.
        let mut x = 7u32;
        let all = [photo_file(6), b"\0\0\0\x10ftypheic\0\0\0\0\0\0\0\x20meta\0\0\0\0\0\0\0\x08hdlr\0\0\0\x08iinf\0\0\0\x08iloc".to_vec(), b"%PDF-1.4\n1 0 obj <</A(x)/Type/ObjStm/N 9/First 3>> stream\n1 2 3 endstream trailer <</Info 1 0 R>>".to_vec()];
        for f in &all {
            for n in 0..f.len() { clean(&mut f[..n].to_vec()); }
            for _ in 0..3000 {
                let mut v = f.clone();
                for _ in 0..3 { x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223); let i = (x >> 8) as usize % v.len(); v[i] = x as u8; }
                clean(&mut v);
            }
        }
    }
    #[test]
    fn damaged_lists_take_no_time() {
        let b = |k: &[u8; 4], v: &[u8]| [&(v.len() as u32 + 8).to_be_bytes(), &k[..], v].concat();
        let n = |v: &[u32]| v.iter().flat_map(|x| x.to_be_bytes()).collect::<Vec<_>>();
        let film = |size: u32, count: u32, many: u32, places: &[u32]| {
            let table = [b(b"stsz", &n(&[0, size, count])), b(b"stsc", &n(&[0, 1, 1, many, 1])), b(b"stco", &[n(&[0, places.len() as u32]), n(places)].concat())].concat();
            let mdia = [b(b"hdlr", b"\0\0\0\0\0\0\0\0meta\0\0\0\0\0\0\0\0\0\0\0\0"), b(b"minf", &b(b"stbl", &table))].concat();
            [b(b"ftyp", b"qt  \0\0\0\0"), b(b"mdat", &[7; 4000]), b(b"moov", &b(b"trak", &b(b"mdia", &mdia)))].concat()
        };
        let start = std::time::Instant::now();
        // Billions of pieces, as the list says.
        for (size, count) in [(0x7fff_ffff, 0xffff_ff00), (1, u32::MAX), (0, u32::MAX)] { assert_eq!(clean(&mut film(size, count, u32::MAX, &[24])), Done::Kept); }
        // A hundred thousand entries for the same place.
        let mut v = film(4000, 100_000, 1, &[24; 100_000]);
        assert_eq!(clean(&mut v), Done::Clean);
        assert!(v[24..4024].iter().all(|x| *x == 0));
        // A photo with many entries that contain nothing.
        let iloc = [&[0, 0, 0, 0, 0, 0, 0xff, 0xff][..], &[0, 9, 0, 0, 0xff, 0xff].repeat(65_535)].concat();
        let mut v = [b(b"ftyp", b"heic\0\0\0\0"), b(b"meta", &[vec![0; 4], b(b"hdlr", &[0; 24]), b(b"iinf", &[0; 6]), b(b"iloc", &iloc)].concat())].concat();
        assert_eq!(clean(&mut v), Done::Clean);
        assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
    }
}
