use crate::{Error, Result};
use relay_proto::{ApiError, ErrorCode};
use reqwest::{Method, RequestBuilder};
use serde::{Serialize, de::DeserializeOwned};
use std::time::Duration;

#[derive(Clone)]
pub struct Http {
    pub(crate) client: reqwest::Client,
    pub base: String,
    /// Absent in browsers, where a cookie that scripts cannot read takes its place.
    pub token: Option<String>,
}

/// Longer than the server waits for news. Without an end, a server that accepts requests but never
/// answers would block the app for good.
const PATIENCE: Duration = Duration::from_secs(60);
/// For files: slow connections need long, but not forever.
fn patience(bytes: usize) -> Duration {
    PATIENCE + Duration::from_secs(bytes as u64 / 20_000)
}

/// Longest answer except for files. A full page of the longest messages has less.
const MOST: usize = 128 * 1024 * 1024;

fn offline(e: reqwest::Error) -> Error {
    Error::Offline(e.without_url().to_string())
}

impl Http {
    pub fn new(base: &str, token: Option<String>) -> Result<Self> {
        let base = base.trim().trim_end_matches('/').to_owned();
        // Only this computer. The last one is how the Android emulator calls it; elsewhere that could be
        // anybody's computer, so released apps do not know it.
        let emulator = cfg!(all(target_os = "android", debug_assertions));
        let local = ["http://127.0.0.1", "http://localhost", "http://[::1]", "http://10.0.2.2"][..if emulator { 4 } else { 3 }].iter().any(|p| {
            base.strip_prefix(p).is_some_and(|r| r.is_empty() || r.starts_with(':'))
        });
        if !base.starts_with("https://") && !local {
            return Err(Error::Invalid("insecure_server", "the address of the server must start with https://"));
        }
        let client = reqwest::Client::builder();
        // A Relay server never sends anybody elsewhere. Whoever does wants to see the token, or hide where
        // things come from. In browsers, the policy of the page takes care of that.
        #[cfg(not(target_arch = "wasm32"))]
        let client = client.redirect(reqwest::redirect::Policy::none());
        Ok(Self { client: client.build().map_err(offline)?, base, token })
    }

    fn request(&self, m: Method, path: &str) -> RequestBuilder {
        let r = self.client.request(m, format!("{}{path}", self.base)).header("x-relay-client", "relay");
        match &self.token {
            Some(t) => r.bearer_auth(t),
            None => r,
        }
    }
    /// `most`: a server could send without end, until this device has no memory left.
    async fn finish(r: RequestBuilder, most: usize) -> Result<Vec<u8>> {
        #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
        let mut r = r.send().await.map_err(offline)?;
        let status = r.status();
        let too_long = || Error::Offline("the answer is too long".into());
        if r.content_length().is_some_and(|n| n > most as u64) { return Err(too_long()); }
        #[cfg(target_arch = "wasm32")]
        let body = r.bytes().await.map_err(offline)?.to_vec();
        #[cfg(not(target_arch = "wasm32"))]
        let body = {
            let mut body = vec![];
            while let Some(b) = r.chunk().await.map_err(offline)? {
                if body.len() + b.len() > most { return Err(too_long()); }
                body.extend_from_slice(&b);
            }
            body
        };
        if status.is_success() {
            return Ok(body);
        }
        Err(match serde_json::from_slice::<ApiError>(&body) {
            Ok(e) => Error::Api(e),
            // A proxy answered instead of the server.
            Err(_) if status.is_server_error() || status.is_redirection() => Error::Offline(status.to_string()),
            Err(_) => Error::Api(ApiError { code: ErrorCode::Internal, message: status.to_string() }),
        })
    }
    pub async fn call<Q: Serialize, A: DeserializeOwned>(&self, m: Method, path: &str, body: &Q) -> Result<A> {
        decode(&Self::finish(self.request(m, path).timeout(PATIENCE).json(body), MOST).await?)
    }
    pub async fn get<A: DeserializeOwned>(&self, path: &str) -> Result<A> {
        decode(&Self::finish(self.request(Method::GET, path).timeout(PATIENCE), MOST).await?)
    }
    pub async fn upload<A: DeserializeOwned>(&self, path: &str, data: Vec<u8>) -> Result<A> {
        decode(&Self::finish(self.request(Method::POST, path).timeout(patience(data.len())).body(data), MOST).await?)
    }
    /// `size` is what to expect.
    pub async fn bytes(&self, path: &str, size: usize) -> Result<Vec<u8>> {
        Self::finish(self.request(Method::GET, path).timeout(patience(size)), size.saturating_add(size / 1000).saturating_add(64 * 1024)).await
    }
}

fn decode<A: DeserializeOwned>(b: &[u8]) -> Result<A> {
    // 204 has no body; `()` and `Value` accept null.
    let b = if b.is_empty() { b"null" } else { b };
    serde_json::from_slice(b).map_err(|e| Error::Offline(format!("unexpected answer: {e}")))
}

/// Escapes a value for use in a query string or path.
pub fn escape(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_encrypted_connections() {
        for ok in ["https://chat.example.org", "http://localhost:8080/", "http://127.0.0.1:1"] {
            assert!(Http::new(ok, None).is_ok(), "{ok}");
        }
        for bad in ["http://chat.example.org", "http://localhost.evil.com", "http://127.0.0.1.evil.com", "ftp://x", ""] {
            assert!(Http::new(bad, None).is_err(), "{bad}");
        }
    }
    #[test]
    fn escaping() {
        assert_eq!(escape("a b&ü"), "a%20b%26%C3%BC");
    }
}
