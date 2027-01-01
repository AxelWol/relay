//! Types and rules shared by the server, every client and the admin tool.
//!
//! Nothing in here performs I/O, so the same code runs natively and in WebAssembly.

pub mod api;
pub mod brand;
pub mod card;
pub mod content;
pub mod ids;
pub mod model;
pub mod policy;

pub use api::*;
pub use brand::Colors;
pub use card::*;
pub use content::*;
pub use ids::*;
pub use model::*;

/// Version of the client and federation protocol. A breaking change bumps this.
pub const PROTOCOL_VERSION: u32 = 2;
/// Longest accepted message body, in bytes of UTF-8.
pub const MAX_BODY_BYTES: usize = 32 * 1024;
/// Longest accepted JSON event payload (ciphertext included).
pub const MAX_EVENT_BYTES: usize = 128 * 1024;
