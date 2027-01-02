//! How Relay servers talk to each other.
//!
//! Every request is signed with the sending server's ECDSA P-384 key. The signature covers the
//! receiver, the time, a random number and the whole body, so a request can neither be altered,
//! nor replayed, nor passed on to a third server. TLS protects the connection in addition.

use base64::{Engine, engine::general_purpose::STANDARD_NO_PAD as BASE64};
use p384::ecdsa::{Signature, SigningKey, VerifyingKey, signature::{Signer, Verifier}};
use relay_crypto::{Key, primitives::encode, random};
use relay_proto::*;
use relay_store::{Ask, Peer, Push, PushAnswer};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha384};
use std::{collections::HashMap, sync::Mutex, time::Duration};

pub const HEADER_ORIGIN: &str = "x-relay-origin";
pub const HEADER_TIME: &str = "x-relay-time";
pub const HEADER_NONCE: &str = "x-relay-nonce";
pub const HEADER_SIGNATURE: &str = "x-relay-signature";
/// Accepted difference between the clocks of two servers.
pub const MAX_SKEW: i64 = 120;
/// Largest answer another server may send, apart from files.
const MAX_ANSWER: usize = 64 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum FedError {
    #[error("the request is not signed correctly")]
    Signature,
    #[error("the request is too old or was seen before")]
    Replay,
    #[error("{0} cannot be reached: {1}")]
    Unavailable(String, String),
    #[error("{}", .0.message)]
    Refused(ApiError),
}

/// Something a person on one server does in a channel that another server manages.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Act {
    pub user: UserAddr,
    pub device: Option<DeviceId>,
    pub channel: ChannelId,
    pub what: What,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "do", content = "with", rename_all = "snake_case")]
pub enum What {
    Send(SendEvent),
    Commit(PostCommit),
    Member(MemberChange),
    Update(UpdateChannel),
    Delete(EventId),
    /// The same with the signed statement of whoever deletes it. Older servers know only `Delete`.
    Retract { target: EventId, proof: EncryptedPayload },
    GroupInfo,
    /// Deletes the whole channel.
    Erase,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AskUser {
    pub user: UserAddr,
    /// Who wants to know, and for which channel. Older servers do not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<UserAddr>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<ChannelId>,
}
/// Answer to an [`Ask`](relay_store::Ask). Everything but a yes looks the same.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Asked {
    /// Somebody who lets the person who asks add them right away.
    pub added: Option<UserInfo>,
}
/// Somebody has accepted a request.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SaidYes {
    pub channel: ChannelId,
    pub user: UserInfo,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AskJoin {
    pub user: UserAddr,
    pub channel: ChannelId,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AskAvatar {
    pub user: UserAddr,
    pub hash: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AskBlob {
    pub blob: BlobId,
    pub range: Option<String>,
}

#[derive(Clone)]
pub struct ServerKey(SigningKey);

impl ServerKey {
    pub fn derive(master: &Key) -> Self {
        // A P-384 scalar needs 48 bytes; the first counter value works except with negligible odds.
        for i in 0u8.. {
            let mut b = [0u8; 48];
            relay_crypto::primitives::hkdf(b"relay federation key v1", master.as_bytes(), &[i], &mut b);
            if let Ok(k) = SigningKey::from_slice(&b) {
                return Self(k);
            }
        }
        unreachable!("one of 256 candidates is below the group order")
    }
    pub fn public(&self) -> Vec<u8> {
        self.0.verifying_key().to_sec1_point(true).as_bytes().to_vec()
    }
}

/// Short form for people to compare on the phone when they connect two servers.
pub fn fingerprint(public: &[u8]) -> String {
    Sha384::digest(public)[..16].chunks(2).map(|c| format!("{:02x}{:02x}", c[0], c[1])).collect::<Vec<_>>().join(" ")
}

fn to_sign(from: &str, to: &str, path: &str, time: i64, nonce: &str, body: &[u8]) -> Vec<u8> {
    encode(&[b"relay federation v1", from.as_bytes(), to.as_bytes(), path.as_bytes(), &time.to_be_bytes(), nonce.as_bytes(), &Sha384::digest(body)])
}

#[derive(Debug, Clone)]
pub struct Signed {
    pub origin: String,
    pub time: i64,
    pub nonce: String,
    pub signature: String,
}

pub fn sign(key: &ServerKey, from: &str, to: &str, path: &str, body: &[u8]) -> Signed {
    let (time, nonce) = (chrono::Utc::now().timestamp(), BASE64.encode(random(18)));
    let s: Signature = key.0.sign(&to_sign(from, to, path, time, &nonce, body));
    Signed { origin: from.into(), time, nonce, signature: BASE64.encode(s.to_bytes()) }
}

/// Checks incoming requests and remembers them for as long as they could be repeated.
#[derive(Default)]
pub struct Guard {
    seen: Mutex<HashMap<String, i64>>,
}
impl Guard {
    pub fn check(&self, s: &Signed, public: &[u8], me: &str, path: &str, body: &[u8]) -> Result<(), FedError> {
        let now = chrono::Utc::now().timestamp();
        if s.time.abs_diff(now) > MAX_SKEW as u64 {
            return Err(FedError::Replay);
        }
        let key = VerifyingKey::from_sec1_bytes(public).map_err(|_| FedError::Signature)?;
        let sig = BASE64.decode(&s.signature).ok().and_then(|b| Signature::from_slice(&b).ok()).ok_or(FedError::Signature)?;
        key.verify(&to_sign(&s.origin, me, path, s.time, &s.nonce, body), &sig).map_err(|_| FedError::Signature)?;
        // Only correctly signed requests take up memory.
        let mut seen = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        seen.retain(|_, t| *t > now - 2 * MAX_SKEW);
        if seen.insert(format!("{} {}", s.origin, s.nonce), s.time).is_some() {
            return Err(FedError::Replay);
        }
        Ok(())
    }
}

/// Makes requests to other servers.
#[derive(Clone)]
pub struct Client {
    http: reqwest::Client,
    key: ServerKey,
    me: String,
}
impl Client {
    pub fn new(key: ServerKey, me: &str) -> Self {
        let http = reqwest::Client::builder()
            // A redirect could point a signed request at an internal service.
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(5))
            .read_timeout(Duration::from_secs(30))
            .build()
            .expect("the HTTP client starts");
        Self { http, key, me: me.into() }
    }

    async fn post(&self, p: &Peer, path: &str, body: Vec<u8>) -> Result<reqwest::Response, FedError> {
        let gone = |e: String| FedError::Unavailable(p.server.clone(), e);
        let s = sign(&self.key, &self.me, &p.server, path, &body);
        let r = self.http.post(format!("{}{path}", p.url)).header("content-type", "application/json")
            .header(HEADER_ORIGIN, s.origin).header(HEADER_TIME, s.time).header(HEADER_NONCE, s.nonce).header(HEADER_SIGNATURE, s.signature)
            .body(body).send().await.map_err(|e| gone(e.without_url().to_string()))?;
        if r.status().is_success() {
            return Ok(r);
        }
        let status = r.status();
        match limited(r).await.ok().and_then(|b| serde_json::from_slice::<ApiError>(&b).ok()) {
            Some(e) if e.code != ErrorCode::Internal => Err(FedError::Refused(e)),
            _ => Err(gone(format!("status {status}"))),
        }
    }
    async fn ask<Q: Serialize, A: DeserializeOwned>(&self, p: &Peer, path: &str, q: &Q) -> Result<A, FedError> {
        let gone = |e: String| FedError::Unavailable(p.server.clone(), e);
        let r = self.post(p, path, serde_json::to_vec(q).map_err(|e| gone(e.to_string()))?).await?;
        serde_json::from_slice(&limited(r).await.map_err(gone)?).map_err(|e| gone(e.to_string()))
    }

    pub async fn push(&self, p: &Peer, push: &Push) -> Result<PushAnswer, FedError> {
        self.ask(p, "/fed/v1/push", push).await
    }
    pub async fn act(&self, p: &Peer, act: &Act) -> Result<serde_json::Value, FedError> {
        self.ask(p, "/fed/v1/act", act).await
    }
    pub async fn keys(&self, p: &Peer, user: &UserAddr, by: &UserAddr, channel: Option<ChannelId>) -> Result<ClaimedKeys, FedError> {
        let k: ClaimedKeys = self.ask(p, "/fed/v1/keys", &AskUser { user: user.clone(), by: Some(by.clone()), channel }).await?;
        if &k.user == user { Ok(k) } else { Err(FedError::Signature) }
    }
    pub async fn profile(&self, p: &Peer, user: &UserAddr) -> Result<UserInfo, FedError> {
        let u: UserInfo = self.ask(p, "/fed/v1/profile", &AskUser { user: user.clone(), by: None, channel: None }).await?;
        if &u.user == user { Ok(u) } else { Err(FedError::Signature) }
    }
    /// Asks whether somebody may be added to a channel here, or passes the request on to them.
    pub async fn request(&self, p: &Peer, a: &Ask) -> Result<Option<UserInfo>, FedError> {
        let r: Asked = self.ask(p, "/fed/v1/request", a).await?;
        if r.added.as_ref().is_none_or(|u| u.user == a.user) { Ok(r.added) } else { Err(FedError::Signature) }
    }
    pub async fn said_yes(&self, p: &Peer, q: &SaidYes) -> Result<(), FedError> {
        self.ask(p, "/fed/v1/accepted", q).await
    }
    /// Tells the server that manages channels of one of our people about their new name or picture.
    pub async fn tell_profile(&self, p: &Peer, u: &UserInfo) -> Result<(), FedError> {
        self.ask(p, "/fed/v1/profile-news", u).await
    }
    pub async fn tell_deleted(&self, p: &Peer, channel: ChannelId) -> Result<(), FedError> {
        self.ask(p, "/fed/v1/deleted", &channel).await
    }
    /// Public channels of another server. It only learns what was searched for, not by whom.
    pub async fn discover(&self, p: &Peer, query: &str) -> Result<Vec<ChannelInfo>, FedError> {
        self.ask(p, "/fed/v1/discover", &query).await
    }
    pub async fn join(&self, p: &Peer, q: &AskJoin) -> Result<(), FedError> {
        self.ask(p, "/fed/v1/join", q).await
    }
    pub async fn avatar(&self, p: &Peer, q: &AskAvatar) -> Result<Vec<u8>, FedError> {
        limited(self.post(p, "/fed/v1/avatar", serde_json::to_vec(q).unwrap_or_default()).await?).await.map_err(|e| FedError::Unavailable(p.server.clone(), e))
    }
    pub async fn blob(&self, p: &Peer, q: &AskBlob) -> Result<reqwest::Response, FedError> {
        self.post(p, "/fed/v1/blob", serde_json::to_vec(q).unwrap_or_default()).await
    }
    /// Public facts about a server. Used once, when an administrator connects it.
    pub async fn info(&self, url: &str) -> Result<ServerInfo, FedError> {
        let gone = |e: String| FedError::Unavailable(url.into(), e);
        let r = self.http.get(format!("{}/.well-known/relay", url.trim_end_matches('/'))).send().await.map_err(|e| gone(e.without_url().to_string()))?;
        serde_json::from_slice(&limited(r).await.map_err(gone)?).map_err(|e| gone(e.to_string()))
    }
}

/// Reads an answer without letting the other side fill the memory.
async fn limited(mut r: reqwest::Response) -> Result<Vec<u8>, String> {
    let mut out = vec![];
    while let Some(c) = r.chunk().await.map_err(|e| e.to_string())? {
        if out.len() + c.len() > MAX_ANSWER {
            return Err("the answer is too large".into());
        }
        out.extend_from_slice(&c);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_cannot_be_altered_replayed_or_redirected() {
        let (key, other) = (ServerKey::derive(&Key::generate()), ServerKey::derive(&Key::generate()));
        let g = Guard::default();
        let s = sign(&key, "a.test", "b.test", "/fed/v1/push", b"body");
        let p = key.public();
        assert_eq!(p.len(), 49);
        assert!(g.check(&s, &p, "b.test", "/fed/v1/push", b"changed").is_err());
        assert!(g.check(&s, &p, "c.test", "/fed/v1/push", b"body").is_err(), "meant for somebody else");
        assert!(g.check(&s, &p, "b.test", "/fed/v1/act", b"body").is_err());
        assert!(g.check(&s, &other.public(), "b.test", "/fed/v1/push", b"body").is_err());
        assert!(g.check(&Signed { origin: "x.test".into(), ..s.clone() }, &p, "b.test", "/fed/v1/push", b"body").is_err());
        assert!(g.check(&Signed { time: s.time - 500, ..s.clone() }, &p, "b.test", "/fed/v1/push", b"body").is_err());
        g.check(&s, &p, "b.test", "/fed/v1/push", b"body").unwrap();
        assert!(matches!(g.check(&s, &p, "b.test", "/fed/v1/push", b"body"), Err(FedError::Replay)));
    }
    #[test]
    fn the_key_is_stable() {
        let m = Key::from_slice(&[1; 32]).unwrap();
        assert_eq!(ServerKey::derive(&m).public(), ServerKey::derive(&m).public());
        assert_eq!(fingerprint(&ServerKey::derive(&m).public()).len(), 39);
    }
}
