use crate::{Error, Result, prefs::{Change, Synced}, transcript::{Doubt, Seen, Turn}};
use chrono::{DateTime, Utc};
use relay_crypto::{Key, group::Device, identity::{Account, FINGERPRINT, fingerprint}, suite::Suite, vault};
use relay_proto::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// What survives a restart. Contains secrets; see [`crate::Storage`].
#[derive(Serialize, Deserialize)]
pub(crate) struct Saved {
    pub base: String,
    pub token: Option<String>,
    pub server: ServerInfo,
    pub user: UserInfo,
    account_key: B64,
    identity_key: B64,
    sealed_identity: B64,
    device: B64,
    keys: Vec<(ChannelId, u64, B64)>,
    /// Position up to which group changes were applied.
    pub crypto_seq: BTreeMap<ChannelId, i64>,
    pub pins: BTreeMap<UserAddr, Pin>,
    #[serde(default)]
    pub notified: Notified,
    #[serde(default)]
    pub restored: Option<String>,
    #[serde(default)]
    pub prefs: Synced,
    #[serde(default)]
    pub known: BTreeMap<ChannelId, Known>,
}

/// What this device remembers about an encrypted channel, whatever the server says later. It stays
/// when a channel disappears or the server comes back from a backup.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Known {
    pub level: SecurityLevel,
    pub hub: String,
    pub direct: bool,
    /// The newest state of the encryption group that was in order.
    #[serde(default)]
    pub epoch: u64,
    /// The state in which this device came in. It cannot judge what was before.
    #[serde(default)]
    pub since: u64,
    /// Who belongs in the group, with their identity keys: added by somebody who was in it.
    #[serde(default)]
    pub people: BTreeMap<UserAddr, B64>,
    /// When people were added or removed. Older invitations are used up.
    #[serde(default)]
    pub settled: BTreeMap<UserAddr, u64>,
    /// In the group, but nobody this device knows has added them. Nothing is sent while there are any.
    #[serde(default)]
    pub strangers: BTreeMap<UserAddr, B64>,
    /// Devices that were removed from the group.
    #[serde(default)]
    pub gone: BTreeSet<DeviceId>,
    /// The conversation up to the newest message, as running hashes.
    #[serde(default)]
    pub seen: Vec<Seen>,
    /// The first position that the running hashes cover.
    #[serde(default)]
    pub checked_from: Option<i64>,
    /// Number of the last message of this device that arrived.
    #[serde(default)]
    pub sent: u64,
    /// What does not fit together in this conversation.
    #[serde(default)]
    pub doubts: Vec<Doubt>,
    #[serde(default)]
    pub turned: Option<Turn>,
    /// Keys of this channel are not archived.
    #[serde(default)]
    pub keys_stay: bool,
}

/// A key for the messages of one epoch.
#[derive(Debug, Clone)]
pub(crate) struct Held {
    pub key: Key,
    /// From the group itself, from the archive of this account, or proved by a message that it
    /// opens. Anything else is only what some member claimed in a link.
    pub sure: bool,
}
/// How many unproved keys are tried for one epoch.
const CLAIMS: usize = 16;

/// What this device has already told its owner about.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Notified {
    /// Nothing is reported that was there before the first start.
    pub started: bool,
    pub channels: BTreeMap<ChannelId, (i64, DateTime<Utc>)>,
}

/// The identity key first seen for a person, or its fingerprint.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pin {
    pub key: B64,
    /// Compared in person or by phone.
    pub verified: bool,
    /// Keys from before this person started anew. They still prove who wrote older messages.
    #[serde(default)]
    pub old: Vec<B64>,
    /// When the current key took the place of an older one.
    #[serde(default)]
    pub since: Option<DateTime<Utc>>,
}
impl Pin {
    pub fn new(key: B64, verified: bool) -> Self {
        Self { key, verified, old: vec![], since: None }
    }
    pub fn is(&self, key: &B64) -> bool {
        same_key(&self.key, key)
    }
    /// Whether the person had this key once and then started anew. It never counts again: somebody
    /// else may have it.
    pub fn replaced(&self, key: &B64) -> bool {
        self.old.iter().any(|o| same_key(o, key))
    }
    /// Whether `key` counted at that time.
    pub fn was(&self, key: &B64, at: DateTime<Utc>) -> bool {
        self.replaced(key) && self.since.is_some_and(|s| at < s)
    }
    /// Another device of this person has met them, this one has not: only the fingerprint is known.
    pub fn is_short(&self) -> bool {
        self.key.0.len() == FINGERPRINT
    }
}
/// Compares keys of which one may only be a fingerprint.
pub(crate) fn same_key(a: &B64, b: &B64) -> bool {
    a == b || match (a.0.len(), b.0.len()) {
        (FINGERPRINT, FINGERPRINT) => false,
        (FINGERPRINT, _) => a.0 == fingerprint(&b.0),
        (_, FINGERPRINT) => b.0 == fingerprint(&a.0),
        _ => false,
    }
}

/// One event with everything known about it.
#[derive(Debug, Clone)]
pub struct Item {
    pub event: Event,
    pub content: Option<Content>,
    pub problem: Option<Problem>,
    /// What the sender knew. Missing in messages of older clients.
    pub log: Option<Log>,
    /// The device that wrote it, proved by its signature.
    pub device: Option<DeviceId>,
    /// Of an encrypted message, also after it was erased.
    pub digest: Option<relay_crypto::log::Hash>,
    /// At the marker of a deletion: who signed for it.
    pub deleted_by: Option<UserAddr>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Problem {
    /// No key for this message (yet).
    NoKey,
    /// Forged, damaged, or sent under somebody else's name.
    Forged,
    /// Correct, but signed with a different identity than before.
    IdentityChanged,
}

#[derive(Default)]
pub(crate) struct Chan {
    pub info: Option<ChannelInfo>,
    pub version: i64,
    pub read_seq: i64,
    pub items: BTreeMap<i64, Item>,
    /// Everything from here up to the newest item is loaded.
    pub from: i64,
    pub loaded: bool,
    /// Links to the epoch before. Any member can write one, so there may be wrong ones.
    pub links: BTreeMap<u64, Vec<B64>>,
    pub links_loaded: bool,
    /// Number of links, keys and unreadable epochs when the links were last followed.
    pub unrolled: (usize, usize, usize),
    /// Epochs whose link is in order, or for which this device added one.
    pub linked: BTreeSet<u64>,
    pub waiting: bool,
    /// The server says something else about the encryption than this device remembers.
    pub tampered: bool,
    /// The group on the server is damaged. It has to be set up anew.
    pub broken: bool,
    /// Messages that stay unreadable, for example from before this person joined.
    pub locked: usize,
    pub sending: Vec<(EventId, Content)>,
    pub notify: ChannelNotify,
    /// People who wrote here but are not in the list: it is shortened in large channels, and some
    /// have left. `None`: asked for, but unknown.
    pub people: BTreeMap<UserAddr, Option<Member>>,
}

pub(crate) struct State {
    pub base: String,
    pub token: Option<String>,
    pub server: ServerInfo,
    pub user: UserInfo,
    pub account: Account,
    sealed_identity: B64,
    pub device: Device,
    /// The first key of an epoch is the best one.
    pub keys: HashMap<ChannelId, BTreeMap<u64, Vec<Held>>>,
    pub known: BTreeMap<ChannelId, Known>,
    pub crypto_seq: BTreeMap<ChannelId, i64>,
    pub pins: BTreeMap<UserAddr, Pin>,
    pub chans: BTreeMap<ChannelId, Chan>,
    pub typing: Vec<Typing>,
    /// Keys not yet archived for the other devices.
    pub to_vault: Vec<VaultEntry>,
    pub my_devices: Vec<DeviceId>,
    pub notify: DefaultNotify,
    pub notified: Notified,
    /// Which backup the server was last restored from, if any. The outer `None`: not known yet.
    pub restored: Option<Option<String>>,
    pub prefs: Synced,
    pub privacy: Privacy,
    pub requests: Vec<ContactRequest>,
    pub blocked: Vec<String>,
    pub notes: Vec<SecurityNote>,
    /// When somebody lately did something in a channel that nobody sees.
    /// The last part of the key: changes of the group, which are more common than the rest.
    pub noise: HashMap<(ChannelId, UserAddr, bool), HashMap<EventId, DateTime<Utc>>>,
}
/// More than this from one person in five minutes, and their channel no longer wakes this device up.
const NOISE: usize = 10;
/// The same for changes of the group: each comes with every person who is added or removed.
const CHANGES: usize = 40;

impl State {
    pub fn new(base: String, token: Option<String>, server: ServerInfo, user: UserInfo, account: Account, device: Device) -> Self {
        let sealed_identity = account.sealed_identity();
        let mut pins = BTreeMap::new();
        pins.insert(account.user.clone(), Pin::new(account.identity.public.clone().into(), true));
        Self { base, token, server, user, account, sealed_identity, device, keys: HashMap::new(), known: BTreeMap::new(), crypto_seq: BTreeMap::new(), pins, chans: BTreeMap::new(), typing: vec![], to_vault: vec![], my_devices: vec![], notify: DefaultNotify::default(), notified: Notified::default(), restored: None, prefs: Synced::default(), privacy: Privacy::default(), requests: vec![], blocked: vec![], notes: vec![], noise: HashMap::new() }
    }
    pub fn export(&self) -> Result<Vec<u8>> {
        let s = Saved {
            base: self.base.clone(), token: self.token.clone(), server: self.server.clone(), user: self.user.clone(),
            account_key: self.account.key.as_bytes().as_slice().into(), identity_key: self.account.identity.public.clone().into(), sealed_identity: self.sealed_identity.clone(),
            device: self.device.export()?.as_slice().into(),
            // What is only claimed comes back with the links.
            keys: self.keys.iter().flat_map(|(c, m)| m.iter().flat_map(|(e, v)| v.iter().filter(|h| h.sure).map(|h| (*c, *e, h.key.as_bytes().as_slice().into())))).collect(),
            known: self.known.clone(),
            crypto_seq: self.crypto_seq.clone(), pins: self.pins.clone(), notified: self.notified.clone(), restored: self.restored.clone().flatten(), prefs: self.prefs.clone(),
        };
        serde_json::to_vec(&s).map_err(|e| Error::Storage(e.to_string()))
    }
    pub fn import(b: &[u8]) -> Result<Self> {
        let s: Saved = serde_json::from_slice(b).map_err(|e| Error::Storage(e.to_string()))?;
        let suite = Suite(s.server.crypto_profile);
        let account = Account::restore(s.user.user.clone(), suite, Key::from_slice(&s.account_key.0)?, &s.identity_key, &s.sealed_identity)?;
        let mut keys: HashMap<ChannelId, BTreeMap<u64, Vec<Held>>> = HashMap::new();
        for (c, e, k) in s.keys {
            keys.entry(c).or_default().entry(e).or_default().push(Held { key: Key::from_slice(&k.0)?, sure: true });
        }
        Ok(Self { base: s.base, token: s.token, server: s.server, user: s.user, account, sealed_identity: s.sealed_identity, device: Device::import(&s.device.0)?, keys, known: s.known, crypto_seq: s.crypto_seq, pins: s.pins, chans: BTreeMap::new(), typing: vec![], to_vault: vec![], my_devices: vec![], notify: DefaultNotify::default(), notified: s.notified, restored: Some(s.restored), prefs: s.prefs, privacy: Privacy::default(), requests: vec![], blocked: vec![], notes: vec![], noise: HashMap::new() })
    }

    /// After a theft: everything this person knows moves on to the new keys.
    pub fn take_over(&mut self, old: &State) {
        self.known = old.known.clone();
        // This is a new device. It has to be let in everywhere, and counts its messages from the start.
        for k in self.known.values_mut() { (k.seen, k.sent, k.turned) = (vec![], 0, None); }
        (self.notified, self.restored) = (old.notified.clone(), old.restored.clone());
        let me = self.me().clone();
        // The clock of this device may be behind the server's.
        let since = old.chans.values().filter_map(|c| c.items.values().next_back()).map(|i| i.event.at + chrono::Duration::seconds(1)).max().max(Some(Utc::now()));
        let mut before = old.pins.get(&me).map(|p| p.old.clone()).unwrap_or_default();
        before.push(old.account.identity.public.clone().into());
        self.pins.extend(old.pins.iter().filter(|(u, _)| **u != me).map(|(u, p)| (u.clone(), p.clone())));
        if let Some(p) = self.pins.get_mut(&me) { (p.old, p.since) = (before, since); }
        self.prefs.now = old.prefs.now.clone();
        self.prefs.waiting = vec![Change::Everything { prefs: Box::new(old.prefs.now.clone()) }];
        for (c, m) in &old.keys {
            for (e, v) in m {
                for h in v.iter().filter(|h| h.sure) { self.learn(*c, *e, h.key.clone(), false); }
            }
        }
    }

    pub fn me(&self) -> &UserAddr {
        &self.account.user
    }
    /// Counts what came from others and is not shown as a message.
    pub fn count_noise(&mut self, i: &Item) {
        let change = matches!(i.event.kind, EventKind::Commit | EventKind::EpochLink);
        let unseen = change || matches!(i.event.kind, EventKind::Message | EventKind::Encrypted) && !matches!(i.content, Some(Content::Text { .. }));
        if unseen && i.event.sender != *self.me() && Utc::now() - i.event.at < chrono::Duration::minutes(5) {
            self.noise.entry((i.event.channel, i.event.sender.clone(), change)).or_default().insert(i.event.id, i.event.at);
        }
    }
    /// Channels in which somebody makes devices wake up all the time.
    pub fn noisy(&mut self) -> Vec<ChannelId> {
        let now = Utc::now();
        self.noise.retain(|_, v| { v.retain(|_, at| now - *at < chrono::Duration::minutes(5)); !v.is_empty() });
        let mut v: Vec<ChannelId> = self.noise.iter().filter(|((_, _, change), v)| v.len() > if *change { CHANGES } else { NOISE }).map(|((c, _, _), _)| *c).collect();
        v.sort();
        v.dedup();
        v
    }
    fn held(&self, c: ChannelId, epoch: u64) -> &[Held] {
        self.keys.get(&c).and_then(|m| m.get(&epoch)).map_or(&[], Vec::as_slice)
    }
    pub fn reveal(&self, c: ChannelId, id: EventId, p: &EncryptedPayload) -> Option<Evidence> {
        self.held(c, p.epoch).iter().find_map(|h| relay_crypto::message::reveal(self.account.suite, &h.key, c, id, p).ok())
    }
    /// The key of an epoch, if this device is sure about it.
    pub fn key(&self, c: ChannelId, epoch: u64) -> Option<&Key> {
        self.held(c, epoch).iter().find(|h| h.sure).map(|h| &h.key)
    }
    /// Learns a key that certainly belongs to this epoch and archives it. `best`: it comes before
    /// all others.
    pub fn learn(&mut self, c: ChannelId, epoch: u64, k: Key, best: bool) {
        let v = self.keys.entry(c).or_default().entry(epoch).or_default();
        let at = v.iter().position(|h| h.key == k);
        if at.is_some_and(|i| v[i].sure && (i == 0 || !best)) { return }
        let was_sure = at.is_some_and(|i| v.remove(i).sure);
        let to = if best { 0 } else { v.iter().take_while(|h| h.sure).count() };
        v.insert(to, Held { key: k.clone(), sure: true });
        if !was_sure && !self.stays(c) { self.to_vault.push(vault::seal_epoch_key(&self.account.key, c, epoch, &k)); }
    }
    /// Whether the keys of a channel stay on the devices that were there.
    fn stays(&self, c: ChannelId) -> bool {
        self.known.get(&c).is_some_and(|k| k.keys_stay)
    }
    /// A key from the archive.
    pub fn recall(&mut self, c: ChannelId, epoch: u64, k: Key) {
        let v = self.keys.entry(c).or_default().entry(epoch).or_default();
        v.retain(|h| h.sure || h.key != k);
        if !v.iter().any(|h| h.key == k) {
            let to = v.iter().take_while(|h| h.sure).count();
            v.insert(to, Held { key: k, sure: true });
        }
    }

    /// How a channel is encrypted as far as this device knows. Keys prove that it is.
    pub fn encrypted(&self, c: ChannelId) -> Option<SecurityLevel> {
        let has_keys = || self.keys.get(&c).is_some_and(|m| m.values().flatten().any(|h| h.sure)) || self.device.epoch(c).is_some();
        self.known.get(&c).map(|k| k.level).or_else(|| self.prefs.now.channels.get(&c).map(|p| p.level)).or_else(|| has_keys().then_some(SecurityLevel::Protected))
    }
    /// Compares what the server says about a channel with what this device remembers, and keeps the
    /// safer of both. Returns whether the server contradicts.
    pub fn compare(&mut self, i: &mut ChannelInfo) -> bool {
        let before = self.encrypted(i.id);
        if before.is_none() && !i.level.is_e2ee() {
            // Direct conversations are never open.
            return i.kind == ChannelKind::Direct;
        }
        let level = before.map_or(i.level, |l| l.max(i.level));
        let direct = i.kind == ChannelKind::Direct;
        // What another device of this person knows counts as well.
        let p = self.prefs.now.channels.get(&i.id);
        let k = self.known.entry(i.id).or_insert_with(|| Known { level, hub: p.map_or_else(|| i.hub.clone(), |p| p.hub.clone()), direct: p.map_or(direct, |p| p.direct), epoch: 0, since: 0, people: BTreeMap::new(), settled: BTreeMap::new(), strangers: BTreeMap::new(), gone: BTreeSet::new(), seen: vec![], checked_from: None, sent: 0, doubts: vec![], turned: None, keys_stay: false });
        let differs = i.level < k.level || i.hub != k.hub || direct != k.direct;
        // Once chosen, this stays: a server must not get the keys into the archive later.
        k.keys_stay |= i.keys_stay || p.is_some_and(|p| p.keys_stay);
        i.keys_stay = k.keys_stay;
        k.level = level;
        (i.level, i.hub, i.kind) = (level, k.hub.clone(), if k.direct { ChannelKind::Direct } else { ChannelKind::Channel });
        differs
    }
    /// The first time after an update: who is in the group now is known.
    pub fn take_stock(&mut self, c: ChannelId) {
        if self.known.get(&c).is_none_or(|k| !k.people.is_empty() || !k.strangers.is_empty()) { return }
        let (Some(epoch), Ok(group)) = (self.device.epoch(c), self.device.members(c)) else { return };
        if let Some(k) = self.known.get_mut(&c) {
            (k.epoch, k.since) = (epoch, epoch);
            k.people = group.into_iter().map(|m| (m.user, m.identity_key)).collect();
        }
    }
    /// After this device joined a group: compares everybody in it with what it remembers.
    /// `by`: the device that described the group. It vouches for the others if it is known, unless
    /// the group is older than what this device has seen already.
    pub fn vet(&mut self, c: ChannelId, by: &DeviceCertificate) -> Result<()> {
        let (epoch, group) = (self.device.epoch(c).ok_or(Error::Waiting)?, self.device.members(c)?);
        let me = (self.account.user.clone(), B64::from(self.account.identity.public.clone()));
        let Some(k) = self.known.get_mut(&c) else { return Ok(()) };
        let first = k.people.is_empty();
        let inside: BTreeSet<DeviceId> = group.iter().map(|m| m.device).collect();
        let own = |m: &DeviceCertificate| m.user == me.0 && m.identity_key == me.1;
        let vouched = first || (epoch >= k.epoch && (own(by) || k.people.get(&by.user) == Some(&by.identity_key)));
        let (fine, strange): (Vec<_>, Vec<_>) = group.into_iter().partition(|m| own(m) || if m.user == me.0 { false } else { vouched || k.people.get(&m.user) == Some(&m.identity_key) });
        k.strangers = strange.into_iter().map(|m| (m.user, m.identity_key)).collect();
        let now: BTreeMap<UserAddr, B64> = fine.into_iter().map(|m| (m.user, m.identity_key)).collect();
        if first {
            k.since = epoch;
        } else if vouched {
            let changed: Vec<UserAddr> = now.keys().filter(|u| !k.people.contains_key(*u)).chain(k.people.keys().filter(|u| !now.contains_key(*u))).cloned().collect();
            k.settled.extend(changed.into_iter().map(|u| (u, epoch)));
        }
        if vouched {
            k.people = now.clone();
            // Devices that are in again although they were removed once: somebody let them in.
            k.gone.retain(|d| !inside.contains(d));
        }
        if k.strangers.is_empty() { k.epoch = epoch; }
        for (u, key) in &now { self.pin(u, key); }
        Ok(())
    }
    /// After a change of the group that `by` made: remembers who came and who left.
    pub fn settle(&mut self, c: ChannelId, before: &[DeviceCertificate], by: Option<&DeviceCertificate>) -> Result<()> {
        let Some(k) = self.known.get_mut(&c) else { return Ok(()) };
        let trusted = by.is_none_or(|b| k.strangers.get(&b.user) != Some(&b.identity_key));
        let Some(epoch) = self.device.epoch(c) else {
            // Removed by somebody who belongs in the group. Whoever lets this device in again
            // counts. In a group with strangers, the same could be a trick to make it forget.
            if k.strangers.is_empty() { k.people.clear(); }
            k.strangers.clear();
            return Ok(());
        };
        let group = self.device.members(c)?;
        let mut pins = vec![];
        for m in before.iter().filter(|m| !group.iter().any(|g| g.device == m.device)) {
            k.gone.insert(m.device);
            if !group.iter().any(|g| g.user == m.user) {
                k.people.remove(&m.user);
                k.strangers.remove(&m.user);
                k.settled.insert(m.user.clone(), epoch);
            } else if !group.iter().any(|g| g.user == m.user && g.identity_key == m.identity_key) {
                k.strangers.retain(|u, key| *u != m.user || *key != m.identity_key);
            }
        }
        for m in group.iter().filter(|g| !before.iter().any(|m| g.device == m.device)) {
            k.gone.remove(&m.device);
            if k.people.get(&m.user) == Some(&m.identity_key) || k.strangers.get(&m.user) == Some(&m.identity_key) { continue }
            if trusted {
                k.people.insert(m.user.clone(), m.identity_key.clone());
                k.settled.insert(m.user.clone(), epoch);
                pins.push((m.user.clone(), m.identity_key.clone()));
            } else {
                k.strangers.insert(m.user.clone(), m.identity_key.clone());
            }
        }
        if k.strangers.is_empty() { k.epoch = epoch; }
        for (u, key) in pins { self.pin(&u, &key); }
        Ok(())
    }
    /// Nobody unknown is in the group, so its key may be passed on.
    pub fn sound(&self, c: ChannelId) -> bool {
        self.known.get(&c).is_none_or(|k| k.strangers.is_empty())
    }
    /// People in the group whose key is not the one this device knows for them.
    pub fn changed(&self, c: ChannelId) -> Vec<UserAddr> {
        let mut v: Vec<UserAddr> = self.device.members(c).unwrap_or_default().into_iter()
            .filter(|m| self.pins.get(&m.user).is_some_and(|p| !p.is(&m.identity_key) && !p.replaced(&m.identity_key))).map(|m| m.user).collect();
        v.sort();
        v.dedup();
        v
    }
    /// Whether the server says the same about a channel as this device remembers.
    pub fn same_level(&self, c: ChannelId) -> Result<()> {
        if self.chans.get(&c).is_some_and(|c| c.tampered) {
            return Err(Error::Invalid("level_changed", "the server tried to change the security level of a channel"));
        }
        Ok(())
    }
    /// Whether something may be written in an encrypted channel now.
    pub fn may_send(&self, c: ChannelId) -> Result<()> {
        self.same_level(c)?;
        if !self.sound(c) {
            return Err(Error::Invalid("strangers", "somebody is in the encryption group whom nobody you know has added"));
        }
        self.changed(c).first().map_or(Ok(()), |u| Err(Error::IdentityChanged(u.to_string())))
    }
    /// Whom members asked to add once they have a device. An invitation counts only if it came
    /// encrypted from somebody who may add people, and if it is not used up.
    pub fn invited(&self, c: ChannelId) -> BTreeSet<UserAddr> {
        let mut out = BTreeSet::new();
        let (Some(ch), Some(k)) = (self.chans.get(&c), self.known.get(&c)) else { return out };
        let Some(info) = &ch.info else { return out };
        for i in ch.items.values() {
            match (&i.content, i.event.kind) {
                (Some(Content::Invite { user }), EventKind::Encrypted) if i.problem.is_none() => {
                    let by = &i.event.sender;
                    let epoch = i.event.payload["epoch"].as_u64().unwrap_or(0);
                    let may = k.direct || policy::allowed(info, ServerRole::Member, info.role_of(by), policy::Action::AddMember);
                    if may && k.people.contains_key(by) && epoch >= k.since && epoch >= k.settled.get(user).copied().unwrap_or(0) { out.insert(user.clone()); }
                }
                (_, EventKind::Membership) => if let Ok(MembershipPayload::Removed { user }) = serde_json::from_value(i.event.payload.clone()) { out.remove(&user); },
                _ => {}
            }
        }
        out
    }

    /// The server went back in time, or says so. Joins the groups anew. What this device knows about
    /// channels and people stays, and so does every key: a server that lies gains nothing by it.
    pub fn go_back(&mut self, channels: &[ChannelState]) -> Result<()> {
        for id in self.chans.keys().chain(self.keys.keys()).chain(self.crypto_seq.keys()).copied().collect::<BTreeSet<_>>() {
            self.take_stock(id);
            self.device.forget(id)?;
        }
        self.chans.clear();
        self.crypto_seq.clear();
        // Later messages get numbers again that this device has seen already.
        for k in self.known.values_mut() { (k.seen, k.sent, k.turned) = (vec![], 0, None); }
        self.notified = Notified::default();
        // The same for settings: this device brings back what it knows.
        if self.prefs.version.take().is_some() {
            self.prefs.waiting = vec![Change::Everything { prefs: Box::new(self.prefs.now.clone()) }];
        }
        // The archive on the server may lack keys, too. Those of later epochs belong to what the
        // server has lost; the same numbers will get new keys.
        let last: HashMap<ChannelId, u64> = channels.iter().filter_map(|c| Some((c.id, c.restored_epoch?))).collect();
        self.to_vault = self.keys.iter().flat_map(|(c, m)| m.iter().filter(|(e, _)| !self.stays(*c) && last.get(c).is_some_and(|l| *e <= l)).filter_map(|(e, _)| Some(vault::seal_epoch_key(&self.account.key, *c, *e, self.key(*c, *e)?)))).collect();
        Ok(())
    }
    /// Remembers the key of the current epoch. Not while somebody unknown has it, too.
    pub fn learn_current(&mut self, c: ChannelId) -> Result<()> {
        if let Some(e) = self.device.epoch(c) {
            let k = self.device.epoch_key(c)?;
            if self.sound(c) { self.learn(c, e, k, true) } else { self.claim(c, e, k) }
        }
        Ok(())
    }
    /// A key that may or may not be right. It gets tried.
    fn claim(&mut self, c: ChannelId, epoch: u64, k: Key) {
        let v = self.keys.entry(c).or_default().entry(epoch).or_default();
        if !v.iter().any(|h| h.key == k) && v.iter().filter(|h| !h.sure).count() < CLAIMS { v.push(Held { key: k, sure: false }); }
    }
    /// Epochs with messages that do not open. Their key may be missing or wrong, wherever it came from.
    pub fn doubts(&self, c: ChannelId) -> BTreeSet<u64> {
        let Some(ch) = self.chans.get(&c) else { return BTreeSet::new() };
        ch.items.values().filter(|i| i.event.kind == EventKind::Encrypted && i.content.is_none()).filter_map(|i| i.event.payload["epoch"].as_u64()).collect()
    }
    /// Follows the links from newer to older epochs. What they say is tried, but not believed: a
    /// wrong link must not push out the right key.
    pub fn unroll(&mut self, c: ChannelId) {
        let count = |s: &Self| s.keys.get(&c).map_or(0, |m| m.values().map(Vec::len).sum::<usize>());
        let Some(ch) = self.chans.get(&c) else { return };
        let doubt = self.doubts(c);
        let state = (ch.links.values().map(Vec::len).sum(), count(self), doubt.len());
        if ch.unrolled == state { return }
        let links: Vec<(u64, Vec<B64>)> = ch.links.iter().rev().map(|(e, v)| (*e, v.clone())).collect();
        for (e, list) in links {
            let Some(prev) = e.checked_sub(1) else { continue };
            if self.key(c, prev).is_some() && !doubt.contains(&prev) { continue }
            let keys: Vec<Key> = self.held(c, e).iter().map(|h| h.key.clone()).collect();
            for (k, sealed) in keys.iter().flat_map(|k| list.iter().map(move |s| (k, s))) {
                if let Ok(p) = relay_crypto::message::open_link(c, k, &EpochLinkPayload { epoch: e, sealed: sealed.clone() }) { self.claim(c, prev, p); }
            }
        }
        let n = count(self);
        if let Some(ch) = self.chans.get_mut(&c) { ch.unrolled = (state.0, n, state.2); }
    }
    pub fn add_link(&mut self, c: ChannelId, l: EpochLinkPayload) {
        let v = self.chans.entry(c).or_default().links.entry(l.epoch).or_default();
        if v.len() < CLAIMS && !v.contains(&l.sealed) { v.push(l.sealed); }
    }
    /// Epochs that no right link leads back from, although this device has both keys.
    pub fn missing_links(&mut self, c: ChannelId) -> Vec<(u64, B64)> {
        let (Some(keys), Some(ch)) = (self.keys.get(&c), self.chans.get(&c)) else { return vec![] };
        let (mut fine, mut out) = (vec![], vec![]);
        for e in keys.keys().filter(|e| !ch.linked.contains(e)) {
            let Some((k, prev)) = self.key(c, *e).zip(e.checked_sub(1).and_then(|p| self.key(c, p))) else { continue };
            let right = |s: &B64| relay_crypto::message::open_link(c, k, &EpochLinkPayload { epoch: *e, sealed: s.clone() }).is_ok_and(|p| p == *prev);
            if ch.links.get(e).is_some_and(|v| v.iter().any(right)) { fine.push(*e) } else { out.push((*e, relay_crypto::message::seal_link(c, *e, k, prev))) }
        }
        if let Some(ch) = self.chans.get_mut(&c) { ch.linked.extend(fine); }
        out
    }

    /// Trust on first use: the first key seen for a person counts from then on.
    pub fn pin(&mut self, user: &UserAddr, key: &B64) -> bool {
        let p = self.pins.entry(user.clone()).or_insert_with(|| Pin::new(key.clone(), false));
        let same = p.is(key);
        if same && p.is_short() { p.key = key.clone(); }
        same
    }

    /// Reads an event as far as the available keys allow.
    pub fn read(&mut self, e: Event) -> Item {
        use relay_crypto::message::Opened;
        let mut i = Item { digest: None, event: e, content: None, problem: None, log: None, device: None, deleted_by: None };
        let e = &i.event;
        let (mut content, mut problem) = (None, None);
        match e.kind {
            // In an encrypted channel, nobody but the server can have written something readable.
            EventKind::Message if self.encrypted(e.channel).is_some() => problem = Some(Problem::Forged),
            // The own server found out that another one has made it up.
            EventKind::Message if e.payload["type"] == "forged" => problem = Some(Problem::Forged),
            EventKind::Message => content = serde_json::from_value(e.payload.clone()).ok(),
            EventKind::Encrypted => {
                let p = serde_json::from_value::<EncryptedPayload>(e.payload.clone()).ok();
                i.digest = p.as_ref().map(|p| relay_crypto::log::digest(p.epoch, &p.ciphertext.0));
                let keys: Vec<Key> = p.as_ref().map(|p| self.held(e.channel, p.epoch).iter().map(|h| h.key.clone()).collect()).unwrap_or_default();
                let opened = p.as_ref().and_then(|p| keys.iter().find_map(|k| relay_crypto::message::open_content(self.account.suite, k, e.channel, e.id, p).ok().map(|o| (p.epoch, k.clone(), o))));
                match (p, opened) {
                    (Some(_), Some((epoch, k, Opened { content: c, log, by: cert }))) => match () {
                        // The server need not say which device it was. What it says must be right.
                        () if cert.user == e.sender && e.device.is_none_or(|d| d == cert.device) => {
                            // A signed message proves the key that opens it. Keys this device was sure
                            // about before still come first: a member could write with a wrong one.
                            self.learn(e.channel, epoch, k, false);
                            if !self.pin(&cert.user, &cert.identity_key) && !self.pins[&cert.user].was(&cert.identity_key, e.at) {
                                problem = Some(Problem::IdentityChanged);
                            }
                            (i.log, i.device) = (log, Some(cert.device));
                            content = Some(c);
                        }
                        () => problem = Some(Problem::Forged),
                    },
                    (Some(p), None) if self.key(e.channel, p.epoch).is_none() => problem = Some(Problem::NoKey),
                    (Some(_), None) => problem = Some(Problem::Forged),
                    (None, _) => problem = Some(Problem::Forged),
                }
            }
            EventKind::Deleted if self.encrypted(e.channel).is_some() => {
                i.digest = e.payload.get("digest").and_then(|d| serde_json::from_value::<B64>(d.clone()).ok()).and_then(|d| d.0.try_into().ok());
                let target = e.payload.get("target").and_then(|t| serde_json::from_value::<EventId>(t.clone()).ok());
                if let Some((t, p)) = target.zip(e.payload.get("proof").and_then(|p| serde_json::from_value::<EncryptedPayload>(p.clone()).ok())) {
                    let opened = self.held(e.channel, p.epoch).iter().find_map(|h| relay_crypto::message::open_deletion(self.account.suite, &h.key, e.channel, t, &p).ok());
                    match opened {
                        Some((_, cert)) if cert.user == e.sender && self.pins.get(&cert.user).is_none_or(|k| k.is(&cert.identity_key) || k.was(&cert.identity_key, e.at)) => i.deleted_by = Some(cert.user),
                        Some(_) => {}
                        None if self.key(e.channel, p.epoch).is_none() => problem = Some(Problem::NoKey),
                        None => {}
                    }
                }
            }
            _ => {}
        }
        (i.content, i.problem) = (content, problem);
        i
    }
    /// Tries again to read what could not be read before, or came with an unknown key. A message that
    /// looked forged may only have met a wrong key.
    pub fn retry_locked(&mut self, c: ChannelId) {
        let Some(ch) = self.chans.get(&c) else { return };
        let locked: Vec<Event> = ch.items.values().filter(|i| i.problem.is_some() && matches!(i.event.kind, EventKind::Encrypted | EventKind::Deleted)).map(|i| i.event.clone()).collect();
        for e in locked {
            let i = self.read(e);
            self.insert(i);
        }
    }
    pub fn insert(&mut self, i: Item) {
        let ch = self.chans.entry(i.event.channel).or_default();
        ch.sending.retain(|(id, _)| *id != i.event.id);
        ch.items.insert(i.event.seq, i);
    }
}
