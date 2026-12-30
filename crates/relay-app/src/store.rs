//! What is on screen, and the actions that change it.

use crate::{dom, platform, texts};
use dioxus::prelude::*;
use relay_client::{Client, Error, Result, view::{ChannelView, Snapshot, Timeline}};
use relay_proto::{ChannelId, Content, EventId, UserAddr};
use serde_json::Value;
use std::{future::Future, sync::Arc};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase { Loading, Elsewhere, Broken, Out, In }

pub static PHASE: GlobalSignal<Phase> = Signal::global(|| Phase::Loading);
pub static ONLINE: GlobalSignal<bool> = Signal::global(|| true);
pub static SNAPSHOT: GlobalSignal<Option<Snapshot>> = Signal::global(|| None);
pub static CURRENT: GlobalSignal<Option<ChannelId>> = Signal::global(|| None);
pub static TIMELINE: GlobalSignal<Option<Timeline>> = Signal::global(|| None);
pub static PENDING: GlobalSignal<Vec<Outgoing>> = Signal::global(Vec::new);
/// The recovery code after registration, until the person has written it down.
pub static CODE: GlobalSignal<Option<String>> = Signal::global(|| None);
/// Answer of `/v1/me`.
pub static ME: GlobalSignal<Option<Value>> = Signal::global(|| None);
/// Read out by screen readers.
pub static LIVE: GlobalSignal<Vec<(u64, String)>> = Signal::global(Vec::new);
static CLIENT: GlobalSignal<Option<Arc<Client>>> = Signal::global(|| None);

/// A message on its way. It stays with its error if it could not be sent.
#[derive(Clone, PartialEq)]
pub struct Outgoing {
    pub id: u64,
    pub channel: ChannelId,
    pub text: String,
    pub mentions: Vec<UserAddr>,
    pub reply_to: Option<EventId>,
    pub files: Vec<(dioxus::html::FileData, String)>,
    pub uploading: Option<String>,
    pub error: Option<String>,
}
pub fn number() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    N.fetch_add(1, Ordering::Relaxed)
}

/// Runs work that has to finish even if the part of the screen that started it closes.
pub fn go(f: impl Future<Output = ()> + 'static) { dioxus::core::spawn_forever(f); }

pub fn client() -> Result<Arc<Client>> {
    CLIENT.peek().clone().ok_or(Error::Invalid("unauthorized", "not signed in"))
}
pub fn me() -> Option<UserAddr> { SNAPSHOT.read().as_ref().map(|s| s.me.user.clone()) }
pub fn channel(id: ChannelId) -> Option<ChannelView> { SNAPSHOT.read().as_ref()?.channels.iter().find(|c| c.id == id).cloned() }
pub fn announce(text: String) {
    let id = number();
    LIVE.write().push((id, text));
    go(async move { platform::sleep(8000).await; LIVE.write().retain(|(i, _)| *i != id); });
}

pub fn boot(steal: bool) {
    *PHASE.write() = Phase::Loading;
    go(async move {
        let lost = || { *CLIENT.write() = None; *PHASE.write() = Phase::Elsewhere; };
        if !platform::lock(steal, lost).await {
            *PHASE.write() = Phase::Elsewhere;
            return;
        }
        let r = async { Client::resume(platform::storage().await?).await }.await;
        match r {
            Ok(Some(c)) => signed_in(c).await,
            Ok(None) => *PHASE.write() = Phase::Out,
            Err(e) => {
                eprintln!("{e}");
                *PHASE.write() = Phase::Broken;
            }
        }
    });
}
pub async fn signed_in(c: Client) {
    let c = Arc::new(c);
    *CLIENT.write() = Some(c.clone());
    refresh().await;
    *PHASE.write() = Phase::In;
    go(follow(c));
    let _ = load_me().await;
}
pub async fn load_me() -> Result<()> {
    let v = api("GET", "/v1/me", Value::Null).await?;
    *ME.write() = Some(v);
    Ok(())
}
pub fn signed_out() {
    *CLIENT.write() = None;
    *PHASE.write() = Phase::Out;
    *SNAPSHOT.write() = None;
    *TIMELINE.write() = None;
    *CURRENT.write() = None;
    *ME.write() = None;
    *CODE.write() = None;
    PENDING.write().clear();
}

/// Waits for news from the server as long as somebody is signed in.
async fn follow(c: Arc<Client>) {
    let mut pause = 1000;
    let same = |c: &Arc<Client>| CLIENT.peek().as_ref().is_some_and(|x| Arc::ptr_eq(x, c));
    while same(&c) {
        match c.poll(25).await {
            Ok(changed) => {
                pause = 1000;
                if !*ONLINE.peek() { *ONLINE.write() = true; }
                if changed && same(&c) { refresh().await; }
            }
            Err(_) if !same(&c) => return,
            Err(e) if e.code() == "unauthorized" => {
                let _ = c.logout().await;
                signed_out();
                return;
            }
            Err(_) => {
                if *ONLINE.peek() { *ONLINE.write() = false; }
                platform::sleep(pause).await;
                pause = (pause * 2).min(30_000);
            }
        }
    }
}

/// Reads the newest state of the client and changes only what is different.
pub async fn refresh() {
    let Ok(c) = client() else { return };
    let s = c.snapshot().await;
    let current = CURRENT.peek().filter(|id| s.channels.iter().any(|c| c.id == *id));
    let t = match current { Some(id) => Some(c.timeline(id).await), None => None };
    // Somebody may have opened another conversation or signed out in the meantime.
    if client().is_err() { return }
    if SNAPSHOT.peek().as_ref() != Some(&s) { *SNAPSHOT.write() = Some(s); }
    if *CURRENT.peek() == current || current.is_none() {
        if *CURRENT.peek() != current { *CURRENT.write() = current; }
        if *TIMELINE.peek() != t { *TIMELINE.write() = t; }
    }
}
pub async fn open(id: Option<ChannelId>) {
    *TIMELINE.write() = None;
    *CURRENT.write() = id;
    refresh().await;
}
/// Loads history until a certain message is there, then moves to it.
pub async fn open_at(channel: ChannelId, message: EventId) {
    if *CURRENT.peek() != Some(channel) { open(Some(channel)).await; }
    loop {
        let more = match TIMELINE.peek().as_ref() {
            Some(t) => t.has_older && !t.messages.iter().any(|m| m.id == message),
            None => false,
        };
        let Ok(c) = client() else { return };
        if !more || *CURRENT.peek() != Some(channel) || c.load_older(channel).await.is_err() { break }
        refresh().await;
    }
    platform::sleep(50).await;
    dom::relay_to(&format!("m-{message}"));
}
pub async fn api(method: &str, path: &str, body: Value) -> Result<Value> { client()?.api(method, path, &body).await }
pub async fn get<T: serde::de::DeserializeOwned>(path: &str) -> Result<T> {
    serde_json::from_value(api("GET", path, Value::Null).await?).map_err(|_| Error::Invalid("unknown", "unexpected answer of the server"))
}

pub fn post(mut m: Outgoing) {
    m.error = None;
    m.uploading = None;
    { let mut p = PENDING.write(); p.retain(|x| x.id != m.id); p.push(m.clone()); }
    let update = |id: u64, f: &dyn Fn(&mut Outgoing)| if let Some(x) = PENDING.write().iter_mut().find(|x| x.id == id) { f(x) };
    go(async move {
        let r = async {
            let c = client()?;
            let mut attachments = vec![];
            for (f, alt) in &m.files {
                update(m.id, &|x| x.uploading = Some(f.name()));
                let data = f.read_bytes().await.map_err(|_| Error::Invalid("file", "the file could not be read"))?;
                let mime = f.content_type().filter(|t| !t.is_empty()).unwrap_or_else(|| "application/octet-stream".into());
                attachments.push(c.upload(m.channel, &f.name(), &mime, Some(alt.trim().to_owned()).filter(|a| !a.is_empty()), data.to_vec()).await?);
            }
            c.send(m.channel, Content::Text { body: m.text.clone(), reply_to: m.reply_to, mentions: m.mentions.clone(), attachments }).await
        }.await;
        match r {
            Ok(_) => { refresh().await; discard(m.id); }
            Err(e) => { let e = texts::error(&e); update(m.id, &|x| { x.error = Some(e.clone()); x.uploading = None; }); }
        }
    });
}
pub fn discard(id: u64) { PENDING.write().retain(|x| x.id != id); }

/// Address as people type it: short for the own server.
pub fn short(u: &UserAddr) -> String {
    let own = SNAPSHOT.peek().as_ref().is_some_and(|s| s.server.server == u.server());
    if own { format!("@{}", u.name()) } else { u.to_string() }
}
/// `kim`, `@kim` or `@kim:chat.example.org` as a full address.
pub fn address(text: &str, server: &str) -> Option<UserAddr> {
    let s = text.trim().to_lowercase();
    let s = s.strip_prefix('@').unwrap_or(&s);
    let (name, server) = s.split_once(':').unwrap_or((s, server));
    UserAddr::new(name, server).ok()
}
/// Members whose address is written in the text.
pub fn mentions(text: &str, members: &[relay_proto::Member], own: &str) -> Vec<UserAddr> {
    let words: Vec<_> = text.split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '(' | ')' | '!' | '?' | '"')).map(|w| w.trim_end_matches(['.', ':', '-'])).filter(|w| w.starts_with('@')).collect();
    members.iter().map(|m| &m.user).filter(|u| words.iter().any(|w| *w == u.to_string() || (u.server() == own && w.strip_prefix('@') == Some(u.name())))).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn addresses_and_mentions() {
        assert_eq!(address("kim", "a.org").unwrap().to_string(), "@kim:a.org");
        assert_eq!(address(" @Kim:B.org ", "a.org").unwrap().to_string(), "@kim:b.org");
        assert!(address("kim meier", "a.org").is_none());
        let m: Vec<relay_proto::Member> = ["@kim:a.org", "@kim:b.org", "@eva:a.org"].iter()
            .map(|u| serde_json::from_value(serde_json::json!({ "user": u, "display_name": "x", "role": "member" })).unwrap()).collect();
        let found: Vec<_> = mentions("@kim, siehe @kim:b.org. Nicht x@eva", &m, "a.org").iter().map(ToString::to_string).collect();
        assert_eq!(found, ["@kim:a.org", "@kim:b.org"]);
    }
}
