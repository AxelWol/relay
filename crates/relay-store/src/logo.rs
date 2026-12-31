//! The logo of the organisation.

use crate::{avatars::{hash, image_type}, *};
use relay_proto::B64;
use serde::{Deserialize, Serialize};

const MAX_BYTES: usize = 128 * 1024;

#[derive(Debug, Serialize, Deserialize)]
pub struct Logo {
    /// Fingerprint of the data. It is part of the address, so apps can keep the logo for good.
    pub hash: String,
    pub data: B64,
}

impl Store {
    pub fn logo(&self) -> Option<Arc<Logo>> {
        self.logo.read().unwrap_or_else(|e| e.into_inner()).clone()
    }
    /// `None` takes it away.
    pub async fn set_logo(&self, data: Option<Vec<u8>>) -> Result<()> {
        // Pictures made of code (SVG) stay out: everybody loads this one, even before signing in.
        if data.as_ref().is_some_and(|d| d.len() > MAX_BYTES || image_type(d).is_none()) {
            return Err(StoreError::invalid("a logo is a PNG, JPEG or WebP image of at most 128 KB"));
        }
        self.set_setting("logo", data.map(|d| Logo { hash: hash(&d), data: B64(d) }).as_ref()).await
    }
}
