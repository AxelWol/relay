//! Write a Relay plugin in Rust.
//!
//! ```ignore
//! use relay_plugin_sdk::*;
//!
//! fn manifest() -> Manifest { Manifest::new("hello", "1.0.0", "Says hello").command("hello", "Greets you") }
//! fn handle(input: Input) -> Vec<Action> { vec![Action::post("Hello!")] }
//! plugin!(manifest, handle);
//! ```
//!
//! Build with `cargo build --release --target wasm32-unknown-unknown`, install with
//! `relay-admin plugin install hello.wasm`.

use serde::{Deserialize, Serialize};
pub use serde_json::{Map, Value, json};

#[derive(Debug, Clone, Serialize)]
pub struct Manifest {
    pub name: String,
    pub version: String,
    pub description: String,
    pub commands: Vec<Command>,
    pub reads_messages: bool,
}
#[derive(Debug, Clone, Serialize)]
pub struct Command {
    pub name: String,
    pub help: String,
}
impl Manifest {
    pub fn new(name: &str, version: &str, description: &str) -> Self {
        Self { name: name.into(), version: version.into(), description: description.into(), commands: vec![], reads_messages: false }
    }
    pub fn command(mut self, name: &str, help: &str) -> Self {
        self.commands.push(Command { name: name.into(), help: help.into() });
        self
    }
    /// Ask for every message in open channels, not only commands.
    pub fn reads_messages(mut self) -> Self {
        self.reads_messages = true;
        self
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Input {
    Command { command: String, args: String, channel: String, user: String, state: Map<String, Value> },
    Message { body: String, channel: String, user: String, state: Map<String, Value> },
}
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Action {
    Post { body: String },
    Set { key: String, value: Value },
}
impl Action {
    pub fn post(body: impl Into<String>) -> Self {
        Self::Post { body: body.into() }
    }
    pub fn set(key: impl Into<String>, value: Value) -> Self {
        Self::Set { key: key.into(), value }
    }
}

/// Exports the functions the server calls.
#[macro_export]
macro_rules! plugin {
    ($manifest:path, $handle:path) => {
        #[cfg(target_arch = "wasm32")]
        #[unsafe(no_mangle)]
        pub extern "C" fn relay_manifest() -> u64 {
            $crate::pack(&$manifest())
        }
        #[cfg(target_arch = "wasm32")]
        #[unsafe(no_mangle)]
        pub extern "C" fn relay_alloc(len: u32) -> u32 {
            $crate::alloc(len)
        }
        #[cfg(target_arch = "wasm32")]
        #[unsafe(no_mangle)]
        pub extern "C" fn relay_handle(ptr: u32, len: u32) -> u64 {
            $crate::pack(&$handle($crate::unpack(ptr, len)))
        }
    };
}

// The module instance lives for one call only, so handing out leaked memory is fine.
#[doc(hidden)]
pub fn pack<T: Serialize>(v: &T) -> u64 {
    let b = serde_json::to_vec(v).unwrap_or_default().leak();
    ((b.as_ptr() as usize as u64) << 32) | b.len() as u64
}
#[doc(hidden)]
pub fn alloc(len: u32) -> u32 {
    vec![0u8; len as usize].leak().as_mut_ptr() as usize as u32
}
#[doc(hidden)]
#[cfg(target_arch = "wasm32")]
#[allow(unsafe_code)]
pub fn unpack(ptr: u32, len: u32) -> Input {
    // SAFETY: the host wrote `len` bytes to memory it got from `alloc(len)` in this instance.
    let b = unsafe { std::slice::from_raw_parts(ptr as usize as *const u8, len as usize) };
    serde_json::from_slice(b).expect("the host sends valid input")
}
