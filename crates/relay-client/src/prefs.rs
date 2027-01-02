//! Personal settings that follow somebody to all their devices.
//!
//! The server keeps them sealed with the account key and only sees a version number. Every change
//! is a small step such as "make this a favourite", not a new copy of everything. So a device that
//! was offline adds its steps to whatever the others did meanwhile, and nothing gets lost.

use crate::{Client, Error, Result, state::{Pin, State, same_key}};
use chrono::{DateTime, Utc};
use relay_crypto::{Key, identity::fingerprint, primitives};
use relay_proto::*;
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashSet};

const MAX_CATEGORIES: usize = 50;
/// More than anybody has groups. Teams that are gone leave their entry behind.
const MAX_FOLDED: usize = 200;
/// The server takes settings of 700 KiB, older ones of 512 KiB.
const MAX_CHANNELS: usize = 1500;
const MAX_CONTACTS: usize = 2000;
const MAX_MET: usize = 2000;
/// Each try that fails means that another device got through.
const TRIES: usize = 20;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub favourites: Vec<ChannelId>,
    /// In the order the person wants. A conversation is in one category at most.
    pub categories: Vec<Category>,
    /// Out of sight for this person only. A private conversation comes back when somebody writes.
    pub archived: Vec<ChannelId>,
    /// `auto`, `light` or `dark`.
    pub theme: Option<String>,
    pub language: Option<String>,
    /// How many unread conversations are listed at the top; 0 for none.
    pub newest: Option<u8>,
    /// Groups of the list that show only their heading: `newest`, `favourites`, `channels`,
    /// `direct`, or the id of a category or team.
    pub folded: Vec<String>,
    /// People whose safety number was compared, with the key it was compared for.
    pub verified: BTreeMap<UserAddr, B64>,
    /// What encrypted conversations were like when a device of this person first saw them. So a
    /// server cannot tell something else to the next device.
    pub channels: BTreeMap<ChannelId, Promise>,
    /// Take place, time and device out of files before they are sent. On unless it is `false`.
    pub strip: Option<bool>,
    /// When pictures and videos load by themselves: `always`, `wifi`, `tap` or `contacts`.
    pub media: Option<String>,
    /// The server may search open channels. Otherwise this device does it. On unless it is `false`.
    pub server_search: Option<bool>,
    /// People whose request was accepted or to whom this person has written first, and when.
    pub contacts: BTreeMap<UserAddr, DateTime<Utc>>,
    /// Whom the devices of this person have met, with the key they had. So a new device notices when
    /// the server shows it another one.
    pub met: BTreeMap<UserAddr, Met>,
    /// Whatever a newer version of Relay keeps here stays untouched.
    #[serde(flatten)]
    other: Map<String, Value>,
}
/// A known identity key. Only fingerprints, because the keys themselves are long.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Met {
    pub key: B64,
    /// Keys that the person has replaced. They never count again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub old: Vec<B64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<DateTime<Utc>>,
}
impl Met {
    fn of(p: &Pin) -> Self {
        let short = |k: &B64| B64(if k.0.len() == relay_crypto::identity::FINGERPRINT { k.0.clone() } else { fingerprint(&k.0).to_vec() });
        Self { key: short(&p.key), old: p.old.iter().map(short).collect(), since: p.since }
    }
    /// Adds what another device knows. Of two different keys, the one that replaced the other counts,
    /// otherwise the one that was known first.
    fn add(&mut self, o: &Met) {
        if self.key != o.key && o.old.contains(&self.key) { self.key = o.key.clone(); }
        for k in &o.old { if *k != self.key && !self.old.contains(k) { self.old.push(k.clone()); } }
        self.since = self.since.max(o.since);
    }
}
/// What never changes about an encrypted conversation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Promise {
    pub level: SecurityLevel,
    pub hub: String,
    pub direct: bool,
    #[serde(default)]
    pub keys_stay: bool,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Category {
    pub id: CategoryId,
    pub name: String,
    #[serde(default)]
    pub channels: Vec<ChannelId>,
}

/// One step. Doing it twice has the same result as doing it once.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Change {
    Favourite { channel: ChannelId, on: bool },
    Archive { channel: ChannelId, on: bool },
    /// Creates the category, or gives it another name.
    Category { id: CategoryId, name: String },
    RemoveCategory { id: CategoryId },
    /// Moves a category to this position.
    MoveCategory { id: CategoryId, to: usize },
    /// Puts a conversation into a category, or back to where it came from.
    Sort { channel: ChannelId, category: Option<CategoryId> },
    Theme { theme: String },
    Language { language: String },
    Newest { count: u8 },
    Fold { group: String, on: bool },
    Verified { user: UserAddr, key: B64, on: bool },
    Channel { channel: ChannelId, is: Promise },
    Met { people: BTreeMap<UserAddr, Met> },
    Strip { on: bool },
    Media { when: String },
    ServerSearch { on: bool },
    /// `None`: no longer.
    Contact { user: UserAddr, at: Option<DateTime<Utc>> },
    /// After the server lost newer settings with an old backup.
    Everything { prefs: Box<Prefs> },
}

fn put<T: PartialEq + Clone>(list: &mut Vec<T>, c: &T, on: bool) {
    list.retain(|x| x != c || on);
    if on && !list.contains(c) { list.push(c.clone()); }
}

impl Prefs {
    pub fn apply(&mut self, c: &Change) {
        match c {
            Change::Favourite { channel, on } => put(&mut self.favourites, channel, *on),
            Change::Archive { channel, on } => put(&mut self.archived, channel, *on),
            Change::Category { id, name } => {
                if let Some(c) = self.categories.iter_mut().find(|c| c.id == *id) {
                    c.name = name.clone();
                } else if self.categories.len() < MAX_CATEGORIES {
                    self.categories.push(Category { id: *id, name: name.clone(), channels: vec![] });
                }
            }
            Change::RemoveCategory { id } => {
                self.categories.retain(|c| c.id != *id);
                put(&mut self.folded, &id.to_string(), false);
            }
            Change::MoveCategory { id, to } => if let Some(at) = self.categories.iter().position(|c| c.id == *id) {
                let c = self.categories.remove(at);
                self.categories.insert((*to).min(self.categories.len()), c);
            },
            Change::Sort { channel, category } => {
                // The category may be gone, removed on another device.
                if category.is_some_and(|id| !self.categories.iter().any(|c| c.id == id)) { return; }
                for c in &mut self.categories {
                    if Some(c.id) != *category { c.channels.retain(|x| x != channel) } else if !c.channels.contains(channel) { c.channels.push(*channel) }
                }
            }
            Change::Theme { theme } => self.theme = Some(theme.clone()),
            Change::Language { language } => self.language = Some(language.clone()),
            Change::Newest { count } => self.newest = Some(*count),
            Change::Fold { group, on } => {
                put(&mut self.folded, group, *on);
                let old = self.folded.len().saturating_sub(MAX_FOLDED);
                self.folded.drain(..old);
            }
            Change::Verified { user, key, on } => if *on { self.verified.insert(user.clone(), key.clone()); } else { self.verified.remove(user); },
            // Of two different ones the safer counts.
            Change::Channel { channel, is } => if let Some(p) = self.channels.get_mut(channel) {
                (p.level, p.keys_stay) = (p.level.max(is.level), p.keys_stay || is.keys_stay);
            } else if self.channels.len() < MAX_CHANNELS { self.channels.insert(*channel, is.clone()); },
            Change::Met { people } => for (u, m) in people {
                if let Some(old) = self.met.get_mut(u) { old.add(m) } else if self.met.len() < MAX_MET { self.met.insert(u.clone(), m.clone()); }
            },
            Change::Strip { on } => self.strip = Some(*on),
            Change::Media { when } => self.media = Some(when.clone()),
            Change::ServerSearch { on } => self.server_search = Some(*on),
            Change::Contact { user, at: None } => { self.contacts.remove(user); }
            Change::Contact { user, at: Some(at) } => {
                let first = self.contacts.get(user).copied().unwrap_or(*at).min(*at);
                self.contacts.insert(user.clone(), first);
                // The oldest have been known for so long that they will be met again.
                while self.contacts.len() > MAX_CONTACTS && let Some(u) = self.contacts.iter().min_by_key(|(_, at)| **at).map(|(u, _)| u.clone()) { self.contacts.remove(&u); }
            }
            Change::Everything { prefs } => *self = (**prefs).clone(),
        }
    }
    pub fn category_of(&self, c: ChannelId) -> Option<CategoryId> {
        self.categories.iter().find(|x| x.channels.contains(&c)).map(|x| x.id)
    }
}

/// The version is part of the seal, so the server cannot pass off old settings as new ones.
fn seal(key: &Key, user: &UserAddr, version: i64, p: &Prefs) -> Result<B64> {
    let b = serde_json::to_vec(p).map_err(|e| Error::Storage(e.to_string()))?;
    Ok(primitives::seal(key, &[b"preferences", user.to_string().as_bytes(), &version.to_be_bytes()], &b).into())
}
fn open(key: &Key, user: &UserAddr, s: &SealedPreferences) -> Result<Prefs> {
    let Some(sealed) = &s.sealed else { return Ok(Prefs::default()) };
    let b = primitives::open(key, &[b"preferences", user.to_string().as_bytes(), &s.version.to_be_bytes()], &sealed.0)?;
    serde_json::from_slice(&b).map_err(|_| Error::Invalid("preferences", "the settings of this account are damaged"))
}

/// Settings as this device knows them.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Synced {
    /// Of the server; `None` before the first contact.
    pub version: Option<i64>,
    /// With all of `waiting` applied.
    pub now: Prefs,
    /// Steps the server does not have yet.
    pub waiting: Vec<Change>,
}

impl State {
    fn take_prefs(&mut self, version: i64, mut p: Prefs) {
        if self.prefs.version.is_none() {
            // What was compared before settings were synced counts as well.
            let me = self.me().clone();
            let old = self.pins.iter().filter(|(u, x)| **u != me && x.verified).map(|(u, x)| Change::Verified { user: u.clone(), key: x.key.clone(), on: true });
            self.prefs.waiting.extend(old.collect::<Vec<_>>());
        }
        for c in &self.prefs.waiting { p.apply(c); }
        self.prefs.version = Some(version);
        self.prefs.now = p;
        self.meet_all();
        self.show_verified();
    }
    /// Tells the other devices of this person what this one knows about encrypted conversations.
    fn promise(&mut self) {
        for (id, k) in self.known.iter().filter(|(_, k)| k.level.is_e2ee()) {
            let c = Change::Channel { channel: *id, is: Promise { level: k.level, hub: k.hub.clone(), direct: k.direct, keys_stay: k.keys_stay } };
            let before = self.prefs.now.channels.get(id).cloned();
            self.prefs.now.apply(&c);
            if self.prefs.now.channels.get(id) != before.as_ref() { self.prefs.waiting.push(c); }
        }
        // The same for the keys of people, and for the own ones that were replaced.
        let me = self.me().clone();
        let mut met = BTreeMap::new();
        for (u, p) in self.pins.iter().filter(|(u, p)| **u != me || !p.old.is_empty()) {
            let (m, have) = (Met::of(p), self.prefs.now.met.get(u));
            let mut with = have.cloned();
            match &mut with { Some(w) => w.add(&m), None if self.prefs.now.met.len() + met.len() < MAX_MET => with = Some(m.clone()), None => {} }
            if with.as_ref() != have { met.insert(u.clone(), m); }
        }
        if !met.is_empty() {
            let c = Change::Met { people: met };
            self.prefs.now.apply(&c);
            self.prefs.waiting.push(c);
        }
    }
    /// Takes over what other devices of this person know about the keys of people.
    fn meet_all(&mut self) {
        let me = self.me().clone();
        for (u, m) in &self.prefs.now.met {
            let p = self.pins.entry(u.clone()).or_insert_with(|| Pin { key: m.key.clone(), verified: false, old: vec![], since: None });
            if !p.is(&m.key) && *u != me {
                // Accepted here, and the others do not know it yet.
                if p.replaced(&m.key) || p.verified { continue }
                // Replaced on another device. Or the server showed different keys to two devices: then
                // the one that was known first counts, and this device warns.
                if m.old.iter().any(|o| p.is(o)) { p.old.push(p.key.clone()); }
                p.key = m.key.clone();
            }
            for o in &m.old { if !p.replaced(o) && !p.is(o) { p.old.push(o.clone()); } }
            p.since = p.since.max(m.since);
        }
    }
    /// Carries the marks over to the keys this device knows. A mark only counts for the key that
    /// was compared.
    fn show_verified(&mut self) {
        let me = self.me().clone();
        for (u, key) in &self.prefs.now.verified {
            self.pins.entry(u.clone()).or_insert_with(|| Pin::new(key.clone(), true));
        }
        for (u, p) in self.pins.iter_mut().filter(|(u, _)| **u != me) {
            let marked = self.prefs.now.verified.get(u);
            p.verified = marked.is_some_and(|k| same_key(k, &p.key));
            if p.verified && p.is_short() && let Some(k) = marked { p.key = k.clone(); }
        }
    }
}

impl Client {
    /// Changes personal settings on all devices. Without a connection, this device follows at once
    /// and the others later.
    pub async fn change_prefs(&self, c: Change) -> Result<()> {
        let c = checked(c)?;
        let st = &mut *self.st.lock().await;
        self.change_prefs_in(st, c).await
    }
    pub(crate) async fn change_prefs_in(&self, st: &mut State, c: Change) -> Result<()> {
        st.prefs.now.apply(&c);
        st.prefs.waiting.push(c);
        st.show_verified();
        let r = self.send_prefs(st).await;
        self.save(st).await?;
        match r { Err(Error::Offline(_)) => Ok(()), r => r }
    }
    /// Fetches settings if another device changed them, and sends what is waiting here.
    pub(crate) async fn sync_prefs(&self, st: &mut State, version: i64) -> Result<()> {
        if st.prefs.version != Some(version) { self.load_prefs(st).await?; }
        self.send_prefs(st).await
    }
    pub(crate) async fn send_promises(&self, st: &mut State) -> Result<()> {
        st.promise();
        self.send_prefs(st).await
    }
    async fn load_prefs(&self, st: &mut State) -> Result<()> {
        let s: SealedPreferences = self.http.get("/v1/me/preferences").await?;
        if st.prefs.version.is_some_and(|v| s.version < v) {
            return Err(Error::Invalid("preferences", "the server sent old settings"));
        }
        let p = open(&st.account.key, st.me(), &s)?;
        st.take_prefs(s.version, p);
        Ok(())
    }
    async fn send_prefs(&self, st: &mut State) -> Result<()> {
        for _ in 0..TRIES {
            if st.prefs.waiting.is_empty() { return Ok(()); }
            let Some(base) = st.prefs.version else { self.load_prefs(st).await?; continue };
            let sealed = seal(&st.account.key, st.me(), base + 1, &st.prefs.now)?;
            match self.http.call::<_, ()>(Method::PUT, "/v1/me/preferences", &SealedPreferences { version: base + 1, sealed: Some(sealed) }).await {
                Ok(()) => {
                    st.prefs.version = Some(base + 1);
                    let language = st.prefs.waiting.iter().rev().find_map(|c| if let Change::Language { language } = c { Some(language.clone()) } else { None });
                    st.prefs.waiting.clear();
                    // The server cannot open the settings, but writes e-mails and answers of its bot.
                    if let Some(l) = language { let _ = self.http.call::<_, ()>(Method::PATCH, "/v1/me", &serde_json::json!({ "language": l })).await; }
                    return Ok(());
                }
                // Another device was faster: add our steps to its version.
                Err(e) if e.is(ErrorCode::Conflict) => self.load_prefs(st).await?,
                Err(e) => return Err(e),
            }
        }
        Err(Error::Offline("other devices change settings at the same time".into()))
    }
}

fn checked(c: Change) -> Result<Change> {
    Ok(match c {
        Change::Category { id, name } => {
            let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
            if name.is_empty() || name.chars().count() > 60 { return Err(Error::Invalid("category_name", "a category needs a name of at most 60 characters")); }
            Change::Category { id, name }
        }
        Change::Theme { theme } if !["auto", "light", "dark"].contains(&theme.as_str()) => return Err(Error::Invalid("theme", "unknown theme")),
        Change::Media { when } if !["always", "wifi", "tap", "contacts"].contains(&when.as_str()) => return Err(Error::Invalid("media", "unknown choice")),
        Change::Fold { group, .. } if group.is_empty() || group.len() > 64 => return Err(Error::Invalid("group", "unknown group")),
        c => c,
    })
}

/// The conversations with the newest unread messages, latest first. Those somebody has muted only
/// count if they are mentioned there.
pub fn newest(channels: &[crate::view::ChannelView], prefs: &Prefs) -> Vec<ChannelId> {
    let mut v: Vec<_> = channels.iter().filter(|c| c.unread > 0 && !c.archived && (c.mentions > 0 || c.notify.app != Some(Notify::Off))).filter_map(|c| Some((c.news_at?, c.id))).collect();
    v.sort();
    let mut seen = HashSet::new();
    v.into_iter().rev().map(|(_, id)| id).filter(|id| seen.insert(*id)).take(prefs.newest.unwrap_or(5) as usize).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_of_two_devices_add_up() {
        let (a, b, c) = (ChannelId::new(), ChannelId::new(), ChannelId::new());
        let (work, home) = (CategoryId::new(), CategoryId::new());
        let mut p = Prefs::default();
        for s in [
            Change::Favourite { channel: a, on: true }, Change::Favourite { channel: a, on: true }, Change::Favourite { channel: b, on: true }, Change::Favourite { channel: a, on: false },
            Change::Category { id: work, name: "Work".into() }, Change::Category { id: home, name: "Home".into() }, Change::Category { id: work, name: "Office".into() },
            Change::Sort { channel: c, category: Some(work) }, Change::Sort { channel: c, category: Some(home) }, Change::Sort { channel: c, category: Some(CategoryId::new()) },
            Change::MoveCategory { id: home, to: 0 },
        ] { p.apply(&s); }
        assert_eq!(p.favourites, [b]);
        assert_eq!(p.categories.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Home", "Office"]);
        assert_eq!(p.category_of(c), Some(home), "one category at a time, and an unknown one changes nothing");
        for (group, on) in [("channels".to_owned(), true), (home.to_string(), true), ("channels".to_owned(), true), ("direct".to_owned(), true), ("direct".to_owned(), false)] { p.apply(&Change::Fold { group, on }); }
        assert_eq!(p.folded, ["channels".to_owned(), home.to_string()]);
        p.apply(&Change::RemoveCategory { id: home });
        assert_eq!(p.category_of(c), None);
        assert_eq!(p.folded, ["channels"], "nothing stays of a category that is gone");
        for i in 0..MAX_FOLDED { p.apply(&Change::Fold { group: format!("team {i}"), on: true }); }
        assert_eq!((p.folded.len(), p.folded[0].as_str()), (MAX_FOLDED, "team 0"), "the oldest makes room");
    }

    #[test]
    fn sealed_settings_cannot_be_replayed_or_read_by_others() {
        let (k, u) = (Key::generate(), "@anna:a.org".parse().unwrap());
        let p = Prefs { theme: Some("dark".into()), other: Map::from_iter([("later".into(), Value::Bool(true))]), ..Default::default() };
        let sealed = Some(seal(&k, &u, 3, &p).unwrap());
        assert_eq!(open(&k, &u, &SealedPreferences { version: 3, sealed: sealed.clone() }).unwrap(), p, "also what this version does not know");
        assert!(open(&k, &u, &SealedPreferences { version: 4, sealed: sealed.clone() }).is_err(), "an old version sold as a new one");
        assert!(open(&Key::generate(), &u, &SealedPreferences { version: 3, sealed }).is_err());
    }
}
