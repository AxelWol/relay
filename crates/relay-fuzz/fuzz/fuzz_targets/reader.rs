//! One program for everything; RELAY_READER says what reads the data.
#![no_main]
use std::sync::LazyLock;

static READ: LazyLock<fn(&[u8])> = LazyLock::new(|| {
    let name = std::env::var("RELAY_READER").expect("RELAY_READER");
    relay_fuzz::READERS.iter().find(|r| r.name == name).expect("one of READERS in src/lib.rs").read
});

libfuzzer_sys::fuzz_target!(|data: &[u8]| READ(data));
