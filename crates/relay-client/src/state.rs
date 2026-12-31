use crate::{Error, Result, prefs::{Change, Synced}};
use chrono::{DateTime, Utc};
use relay_crypto::{Key, group::Device, identity::Account, suite::Suite, vault};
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
}

/// What this device has already told its owner about.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Notified {
    /// Nothing is reported that was there before the first start.
    pub started: bool,
    pub channels: BTreeMap<ChannelId, (i64, DateTime<Utc>)>,
}

/// The identity key first seen for a person.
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
    /// Whether `key` counted at that time.
    pub fn was(&self, key: &B64, at: DateTime<Utc>) -> bool {
        self.old.contains(key) && self.since.is_some_and(|s| at < s)
    }
}

/// One event with everything known about it.
#[derive(Debug, Clone)]
pub struct Item {
    pub event: Event,
    pub content: Option<Content>,
    pub problem: Option<Problem>,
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
    pub links: BTreeMap<u64, B64>,
    pub links_loaded: bool,
    pub waiting: bool,
    /// Messages that stay unreadable, for example from before this person joined.
    pub locked: usize,
    /// People somebody asked to add once they have a device.
    pub invited: BTreeSet<UserAddr>,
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
    pub keys: HashMap<ChannelId, BTreeMap<u64, Key>>,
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
}

impl State {
    pub fn new(base: String, token: Option<String>, server: ServerInfo, user: UserInfo, account: Account, device: Device) -> Self {
        let sealed_identity = account.sealed_identity();
        let mut pins = BTreeMap::new();
        pins.insert(account.user.clone(), Pin::new(account.identity.public.clone().into(), true));
        Self { base, token, server, user, account, sealed_identity, device, keys: HashMap::new(), crypto_seq: BTreeMap::new(), pins, chans: BTreeMap::new(), typing: vec![], to_vault: vec![], my_devices: vec![], notify: DefaultNotify::default(), notified: Notified::default(), restored: None, prefs: Synced::default() }
    }
    pub fn export(&self) -> Result<Vec<u8>> {
        let s = Saved {
            base: self.base.clone(), token: self.token.clone(), server: self.server.clone(), user: self.user.clone(),
            account_key: self.account.key.as_bytes().as_slice().into(), identity_key: self.account.identity.public.clone().into(), sealed_identity: self.sealed_identity.clone(),
            device: self.device.export()?.as_slice().into(),
            keys: self.keys.iter().flat_map(|(c, m)| m.iter().map(|(e, k)| (*c, *e, k.as_bytes().as_slice().into()))).collect(),
            crypto_seq: self.crypto_seq.clone(), pins: self.pins.clone(), notified: self.notified.clone(), restored: self.restored.clone().flatten(), prefs: self.prefs.clone(),
        };
        serde_json::to_vec(&s).map_err(|e| Error::Storage(e.to_string()))
    }
    pub fn import(b: &[u8]) -> Result<Self> {
        let s: Saved = serde_json::from_slice(b).map_err(|e| Error::Storage(e.to_string()))?;
        let suite = Suite(s.server.crypto_profile);
        let account = Account::restore(s.user.user.clone(), suite, Key::from_slice(&s.account_key.0)?, &s.identity_key, &s.sealed_identity)?;
        let mut keys: HashMap<ChannelId, BTreeMap<u64, Key>> = HashMap::new();
        for (c, e, k) in s.keys {
            keys.entry(c).or_default().insert(e, Key::from_slice(&k.0)?);
        }
        Ok(Self { base: s.base, token: s.token, server: s.server, user: s.user, account, sealed_identity: s.sealed_identity, device: Device::import(&s.device.0)?, keys, crypto_seq: s.crypto_seq, pins: s.pins, chans: BTreeMap::new(), typing: vec![], to_vault: vec![], my_devices: vec![], notify: DefaultNotify::default(), notified: s.notified, restored: Some(s.restored), prefs: s.prefs })
    }

    pub fn me(&self) -> &UserAddr {
        &self.account.user
    }
    pub fn key(&self, c: ChannelId, epoch: u64) -> Option<&Key> {
        self.keys.get(&c)?.get(&epoch)
    }
    pub fn learn(&mut self, c: ChannelId, epoch: u64, k: Key) {
        let m = self.keys.entry(c).or_default();
        if let std::collections::btree_map::Entry::Vacant(e) = m.entry(epoch) {
            self.to_vault.push(vault::seal_epoch_key(&self.account.key, c, epoch, &k));
            e.insert(k);
        }
    }
    /// The server went back in time. Forgets what happened after the backup, keeps every key from
    /// before, and joins the groups anew.
    pub fn go_back(&mut self, channels: &[ChannelState]) -> Result<()> {
        for id in self.chans.keys().chain(self.keys.keys()).chain(self.crypto_seq.keys()).copied().collect::<BTreeSet<_>>() {
            self.device.forget(id)?;
        }
        self.chans.clear();
        self.crypto_seq.clear();
        self.notified = Notified::default();
        // The same for settings: this device brings back what it knows.
        if self.prefs.version.take().is_some() {
            self.prefs.waiting = vec![Change::Everything { prefs: Box::new(self.prefs.now.clone()) }];
        }
        // Where the server does not say, its archive has what is still valid.
        let last: HashMap<ChannelId, u64> = channels.iter().filter_map(|c| Some((c.id, c.restored_epoch?))).collect();
        self.keys.retain(|c, k| last.get(c).is_some_and(|last| { k.retain(|e, _| e <= last); true }));
        // The archive on the server may lack keys, too.
        self.to_vault = self.keys.iter().flat_map(|(c, m)| m.iter().map(|(e, k)| vault::seal_epoch_key(&self.account.key, *c, *e, k))).collect();
        Ok(())
    }
    /// Remembers the key of the current epoch.
    pub fn learn_current(&mut self, c: ChannelId) -> Result<()> {
        if let Some(e) = self.device.epoch(c) {
            let k = self.device.epoch_key(c)?;
            self.learn(c, e, k);
        }
        Ok(())
    }
    /// Follows the links from newer to older epochs.
    pub fn unroll(&mut self, c: ChannelId) {
        let Some(ch) = self.chans.get(&c) else { return };
        let mut found = vec![];
        for (e, sealed) in ch.links.iter().rev() {
            let Some(prev) = e.checked_sub(1) else { continue };
            let known = |x: u64| self.key(c, x).cloned().or_else(|| found.iter().find(|(y, _)| *y == x).map(|(_, k): &(u64, Key)| k.clone()));
            if known(prev).is_none() && let Some(k) = known(*e)
                && let Ok(p) = relay_crypto::message::open_link(c, &k, &EpochLinkPayload { epoch: *e, sealed: sealed.clone() }) {
                found.push((prev, p));
            }
        }
        for (e, k) in found {
            self.learn(c, e, k);
        }
    }

    /// Trust on first use: the first key seen for a person counts from then on.
    pub fn pin(&mut self, user: &UserAddr, key: &B64) -> bool {
        self.pins.entry(user.clone()).or_insert_with(|| Pin::new(key.clone(), false)).key == *key
    }

    /// Reads an event as far as the available keys allow.
    pub fn read(&mut self, e: Event) -> Item {
        let (mut content, mut problem) = (None, None);
        match e.kind {
            EventKind::Message => content = serde_json::from_value(e.payload.clone()).ok(),
            EventKind::Encrypted => {
                let p = serde_json::from_value::<EncryptedPayload>(e.payload.clone()).ok();
                let k = p.as_ref().and_then(|p| self.key(e.channel, p.epoch).cloned());
                match (p, k) {
                    (Some(p), Some(k)) => match relay_crypto::message::open_content(self.account.suite, &k, e.channel, e.id, &p) {
                        Ok((c, cert)) if cert.user == e.sender && Some(cert.device) == e.device => {
                            if !self.pin(&cert.user, &cert.identity_key) && !self.pins[&cert.user].was(&cert.identity_key, e.at) {
                                problem = Some(Problem::IdentityChanged);
                            }
                            content = Some(c);
                        }
                        _ => problem = Some(Problem::Forged),
                    },
                    (Some(_), None) => problem = Some(Problem::NoKey),
                    (None, _) => problem = Some(Problem::Forged),
                }
            }
            _ => {}
        }
        Item { event: e, content, problem }
    }
    /// Tries again to read what could not be read before, or came with an unknown key.
    pub fn retry_locked(&mut self, c: ChannelId) {
        let Some(ch) = self.chans.get(&c) else { return };
        let locked: Vec<Event> = ch.items.values().filter(|i| matches!(i.problem, Some(Problem::NoKey | Problem::IdentityChanged))).map(|i| i.event.clone()).collect();
        for e in locked {
            let i = self.read(e);
            self.insert(i);
        }
    }
    pub fn insert(&mut self, i: Item) {
        let ch = self.chans.entry(i.event.channel).or_default();
        ch.sending.retain(|(id, _)| *id != i.event.id);
        if let Some(Content::Invite { user }) = &i.content {
            ch.invited.insert(user.clone());
        }
        ch.items.insert(i.event.seq, i);
    }
}
