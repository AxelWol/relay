//! Everything in Relay that reads data from others, as functions that take any bytes. None of them may
//! crash or take long, whatever it gets. What they return does not matter, apart from a few things that
//! must always be true.
//!
//! `tests/damaged.rs` gives them damaged samples in every test run. `fuzz/` does the same for hours, and
//! learns from the program which changes lead somewhere new.

use relay_client::{avatar, format, measure, scam, scrub};
use relay_crypto::{Key, attachment, group::{Device, check_change, check_group}, identity::Account, keyfile, message, recovery, suite::Suite, vault::RecoveryCode};
use relay_proto::*;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::json;
use std::sync::OnceLock;

pub struct Reader {
    pub name: &'static str,
    pub read: fn(&[u8]),
    /// Genuine data to begin with.
    pub samples: fn() -> Vec<Vec<u8>>,
}

pub const READERS: &[Reader] = &[
    Reader { name: "text", read: text, samples: texts },
    Reader { name: "json", read: json_, samples: jsons },
    Reader { name: "group", read: group, samples: || { let w = world(); [&w.commit, &w.welcome, &w.info, &w.package].map(|b| b.0.clone()).into() } },
    Reader { name: "message", read: message_, samples: messages },
    Reader { name: "file", read: file, samples: || vec![attachment::seal_file(&Key::from_slice(&KEY).unwrap(), &[5; 200_000]), attachment::seal_file(&Key::from_slice(&KEY).unwrap(), b"")] },
    Reader { name: "picture", read: picture, samples: pictures },
    Reader { name: "pdf", read: pdf, samples: pdfs },
];

const KEY: [u8; 32] = [9; 32];

fn text(b: &[u8]) {
    let Ok(s) = std::str::from_utf8(b) else { return };
    format::blocks(s);
    scam::warnings(s, &[]);
    let k = scam::skeleton(s);
    scam::same_name(s, [k.as_str(), "Anna Berger"].into_iter());
    avatar::initials(s);
    avatar::draw(s);
    relay_server::manual::of("de").find(s);
    if let Ok(u) = s.parse::<UserAddr>() { assert_eq!(u.to_string().parse(), Ok(u), "one person has one name"); }
    let _ = RecoveryCode::parse(s);
    // The passphrase is not tried: that takes long on purpose.
    let _ = (keyfile::needs_passphrase(s), keyfile::read(s, None));
    let _ = s.parse::<recovery::Share>();
    brand::Colors::from(s);
    relay_client::http::escape(s);
    let _ = relay_client::http::Http::new(s, None);
}
fn texts() -> Vec<Vec<u8>> {
    let account = "@anna:a.test".parse().unwrap();
    [
        "**Hello** _there_ ~~no~~ `code`\n```rust\nfn x() {}\n```\n> quote\n> > deeper\n\n1. one\n2. two\n   - three\n- [x] done\n\n# Title\n| a | b |\n|---|:-:|\n| 1 | 2 |\n[link](https://example.org/x?y=1#z) https://xn--pple-43d.com @ben:b.test :smile:".to_owned(),
        "Please send 500 EUR to DE89 3704 0044 0532 0130 00 at once, or bc1qar0srrr7xfkvy5l643lydnw9re59gtzzwf5mdq. Call +49 30 123456".into(),
        "Аnnа Bеrgеr 👩‍👩‍👧‍👧 ﷽ e\u{301}\u{301}\u{301} \u{202e}gpj.exe".into(),
        "@anna:a.test".into(), "#1a7f6b".into(), "https://chat.example.org:8443/".into(), "Wie lösche ich eine Nachricht?".into(),
        RecoveryCode::generate().to_string(),
        keyfile::write(&account, &Key::from_slice(&KEY).unwrap(), "2027-01-02", None).unwrap(),
        recovery::split(&KEY, 2, 3).unwrap()[0].to_string(),
    ].map(String::into_bytes).into()
}

/// Reads it as `T`. What could be read can be written and read again, with the same result.
fn one<T: DeserializeOwned + Serialize>(b: &[u8]) -> Option<T> {
    let v: T = serde_json::from_slice(b).ok()?;
    let out = serde_json::to_value(&v).expect("can be written");
    let again: T = serde_json::from_value(out.clone()).expect("can be read again");
    assert_eq!(out, serde_json::to_value(again).unwrap());
    Some(v)
}
fn json_(b: &[u8]) {
    if let Some(c) = one::<Content>(b) { let _ = (c.validate(), c.search_text()); }
    if let Some(c) = one::<Card>(b) && let Ok(c) = c.tidy() {
        assert_eq!(c.tidy().as_ref(), Ok(&c), "tidy stays tidy");
        c.body();
    }
    // As a dishonest server could send it: not tidied.
    if let Some(c) = one::<CardEntry>(b) {
        let card = c.to_vcard();
        assert_eq!(card.split("\r\n").filter(|l| l.starts_with("BEGIN:")).count(), 1, "nobody can add a card of their own to an address book");
        assert!(!card.replace("\r\n", "").contains(|x: char| x.is_control() && x != '\t'));
        let name = c.file_name();
        assert!(!name.contains(['/', '\\', ':']) && !name.starts_with('.'), "{name}");
    }
    one::<Event>(b);
    one::<SendEvent>(b);
    one::<PostCommit>(b);
    one::<CreateChannel>(b);
    one::<ChannelInfo>(b);
    one::<ServerInfo>(b);
    one::<ClaimedKeys>(b);
    one::<SyncResponse>(b);
    one::<Log>(b);
    let _ = serde_json::from_slice::<RegisterRequest>(b);
    let _ = serde_json::from_slice::<ResetRequest>(b);
    let _ = serde_json::from_slice::<NewIdentity>(b);
    let _ = serde_json::from_slice::<LoginRequest>(b);
    let _ = serde_json::from_slice::<relay_store::Push>(b);
    let _ = serde_json::from_slice::<relay_federation::Act>(b);
    let _ = serde_json::from_slice::<relay_federation::AskUser>(b);
    let _ = serde_json::from_slice::<relay_federation::SaidYes>(b);
    let _ = serde_json::from_slice::<relay_client::prefs::Prefs>(b);
}
fn jsons() -> Vec<Vec<u8>> {
    let w = world();
    let id = EventId::new();
    let u = json!({ "user": "@anna:a.test", "display_name": "Anna", "role": "member" });
    let info = json!({ "id": w.channel, "hub": "a.test", "kind": "channel", "name": "Team", "topic": "", "visibility": "private", "level": "open", "federated": true, "archived": false, "created_by": "@anna:a.test", "created_at": "2027-01-02T10:00:00Z", "member_count": 2, "members": [u] });
    let event = json!({ "id": id, "channel_id": w.channel, "seq": 3, "sender": "@anna:a.test", "kind": "message", "payload": { "type": "text", "body": "hello" }, "at": "2027-01-02T10:00:00Z" });
    [
        serde_json::to_value(Content::text("hello")).unwrap(),
        json!({ "type": "text", "body": "x", "reply_to": id, "mentions": ["@ben:b.test"], "attachments": [{ "blob": BlobId::new(), "server": "a.test", "name": "a.png", "mime": "image/png", "size": 5, "key": B64(KEY.into()), "sha256": B64(KEY.into()) }] }),
        serde_json::to_value(Content::Edit { target: id, body: "y".into() }).unwrap(),
        serde_json::to_value(Content::Reaction { target: id, emoji: "👍".into(), remove: false }).unwrap(),
        serde_json::to_value(SendEvent::Encrypted { id, payload: w.sealed.clone(), blobs: vec![BlobId::new()] }).unwrap(),
        json!({ "position": "Engineer", "organization": "Relay; Ltd", "city": "Kiel\\n", "about": "Line\nEND:VCARD\nBEGIN:VCARD", "languages": ["de", "en"], "contacts": [{ "kind": "email", "value": "anna@example.org", "private": false }] }),
        json!({ "user": "@anna:a.test", "display_name": "Anna\r\nEND:VCARD\r\nBEGIN:VCARD", "updated_at": "2027-01-02T10:00:00Z", "card": { "position": "Engineer\rNOTE:x", "contacts": [{ "kind": "phone", "value": "+49 1\r\nTEL:110", "private": false }, { "kind": "web", "value": "https://a.test/\r\nBEGIN:VCARD", "private": false }] } }),
        info.clone(), event.clone(),
        json!({ "channel": info, "events": [event], "members": [u], "from_seq": 0 }),
        serde_json::to_value(&w.claim).unwrap(),
        serde_json::to_value(PostCommit { renew: false, base_epoch: Some(3), payload: CommitPayload { epoch: 4, commit: w.commit.clone(), welcome: None, welcome_for: vec![] }, group_info: w.info.clone(), link: None, members: vec![] }).unwrap(),
    ].iter().map(|v| serde_json::to_vec(v).unwrap()).collect()
}

/// A device in a group, and everything that others could send to it.
struct World { device: Device, channel: ChannelId, commit: B64, welcome: B64, info: B64, package: B64, claim: ClaimedKeys, sealed: EncryptedPayload, by: Account }
fn world() -> &'static World {
    static W: OnceLock<World> = OnceLock::new();
    W.get_or_init(|| {
        let suite = Suite(CryptoProfile::HybridPq);
        let person = |n: &str| Account::create(format!("@{n}:a.test").parse().unwrap(), suite).unwrap();
        let (anna, ben) = (person("anna"), person("ben"));
        let (a, b) = (Device::create(&anna, DeviceId::new()).unwrap(), Device::create(&ben, DeviceId::new()).unwrap());
        let (channel, other) = (ChannelId::new(), b.key_package(true).unwrap());
        a.create_group(channel).unwrap();
        a.confirm(channel).unwrap();
        let claim = ClaimedKeys { user: ben.user.clone(), identity_key: ben.identity.public.clone().into(), devices: vec![ClaimedDevice { device: b.id(), key_package: b.key_package(false).unwrap() }] };
        let first = a.change(channel, std::slice::from_ref(&claim), |_| false).unwrap();
        a.confirm(channel).unwrap();
        b.join(channel, first.welcome.as_ref().unwrap()).unwrap();
        let sealed = message::seal_content(&a, &Key::from_slice(&KEY).unwrap(), channel, 1, EventId::new(), &Content::text("hello"), None).unwrap();
        // Anna's next change. Ben's device has not seen it yet.
        let next = a.change(channel, &[], |_| false).unwrap();
        World { device: b, channel, commit: next.commit, welcome: first.welcome.unwrap(), info: next.group_info, package: other, claim, sealed, by: anna }
    })
}
fn group(b: &[u8]) {
    let (w, data) = (world(), B64(b.to_vec()));
    let before = w.device.epoch(w.channel);
    let kept = w.device.keep().unwrap();
    let _ = w.device.can_add(&data);
    let _ = w.device.is_in(&data);
    let _ = w.device.join(ChannelId::new(), &data);
    let _ = w.device.join_by_itself(ChannelId::new(), &data);
    if data != w.commit {
        assert!(w.device.apply(w.channel, &data).is_err(), "only the genuine change counts");
        assert_eq!(w.device.epoch(w.channel), before, "a refused change leaves everything as it was");
    }
    // What the server looks at.
    let _ = check_group(w.channel, 2, &data);
    for (old, commit, new) in [(&data, &w.commit, &w.info), (&w.info, &data, &w.info), (&w.info, &w.commit, &data)] { let _ = check_change(w.channel, old, commit, new); }
    w.device.back(kept).unwrap();
}

fn message_(b: &[u8]) {
    let (w, suite, key, id) = (world(), Suite(CryptoProfile::HybridPq), Key::from_slice(&KEY).unwrap(), EventId::new());
    for epoch in [0, 1, u64::MAX] { assert!(message::open_content(suite, &key, w.channel, id, &EncryptedPayload { epoch, ciphertext: B64(b.to_vec()) }).is_err(), "belongs to another message"); }
    let _ = message::open_link(w.channel, &key, &EpochLinkPayload { epoch: 1, sealed: B64(b.to_vec()) });
    let _ = Account::restore(w.by.user.clone(), suite, key, &B64(b.to_vec()), &B64(b.to_vec()));
    // Reports and the state of a device are JSON and binary with signed parts.
    if let Ok(e) = serde_json::from_slice::<Evidence>(b) { let _ = message::check_evidence(suite, w.channel, &e); }
    let _ = Device::import(b);
}
fn messages() -> Vec<Vec<u8>> {
    let w = world();
    let (suite, key, id) = (Suite(CryptoProfile::HybridPq), Key::from_slice(&KEY).unwrap(), EventId::new());
    let device = Device::create(&w.by, DeviceId::new()).unwrap();
    let sealed = message::seal_content(&device, &key, w.channel, 1, id, &Content::text("hello"), None).unwrap();
    let evidence = message::reveal(suite, &key, w.channel, id, &sealed).unwrap();
    vec![sealed.ciphertext.0, serde_json::to_vec(&evidence).unwrap(), w.device.export().unwrap().to_vec(), w.by.identity.public.clone()]
}

fn file(b: &[u8]) {
    let key = Key::from_slice(&KEY).unwrap();
    let _ = attachment::open_file(&key, b);
}

fn picture(b: &[u8]) {
    measure::fits(b);
    relay_store::avatars::image_type(b);
    let mut d = b.to_vec();
    scrub::clean(&mut d);
    // Once is enough.
    let mut again = d.clone();
    scrub::clean(&mut again);
    assert!(again.len() <= d.len());
}
fn pictures() -> Vec<Vec<u8>> {
    let b = |kind: &[u8], body: &[u8]| [&((body.len() + 8) as u32).to_be_bytes()[..], kind, body].concat();
    let riff = |k: &[u8], b: &[u8]| [k, &(b.len() as u32).to_le_bytes(), b, if b.len() % 2 == 1 { &[0][..] } else { &[] }].concat();
    let chunk = |k: &[u8], b: &[u8]| [&(b.len() as u32).to_be_bytes()[..], k, b, &[0; 4]].concat();
    let exif = [&b"MM\0\x2a\0\0\0\x08\0\x02\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\x01\x0f\0\x02\0\0\0\x06\0\0\0\x26\0\0\0\0"[..], b"Phone\0"].concat();
    let app1 = [b"Exif\0\0".to_vec(), exif.clone()].concat();
    let segment = |k: u8, v: &[u8]| [&[0xff, k][..], &((v.len() + 2) as u16).to_be_bytes(), v].concat();
    let table = [b(b"stsd", &[0; 100]), b(b"stsz", &[0, 0, 0, 0, 0, 0, 0, 9, 0, 0, 0, 1]), b(b"stsc", &[0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1]), b(b"stco", &[0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 24])].concat();
    let trak = b(b"trak", &[b(b"tkhd", &[7; 84]), b(b"mdia", &[b(b"mdhd", &[0; 24]), b(b"hdlr", b"\0\0\0\0\0\0\0\0meta\0\0\0\0\0\0\0\0\0\0\0\0"), b(b"minf", &b(b"stbl", &table))].concat())].concat());
    let infe = |id: u8, kind: &[u8]| b(b"infe", &[&[2, 0, 0, 0, 0, id, 0, 0][..], kind, b"\0"].concat());
    let ispe = b(b"iprp", &b(b"ipco", &b(b"ispe", &[0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 1, 0])));
    vec![
        [b"\x89PNG\r\n\x1a\n".to_vec(), chunk(b"IHDR", &[0, 0, 0, 9, 0, 0, 0, 9, 8, 2, 0, 0, 0]), chunk(b"eXIf", &exif), chunk(b"tEXt", b"Author\0Anna"), chunk(b"IDAT", b"picture"), chunk(b"IEND", b"")].concat(),
        [vec![0xff, 0xd8], segment(0xe1, &app1), segment(0xe2, b"ICC_PROFILE\0\x01\x01xx"), segment(0xc0, &[8, 0, 9, 0, 9, 1, 1, 0x11, 0]), segment(0xda, &[1, 1, 0, 0, 63, 0]), vec![0x12, 0xff, 0, 0x34, 0xff, 0xd9]].concat(),
        riff(b"RIFF", &[b"WEBP".to_vec(), riff(b"VP8X", &[0b10_1100, 0, 0, 0, 9, 0, 0, 9, 0, 0]), riff(b"VP8 ", b"picture"), riff(b"EXIF", &exif)].concat()),
        b"GIF89a\x09\0\x09\0\0\0\0\x21\xfe\x04note\0\x3b".to_vec(),
        [b(b"ftyp", b"qt  \0\0\0\0"), b(b"mdat", b"moving pictures"), b(b"moov", &[b(b"mvhd", &[7; 100]), trak, b(b"udta", &b(b"\xa9xyz", b"+54.3+10.1"))].concat())].concat(),
        [b(b"ftyp", b"heic\0\0\0\0"), b(b"meta", &[vec![0; 4], b(b"hdlr", &[0; 24]), b(b"iinf", &[vec![0, 0, 0, 0, 0, 2], infe(1, b"hvc1"), infe(2, b"Exif")].concat()), b(b"iloc", &[0, 0, 0, 0, 0x44, 0, 0, 1, 0, 2, 0, 0, 0, 1, 0, 0, 0, 200, 0, 0, 0, 7]), ispe].concat()), b(b"mdat", &exif)].concat(),
    ]
}

fn pdf(b: &[u8]) {
    let mut d = b.to_vec();
    scrub::clean(&mut d);
    let Some(p) = relay_pdf::Document::open(b.to_vec()) else { return };
    for i in 0..p.pages().min(2) {
        assert!(p.ratio(i) > 0.0);
        p.png(i, 200);
        p.text(i);
    }
}
fn pdfs() -> Vec<Vec<u8>> {
    let pack = |v: &str| miniz_oxide::deflate::compress_to_vec_zlib(v.as_bytes(), 1);
    let page = pack("BT /F1 24 Tf 20 100 Td (Hello) Tj ET 1 0 0 rg 20 20 60 40 re f q 50 0 0 50 100 20 cm /I Do Q");
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut at = vec![];
    let objects: [Vec<u8>; 6] = [
        b"<</Type/Catalog/Pages 2 0 R>>".into(), b"<</Type/Pages/Kids[3 0 R]/Count 1>>".into(),
        b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 200]/Contents 4 0 R/Resources<</Font<</F1 5 0 R>>/XObject<</I 6 0 R>>>>>>".into(),
        [format!("<</Length {}/Filter/FlateDecode>>stream\n", page.len()).as_bytes(), &page, b"\nendstream"].concat(),
        b"<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>".into(),
        b"<</Type/XObject/Subtype/Image/Width 2/Height 2/BitsPerComponent 8/ColorSpace/DeviceGray/Length 4>>stream\n\x00\xff\xff\x00\nendstream".into(),
    ];
    for (i, o) in objects.iter().enumerate() {
        at.push(out.len());
        out.extend([format!("{} 0 obj\n", i + 1).as_bytes(), o, b"\nendobj\n"].concat());
    }
    let start = out.len();
    out.extend(format!("xref\n0 7\n0000000000 65535 f \n{}trailer\n<</Size 7/Root 1 0 R/Info<</Author(Anna)>>>>\nstartxref\n{start}\n%%EOF", at.iter().map(|a| format!("{a:010} 00000 n \n")).collect::<String>()).into_bytes());
    assert!(relay_pdf::Document::open(out.clone()).is_some());
    vec![out]
}

/// Damages data, always the same way for the same number.
pub struct Damage(u64);
impl Damage {
    pub fn new(seed: u64) -> Self { Self(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1) }
    fn next(&mut self, below: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % below.max(1)
    }
    pub fn change(&mut self, all: &[Vec<u8>]) -> Vec<u8> {
        let mut d = all[self.next(all.len())].clone();
        for _ in 0..1 + self.next(4) {
            let n = d.len();
            let (at, len) = (self.next(n), 1 + self.next(32));
            let end = (at + len).min(n);
            match self.next(9) {
                0 if n > 0 => d[at] ^= 1 << self.next(8),
                1 if n > 0 => d[at] = [0, 1, 0x7f, 0x80, 0xff, b'"', b'\\', b'<'][self.next(8)],
                // Numbers at their limits, as lengths and positions.
                2 => { let v = [0u32, 1, 7, 0x7fff_ffff, 0x8000_0000, 0xffff_fff0, 0xffff_ffff][self.next(7)].to_be_bytes(); for (i, b) in v.iter().enumerate() { if let Some(x) = d.get_mut(at + i) { *x = *b; } } }
                3 => d.truncate(at),
                4 => { d.drain(at.min(n)..end); }
                5 => { let part = d[at.min(n)..end].to_vec(); for _ in 0..1 + self.next(40) { d.splice(at.min(n)..at.min(n), part.iter().copied()); } }
                6 => { let o = &all[self.next(all.len())]; let from = self.next(o.len()); let part = o[from..(from + len * 4).min(o.len())].to_vec(); d.splice(at.min(n)..end, part); }
                7 if n > 0 => { let b = self.next(n); d.swap(at, b); }
                _ => { let v = (0..len).map(|_| self.next(256) as u8).collect::<Vec<_>>(); d.splice(at.min(n)..at.min(n), v); }
            }
        }
        d
    }
}
