//! Who can reach this person, and how well they know whoever writes.

use crate::{Client, Result, http::escape, prefs::Change, scam, state::State, view};
use chrono::{DateTime, Duration, Utc};
use relay_proto::*;
use reqwest::Method;
use serde::Serialize;
use serde_json::{Value, json};

/// Accounts younger than this deserve a note.
const YOUNG_DAYS: i64 = 14;
/// People whose request was accepted count as new for this time.
const NEW_CONTACT_DAYS: i64 = 30;

/// Something to know about a person before trusting them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Hint {
    FirstContact,
    /// The account is this many days old.
    Young { days: i64 },
    Elsewhere { server: String },
    /// Looks like the name of somebody else whom this person knows.
    SameName { name: String, user: UserAddr },
}
/// A request with everything that helps to decide.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RequestView {
    pub request: ContactRequest,
    pub hints: Vec<Hint>,
    /// Channels that both are in.
    pub common: Vec<String>,
}

impl State {
    pub(crate) fn blocks(&self, u: &UserAddr) -> bool {
        u != self.me() && self.blocked.iter().any(|b| b == u.server() || *b == u.to_string())
    }
    fn verified(&self, u: &UserAddr) -> bool {
        self.pins.get(u).is_some_and(|p| p.verified)
    }
    fn common(&self, u: &UserAddr) -> impl Iterator<Item = &ChannelInfo> {
        self.chans.values().filter_map(|c| c.info.as_ref()).filter(move |i| i.role_of(u).is_some())
    }
    /// Somebody this person has to do with: compared, accepted, or from the same server with a
    /// common channel. Pictures and files of everybody else wait until somebody taps them.
    pub(crate) fn is_contact(&self, u: &UserAddr) -> bool {
        u == self.me() || self.verified(u) || self.prefs.now.contacts.contains_key(u) || self.is_colleague(u)
    }
    fn is_colleague(&self, u: &UserAddr) -> bool {
        u.server() == self.me().server() && self.common(u).any(|i| i.visibility != Visibility::Public && i.kind == ChannelKind::Channel && i.members.iter().any(|m| m.user == *u && !m.guest))
    }
    /// Messages of these people are checked for typical tricks.
    pub(crate) fn is_new(&self, u: &UserAddr) -> bool {
        if u == self.me() || self.verified(u) || self.is_colleague(u) { return false }
        // Our own bots, for example the one that says hello.
        if u.server() == self.me().server() && self.common(u).any(|i| i.members.iter().any(|m| m.user == *u && m.bot)) { return false }
        u.server() != self.me().server() || self.prefs.now.contacts.get(u).is_none_or(|at| Utc::now() - *at < Duration::days(NEW_CONTACT_DAYS))
    }
    /// Somebody else who is known here under a name that looks the same.
    pub(crate) fn double(&self, u: &UserAddr, name: &str) -> Option<Hint> {
        if self.verified(u) { return None }
        let me = Member { user: self.me().clone(), display_name: self.user.display_name.clone(), role: Role::Member, bot: false, guest: false, avatar: None };
        let all: Vec<&Member> = self.chans.values().filter_map(|c| c.info.as_ref()).flat_map(|i| &i.members).chain([&me]).filter(|m| m.user != *u && (m.user == *self.me() || self.is_contact(&m.user))).collect();
        let hit = scam::same_name(name, all.iter().map(|m| m.display_name.as_str()))?;
        all.iter().find(|m| m.display_name == hit).map(|m| Hint::SameName { name: hit.to_owned(), user: m.user.clone() })
    }
    pub(crate) fn hints(&self, u: &UserAddr, name: &str, since: Option<DateTime<Utc>>) -> Vec<Hint> {
        let mut v = vec![];
        // The strongest sign first.
        v.extend(self.double(u, name));
        if !self.is_contact(u) { v.push(Hint::FirstContact) }
        if u.server() != self.me().server() { v.push(Hint::Elsewhere { server: u.server().to_owned() }) }
        if let Some(days) = since.map(|s| (Utc::now() - s).num_days().max(0)).filter(|d| *d < YOUNG_DAYS) { v.push(Hint::Young { days }) }
        v
    }
    pub(crate) fn request_views(&self) -> Vec<RequestView> {
        self.requests.iter().map(|r| RequestView {
            hints: self.hints(&r.by.user, &r.by.display_name, r.since),
            common: self.common(&r.by.user).map(|i| view::title(i, self.me())).collect(),
            request: r.clone(),
        }).collect()
    }
}

impl Client {
    pub async fn set_privacy(&self, c: &PrivacyChange) -> Result<()> {
        let p: Privacy = self.http.call(Method::PATCH, "/v1/me/privacy", c).await?;
        self.st.lock().await.privacy = p;
        Ok(())
    }
    /// `who`: an address, or the name of a server.
    pub async fn block(&self, who: &str, on: bool) -> Result<()> {
        self.http.call::<_, ()>(Method::PUT, "/v1/me/blocks", &json!({ "who": who, "blocked": on })).await?;
        let st = &mut *self.st.lock().await;
        st.blocked.retain(|b| b != who);
        if on { st.blocked.push(who.to_owned()); }
        // Their messages from before no longer count as contact.
        if on && let Ok(user) = who.parse() && st.prefs.now.contacts.contains_key(&user) { self.change_prefs_in(st, Change::Contact { user, at: None }).await?; }
        Ok(())
    }
    /// The conversation opens, or opens as soon as the other server answers (`false`).
    pub async fn accept_request(&self, id: ChannelId) -> Result<bool> {
        let by = self.st.lock().await.requests.iter().find(|r| r.channel == id).map(|r| r.by.user.clone());
        let r: Value = self.http.call(Method::POST, &format!("/v1/requests/{id}/accept"), &Value::Null).await?;
        let st = &mut *self.st.lock().await;
        st.requests.retain(|r| r.channel != id);
        if let Some(user) = by { self.change_prefs_in(st, Change::Contact { user, at: Some(Utc::now()) }).await?; }
        if r["waiting"].as_bool() == Some(true) { return Ok(false); }
        self.info(st, id).await?;
        self.catch_up(st, id).await?;
        Ok(true)
    }
    /// The sender hears nothing about it.
    pub async fn decline_request(&self, id: ChannelId) -> Result<()> {
        self.http.call::<_, ()>(Method::DELETE, &format!("/v1/requests/{id}"), &Value::Null).await?;
        self.st.lock().await.requests.retain(|r| r.channel != id);
        Ok(())
    }
    /// Somebody with this exact address, here or on a connected server.
    pub async fn look_up(&self, u: &UserAddr) -> Result<Profile> {
        self.http.get(&format!("/v1/users/{}", escape(&u.to_string()))).await
    }
    pub async fn note_seen(&self, id: uuid::Uuid) -> Result<()> {
        self.http.call::<_, ()>(Method::DELETE, &format!("/v1/me/notes/{id}"), &Value::Null).await?;
        self.st.lock().await.notes.retain(|n| n.id != id);
        Ok(())
    }
    pub async fn storage_facts(&self) -> Result<StorageFacts> {
        self.http.get("/v1/privacy").await
    }
}
