//! Whether everybody sees the same conversation. Each message says, signed by its sender, what the
//! sender had seen before it ([`relay_proto::Log`]). This device compares that with what the server
//! gave to it, and with what it saw itself before. What does not fit is remembered as a [`Doubt`]
//! and shown; nothing is blocked.
//!
//! What nobody can notice: a server that holds back the newest messages, until somebody writes again.

use crate::state::{Chan, Item, State};
use chrono::{DateTime, Duration, Utc};
use relay_crypto::log::{self, Hash};
use relay_proto::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// Beginnings of the running hash that are followed in one channel, and different views of each.
const CHAINS: usize = 8;
const VIEWS: usize = 4;
const DOUBTS: usize = 100;
/// Two people compare this many of the newest events by phone.
pub(crate) const COMPARED: usize = 100;
/// Clocks differ a little.
const TOLERANCE: i64 = 5;
/// A key for messages serves this long at most, whatever comes first.
const KEY_DAYS: i64 = 7;
const KEY_EVENTS: i64 = 500;

/// A conversation as somebody saw it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seen {
    pub mark: Mark,
    /// This device saw it like that. Otherwise, somebody else did and that was reported.
    pub own: bool,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DoubtKind {
    /// A message is not there although its sender counted it, or a position is empty.
    Missing,
    /// Messages are not in the order in which they were written, or one came twice.
    Order,
    /// Somebody else has seen something different.
    Differs,
    /// What this device has seen before is different now.
    Changed,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Doubt {
    /// Where it was noticed.
    pub seq: i64,
    pub kind: DoubtKind,
    pub user: Option<UserAddr>,
    /// The owner of this device has looked into it.
    pub settled: bool,
}
/// Since when the key of an epoch is in use.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Turn { pub epoch: u64, pub seq: i64, pub at: DateTime<Utc> }

/// Kind and content of an event for the running hash. `None`: erased by a server that left nothing.
fn what(i: &Item) -> Option<(&'static str, Vec<u8>)> {
    let target = || i.event.payload.get("target").and_then(|t| t.as_str()).and_then(|t| t.parse::<EventId>().ok());
    Some(match i.event.kind {
        EventKind::Encrypted => ("encrypted", i.digest.map(|d| d.to_vec()).unwrap_or_default()),
        EventKind::Deleted if target() == Some(i.event.id) => ("encrypted", i.digest?.to_vec()),
        EventKind::Deleted => ("deleted", target().map(|t| t.0.as_bytes().to_vec()).unwrap_or_default()),
        k => (k.as_str(), vec![]),
    })
}
/// An empty position counts as well: whoever misses something must not sign that they have it.
fn on(h: &Hash, seq: i64, i: Option<&Item>) -> Option<Hash> {
    let Some(i) = i else { return Some(log::step(h, seq, EventId(uuid::Uuid::nil()), "missing", b"")) };
    what(i).map(|(kind, w)| log::step(h, seq, i.event.id, kind, &w))
}
fn erased(i: &Item) -> bool {
    i.event.kind == EventKind::Deleted && i.event.payload.get("target").and_then(|t| t.as_str()) == Some(&i.event.id.to_string())
}

/// Something wrong: where, what, and whose message shows it.
type Found = BTreeSet<(i64, DoubtKind, Option<UserAddr>)>;

/// Messages of one device carry consecutive numbers.
fn count(items: &BTreeMap<i64, Item>, found: &mut Found) {
    let mut numbers: HashMap<DeviceId, HashSet<u64>> = HashMap::new();
    for i in items.values() { if let Some((d, l)) = i.device.zip(i.log.as_ref()) { numbers.entry(d).or_default().insert(l.n); } }
    let mut last: HashMap<DeviceId, (u64, i64)> = HashMap::new();
    let mut ids = HashSet::new();
    for (seq, i) in items {
        let by = Some(i.event.sender.clone());
        if !ids.insert(i.event.id) { found.insert((*seq, DoubtKind::Order, by)); continue }
        let Some((d, l)) = i.device.zip(i.log.as_ref()) else { continue };
        // Nobody can have seen what comes after their own message.
        if l.seen.seq >= *seq { found.insert((*seq, DoubtKind::Order, by.clone())); }
        let Some((n, at)) = last.insert(d, (l.n, *seq)).filter(|_| l.n != 1) else { continue };
        if l.n < n {
            found.insert((*seq, DoubtKind::Order, by));
            last.insert(d, (n, *seq));
        } else if l.n > n + 1 {
            // Some may be there, but erased, or from before this device came in.
            let hidden = items.range(at + 1..*seq).filter(|(_, x)| x.event.sender == i.event.sender && (erased(x) || (x.event.kind == EventKind::Encrypted && x.log.is_none()))).count() as u64;
            let absent = (n + 1..l.n).take(1000).filter(|x| !numbers[&d].contains(x)).count() as u64;
            if absent > hidden { found.insert((*seq, DoubtKind::Missing, by)); }
        }
    }
}

struct Claim { hash: Hash, at: i64, by: Option<UserAddr>, own: bool }

/// Follows the running hash from one statement to the next. Returns what this device and others
/// have seen now.
fn follow(id: ChannelId, items: &BTreeMap<i64, Item>, known: &[Seen], me: DeviceId, found: &mut Found) -> Vec<Seen> {
    let Some((first, newest)) = items.keys().next().copied().zip(items.keys().next_back().copied()) else { return known.to_vec() };
    let base = first - 1;
    let mut chains: BTreeMap<i64, BTreeMap<i64, Vec<Claim>>> = BTreeMap::new();
    let mut add = |m: &Mark, at, by, own| if let Ok(hash) = Hash::try_from(m.hash.0.as_slice()) && m.seq >= base && m.seq <= newest && m.from <= m.seq && m.from >= 0 {
        chains.entry(m.from).or_default().entry(m.seq).or_default().push(Claim { hash, at, by, own });
    };
    // What this device remembers comes first: it is the measure for everything else.
    for k in known { add(&k.mark, k.mark.seq, None, k.own) }
    for (seq, i) in items.iter().filter(|(_, i)| i.problem.is_none()) {
        if let Some(l) = i.log.as_ref().filter(|l| l.seen.seq < *seq) { add(&l.seen, *seq, if i.device == Some(me) { None } else { Some(i.event.sender.clone()) }, i.device == Some(me)); }
    }
    let remembered: BTreeSet<i64> = known.iter().map(|k| k.mark.from).collect();
    let mut order: Vec<i64> = chains.keys().copied().collect();
    order.sort_by_key(|f| (!remembered.contains(f), *f));
    // One more mark further back, so that the next start can compare what came before the newest.
    let back = newest - crate::channel::PAGE;
    let mut out: Vec<Seen> = vec![];
    for from in order.into_iter().take(CHAINS) {
        let claims = &chains[&from];
        let begin = from.max(base);
        let mut views: Vec<(Hash, bool)> = if from >= base { vec![(log::start(id, from), true)] } else { vec![] };
        // A hole was reported already. Of course others have seen something different then.
        let mut hole = false;
        for s in begin..=newest {
            if s > begin {
                hole |= !items.contains_key(&s);
                views = views.into_iter().filter_map(|(h, own)| Some((on(&h, s, items.get(&s))?, own))).collect();
            }
            for c in claims.get(&s).into_iter().flatten() {
                let same = views.iter().position(|v| v.0 == c.hash);
                if c.own {
                    let was = views.iter().any(|v| v.1);
                    if was && same.is_none_or(|i| !views[i].1) { found.insert((c.at, DoubtKind::Changed, None)); }
                    views.iter_mut().for_each(|v| v.1 = false);
                    match same { Some(i) => views[i].1 = true, None => views.insert(0, (c.hash, true)) }
                } else if same.is_none() {
                    if !views.is_empty() && c.by.is_some() && !std::mem::take(&mut hole) { found.insert((c.at, DoubtKind::Differs, c.by.clone())); }
                    views.push((c.hash, views.is_empty()));
                }
            }
            if s == back && !out.iter().any(|o| o.own && o.mark.seq == back) && let Some(v) = views.iter().find(|v| v.1) {
                out.push(Seen { mark: Mark { from, seq: back, hash: v.0.to_vec().into() }, own: true });
            }
            if views.len() > VIEWS {
                views.sort_by_key(|v| !v.1);
                views.truncate(VIEWS);
            }
        }
        // Until the events between are loaded, the earlier mark waits.
        if views.is_empty() || from < base { out.extend(known.iter().filter(|k| k.mark.from == from && (views.is_empty() || k.mark.seq < base)).cloned()); }
        out.extend(views.into_iter().map(|(h, own)| Seen { mark: Mark { from, seq: newest, hash: h.to_vec().into() }, own }));
    }
    out.extend(known.iter().filter(|k| !chains.contains_key(&k.mark.from) || k.mark.seq > newest).cloned());
    out.dedup();
    if out.len() > CHAINS * VIEWS {
        out.sort_by_key(|k| (!k.own, std::cmp::Reverse(k.mark.seq)));
        out.truncate(CHAINS * VIEWS);
    }
    out
}

impl State {
    /// Compares a conversation with everything that is known about it. `last`: the newest position
    /// that the server has named.
    pub fn compare_log(&mut self, c: ChannelId, last: i64) {
        let me = self.device.id();
        let (Some(ch), Some(k)) = (self.chans.get(&c), self.known.get_mut(&c)) else { return };
        let mut found = Found::new();
        let newest = ch.items.keys().next_back().copied().unwrap_or(0);
        let mut next = ch.from.max(1);
        for s in ch.items.keys() {
            if *s != next { found.insert((next, DoubtKind::Missing, None)); }
            next = s + 1;
        }
        // This device has seen more than there is now.
        if newest < last || k.seen.iter().any(|s| s.own && s.mark.seq > newest) { found.insert((newest + 1, DoubtKind::Missing, None)); }
        count(&ch.items, &mut found);
        // One hole, one line: whose message it was says more. It may become known only later.
        let named: Vec<(i64, i64)> = found.iter().filter(|f| f.1 == DoubtKind::Missing && f.2.is_some()).map(|f| (ch.items.range(..f.0).next_back().map_or(0, |x| *x.0), f.0)).collect();
        let same = |seq: i64, kind: DoubtKind, user: &Option<UserAddr>| kind == DoubtKind::Missing && user.is_none() && named.iter().any(|(a, b)| *a < seq && seq <= *b);
        found.retain(|f| !same(f.0, f.1, &f.2));
        let looked: Vec<i64> = k.doubts.iter().filter(|d| d.settled && same(d.seq, d.kind, &d.user)).map(|d| d.seq).collect();
        k.doubts.retain(|d| !same(d.seq, d.kind, &d.user));
        k.seen = follow(c, &ch.items, &k.seen, me, &mut found);
        let begun = ch.items.values().filter_map(|i| Some(i.log.as_ref()?.seen.from)).chain(k.seen.iter().map(|s| s.mark.from)).min();
        k.checked_from = begun.into_iter().chain(k.checked_from).min();
        // An answer may have got lost: then this device hears here that its message arrived.
        k.sent = ch.items.values().filter(|i| i.device == Some(me)).filter_map(|i| i.log.as_ref().map(|l| l.n)).next_back().unwrap_or(0).max(k.sent);
        for (seq, kind, user) in found {
            if k.doubts.len() < DOUBTS && !k.doubts.iter().any(|d| (d.seq, d.kind, &d.user) == (seq, kind, &user)) {
                let settled = kind == DoubtKind::Missing && looked.iter().any(|l| named.iter().any(|(a, b)| *b == seq && a < l && *l <= seq));
                k.doubts.push(Doubt { seq, kind, user, settled });
            }
        }
        k.doubts.sort_by_key(|d| (d.seq, d.kind));
    }

    /// What goes into the next message of this device.
    pub fn next_log(&mut self, c: ChannelId) -> Option<Log> {
        let newest = self.chans.get(&c).and_then(|ch| ch.items.keys().next_back().copied()).unwrap_or(0);
        let k = self.known.get_mut(&c)?;
        let own = k.seen.iter().filter(|s| s.own && s.mark.seq == newest).min_by_key(|s| s.mark.from).map(|s| s.mark.clone());
        let seen = own.unwrap_or_else(|| {
            let mark = Mark { from: newest, seq: newest, hash: log::start(c, newest).to_vec().into() };
            k.seen.push(Seen { mark: mark.clone(), own: true });
            k.checked_from.get_or_insert(newest);
            mark
        });
        Some(Log { n: k.sent + 1, at: Utc::now(), seen })
    }

    /// Notes since when the current key is in use.
    pub fn note_turn(&mut self, c: ChannelId, commits: &[(u64, i64, DateTime<Utc>)]) {
        let Some(epoch) = self.device.epoch(c) else { return };
        let newest = self.chans.get(&c).and_then(|ch| ch.items.keys().next_back().copied()).unwrap_or(0);
        let Some(k) = self.known.get_mut(&c).filter(|k| k.turned.as_ref().is_none_or(|t| t.epoch != epoch)) else { return };
        // The server could claim that the key is newer than it is, but not newer than now.
        let (seq, at) = commits.iter().find(|x| x.0 == epoch).map_or((newest, Utc::now()), |x| (x.1, x.2.min(Utc::now())));
        k.turned = Some(Turn { epoch, seq, at });
    }
    /// Time for a new key: who steals one shall not read everything from then on.
    pub fn key_is_old(&self, c: ChannelId) -> bool {
        let newest = self.chans.get(&c).and_then(|ch| ch.items.keys().next_back().copied()).unwrap_or(0);
        self.known.get(&c).and_then(|k| k.turned.as_ref()).is_some_and(|t| Some(t.epoch) == self.device.epoch(c) && (newest - t.seq >= KEY_EVENTS || Utc::now() - t.at >= Duration::days(KEY_DAYS)))
    }
}

/// The time the sender says, if it is far from the one the server says.
pub(crate) fn other_time(i: &Item) -> Option<DateTime<Utc>> {
    i.log.as_ref().map(|l| l.at).filter(|at| (*at - i.event.at).abs() >= Duration::minutes(TOLERANCE))
}

/// Why a message is gone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Gone {
    /// Its author deleted it, or that cannot be told.
    Deleted,
    /// Somebody else in the channel deleted it, and signed for that.
    By { user: String },
    /// The storage period of the channel is over.
    Expired,
    /// The server removed it, and nobody has signed for that.
    Unsigned,
}
/// For every erased message of an encrypted channel.
pub(crate) fn gone(st: &State, id: ChannelId, ch: &Chan) -> HashMap<EventId, Gone> {
    let Some(k) = st.known.get(&id) else { return HashMap::new() };
    let signed: HashMap<EventId, &Item> = ch.items.values().filter(|i| i.event.kind == EventKind::Deleted && !erased(i)).filter_map(|i| Some((i.event.payload.get("target")?.as_str()?.parse().ok()?, i))).collect();
    let days = ch.items.values().filter(|i| i.event.kind == EventKind::ChannelUpdate).filter_map(|i| i.event.payload.get("retention_days")?.as_i64()).chain(ch.info.as_ref().and_then(|i| i.retention_days).map(i64::from)).min();
    ch.items.values().filter(|i| erased(i)).map(|i| {
        let m = signed.get(&i.event.id);
        let g = match m.and_then(|m| m.deleted_by.as_ref()) {
            Some(u) if *u == i.event.sender => Gone::Deleted,
            Some(u) => Gone::By { user: crate::view::name(Some(ch), u) },
            // From before messages were checked, or sealed with a key from before this device came.
            None if k.checked_from.is_none_or(|f| i.event.seq <= f) || m.is_some_and(|m| m.event.payload["proof"]["epoch"].as_u64().is_some_and(|e| e < k.since)) => Gone::Deleted,
            None if m.is_none() && days.is_some_and(|d| Utc::now() - i.event.at >= Duration::days(d)) => Gone::Expired,
            None => Gone::Unsigned,
        };
        (i.event.id, g)
    }).collect()
}

/// 20 digits for the newest events. Two people who see the same number have the same of them in the
/// same order. Independent of when either of them came in.
pub(crate) fn number(id: ChannelId, ch: &Chan) -> Option<(String, DateTime<Utc>)> {
    let newest = ch.items.values().next_back()?;
    let first = ch.items.len().saturating_sub(COMPARED);
    let h = ch.items.iter().skip(first).fold(log::start(id, 0), |h, (s, i)| on(&h, *s, Some(i)).unwrap_or_else(|| log::step(&h, *s, i.event.id, "encrypted", b"")));
    Some((log::number(&h), newest.event.at))
}
