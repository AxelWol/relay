//! Damaged data must be refused quickly and without a crash. RELAY_FUZZ_SECONDS lets it run longer, and
//! then with other changes each time.

use relay_fuzz::{Damage, READERS};
use std::{panic::catch_unwind, time::{Duration, Instant, SystemTime, UNIX_EPOCH}};

fn check(name: &str) {
    let r = READERS.iter().find(|r| r.name == name).unwrap();
    let samples = (r.samples)();
    for s in &samples { (r.read)(s); }
    let longer: Option<u64> = std::env::var("RELAY_FUZZ_SECONDS").ok().and_then(|s| s.parse().ok());
    let (time, from) = match longer {
        Some(s) => (Duration::from_secs(s), SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos() as u64),
        None => (Duration::from_secs(4), 0),
    };
    let start = Instant::now();
    let mut n = 0;
    while start.elapsed() < time && (longer.is_some() || n < 20_000) {
        let d = Damage::new(from.wrapping_add(n)).change(&samples);
        let begin = Instant::now();
        let fine = catch_unwind(|| (r.read)(&d)).is_ok();
        if !fine || begin.elapsed() > Duration::from_secs(5) {
            let file = std::env::temp_dir().join(format!("relay-{name}-{}", from.wrapping_add(n)));
            std::fs::write(&file, &d).unwrap();
            panic!("{name}: {} with {}", if fine { "takes too long" } else { "crashes" }, file.display());
        }
        n += 1;
    }
    eprintln!("{name}: {n} damaged samples");
}

#[test] fn text() { check("text") }
#[test] fn json() { check("json") }
#[test] fn group() { check("group") }
#[test] fn message() { check("message") }
#[test] fn file() { check("file") }
#[test] fn picture() { check("picture") }
#[test] fn pdf() { check("pdf") }
#[test] fn every_reader_is_here() { assert_eq!(READERS.len(), 7) }
