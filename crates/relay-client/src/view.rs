//! What user interfaces show. Plain data without keys.

pub use crate::people::{Hint, RequestView};
use crate::prefs::Prefs;
use crate::scam::{self, Warning};
use crate::state::{Chan, Item, Pin, Problem, State};
use crate::transcript::{self, DoubtKind, Gone};
use chrono::{DateTime, Utc};
use relay_proto::{policy::{self, Action}, *};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Snapshot {
    pub me: UserInfo,
    pub server: ServerInfo,
    pub channels: Vec<ChannelView>,
    pub notify: DefaultNotify,
    pub prefs: Prefs,
    /// Conversations with unread messages for the top of the list, latest first.
    pub newest: Vec<ChannelId>,
    pub privacy: Privacy,
    /// People who want to write to this person or add them to a channel.
    pub requests: Vec<RequestView>,
    /// Addresses of people and names of servers.
    pub blocked: Vec<String>,
    /// Changes to the account, apart from those made on this device.
    pub notes: Vec<SecurityNote>,
}
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ChannelView {
    pub id: ChannelId,
    pub title: String,
    pub info: ChannelInfo,
    pub my_role: Option<Role>,
    pub unread: usize,
    pub mentions: usize,
    /// Something was posted that is not loaded yet, or not counted.
    pub has_news: bool,
    /// When the newest unread message was written.
    pub news_at: Option<DateTime<Utc>>,
    /// Everything after this position is new to the reader. Remember it when somebody opens the
    /// conversation: reading moves it on.
    pub read_seq: i64,
    pub notify: ChannelNotify,
    /// People who started with new keys and wait for somebody to let them in again.
    pub new_keys: Vec<UserAddr>,
    pub typing: Vec<String>,
    /// This device cannot read the channel until another member's device is online.
    pub waiting: bool,
    /// Addresses in the encryption group. Everybody else on the member list cannot read yet.
    pub can_read: Vec<UserAddr>,
    /// In the encryption group, although nobody this device knows has added them. Nothing is sent
    /// until somebody checks them.
    pub strangers: Vec<UserAddr>,
    /// In the encryption group, but not on the member list. They are removed before anything is sent.
    pub unlisted: Vec<UserAddr>,
    /// Their security key in the encryption group is not the one this device knows. Nothing is sent
    /// until somebody checks them.
    pub changed: Vec<UserAddr>,
    /// The server says that the channel is less protected than this device remembers. Nothing is sent.
    pub level_changed: bool,
    /// What does not fit together in this conversation and was not looked into yet.
    pub doubts: Vec<DoubtView>,
    /// The encryption group on the server is damaged. New messages need new encryption.
    pub broken: bool,
    pub can: Can,
    /// Belongs in the archive: closed for everybody, or put away by this person.
    pub archived: bool,
    /// The conversation with the welcome bot.
    pub bot: bool,
    /// The channel with everybody's cards. Apps show a list to search instead of messages.
    pub community: bool,
    /// Servers other than our own that receive this channel.
    pub other_servers: Vec<String>,
    /// In a private conversation: what to know about the other person.
    pub hints: Vec<Hint>,
    /// A conversation with nobody but blocked people.
    pub blocked: bool,
}
impl ChannelView {
    /// A conversation with people or with the welcome bot. Everything else is a channel.
    pub fn is_chat(&self) -> bool { self.bot || self.info.kind == ChannelKind::Direct }
}
/// What this person may do in a channel. Buttons for anything else are not shown.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Can {
    pub post: bool,
    pub add: bool,
    pub remove: bool,
    pub settings: bool,
    pub moderate: bool,
    /// Let somebody read again who started with new keys.
    pub readmit: bool,
    /// Set up damaged encryption anew.
    pub renew: bool,
}
/// A sign that not everybody sees the same conversation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DoubtView {
    pub kind: DoubtKind,
    /// Whose message shows it.
    pub user: Option<String>,
}
/// Something two people can compare by phone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Comparison {
    pub number: String,
    /// The newest event it covers.
    pub at: DateTime<Utc>,
}
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Timeline {
    pub messages: Vec<MessageView>,
    pub has_older: bool,
}
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MessageView {
    pub id: EventId,
    pub seq: i64,
    pub at: DateTime<Utc>,
    pub sender: UserAddr,
    pub sender_name: String,
    pub sender_avatar: Option<Avatar>,
    /// Name of the plugin or webhook that wrote this.
    pub via: Option<String>,
    pub bot: bool,
    pub mine: bool,
    pub body: String,
    /// The same text, split into styled pieces.
    pub blocks: Vec<crate::format::Block>,
    pub edited: bool,
    pub reply_to: Option<EventId>,
    /// First message of the thread this one belongs to, if there are answers. All messages with the
    /// same value, and that message itself, are the thread.
    pub thread: Option<EventId>,
    /// At the first message of a thread: how many answers there are, also to answers.
    pub answers: usize,
    pub last_answer: Option<DateTime<Utc>>,
    pub mentions_me: bool,
    pub attachments: Vec<Attachment>,
    pub reactions: Vec<Reaction>,
    pub state: MessageState,
    /// For a deleted message in an encrypted channel: why it is gone.
    pub gone: Option<Gone>,
    /// What the clock of the sender said, if the server says something else.
    pub written: Option<DateTime<Utc>>,
    pub system: Option<System>,
    /// From somebody this person has blocked. Shown only if they want to.
    pub hidden: bool,
    /// From a contact: pictures and videos may load by themselves.
    pub trusted: bool,
    /// What deserves a second look.
    pub warnings: Vec<Warning>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageState {
    Ok,
    Sending,
    Deleted,
    NoKey,
    Forged,
    IdentityChanged,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Reaction {
    pub emoji: String,
    pub users: Vec<UserAddr>,
    pub mine: bool,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum System {
    Added { user: String },
    Joined,
    Removed { user: String },
    Left,
    Role { user: String, role: Role },
    Settings { name: String },
    Several { added: u32, removed: u32, group: Option<String> },
    NewKeys { user: String },
    Renewed,
    /// Not everybody sees the same conversation, see [`DoubtKind`].
    Missing { user: Option<String> },
    Order { user: Option<String> },
    Differs { user: Option<String> },
    Changed,
}
/// Something to tell a person who is not looking at the conversation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Notice {
    pub channel: ChannelId,
    pub title: String,
    pub count: usize,
}
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SearchResult {
    pub channel: ChannelId,
    pub channel_title: String,
    pub archived: bool,
    pub id: EventId,
    pub at: DateTime<Utc>,
    pub sender_name: String,
    pub body: String,
}
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PersonView {
    pub user: UserAddr,
    pub known: bool,
    pub verified: bool,
    pub safety_number: Option<String>,
}

pub(crate) fn member<'a>(ch: &'a Chan, u: &UserAddr) -> Option<&'a Member> {
    ch.info.as_ref().and_then(|c| c.members.iter().find(|m| &m.user == u)).or_else(|| ch.people.get(u)?.as_ref())
}
pub(crate) fn name(ch: Option<&Chan>, u: &UserAddr) -> String {
    ch.and_then(|c| member(c, u)).map(|m| m.display_name.clone()).unwrap_or_else(|| u.to_string())
}

pub(crate) fn title(info: &ChannelInfo, me: &UserAddr) -> String {
    if info.kind == ChannelKind::Channel {
        return info.name.clone();
    }
    // Also those who have not answered yet.
    let v: Vec<_> = info.members.iter().filter(|m| &m.user != me).map(|m| m.display_name.as_str()).chain(info.invited.iter().map(|i| i.display_name.as_str())).collect();
    if v.is_empty() { me.to_string() } else { v.join(", ") }
}

/// Like [`title`]. If everybody else has left, those who wrote give the conversation its name.
fn full_title(st: &State, ch: &Chan, info: &ChannelInfo) -> String {
    let me = st.me();
    if info.kind == ChannelKind::Channel || info.members.iter().any(|m| &m.user != me) || !info.invited.is_empty() { return title(info, me); }
    let mut v: Vec<String> = vec![];
    for i in ch.items.values().filter(|i| &i.event.sender != me) {
        let n = name(Some(ch), &i.event.sender);
        if !v.contains(&n) { v.push(n) }
    }
    if v.is_empty() { title(info, me) } else { v.join(", ") }
}

/// What somebody has not read yet. Changes of the channel and own messages do not count.
pub(crate) fn news(st: &State, ch: &Chan) -> Vec<MessageView> {
    if ch.items.keys().next_back().is_none_or(|s| *s <= ch.read_seq) {
        return vec![];
    }
    timeline(st, ch).messages.into_iter().filter(|m| m.seq > ch.read_seq && !m.mine && !m.hidden && m.system.is_none() && m.state != MessageState::Deleted).collect()
}

/// People who announced new keys that the encryption group does not contain yet.
fn new_keys(st: &State, id: ChannelId, ch: &Chan) -> Vec<UserAddr> {
    let mut out: Vec<UserAddr> = vec![];
    let Ok(group) = st.device.members(id) else { return out };
    for i in ch.items.values().filter(|i| i.event.kind == EventKind::Membership) {
        let Ok(MembershipPayload::NewKeys { user }) = serde_json::from_value(i.event.payload.clone()) else { continue };
        let is_new = |key: &B64| st.pins.get(&user).is_none_or(|p| p.is(key) == p.since.is_some_and(|s| s >= i.event.at));
        let still = ch.info.as_ref().is_some_and(|c| c.role_of(&user).is_some());
        if &user != st.me() && still && !out.contains(&user) && !group.iter().any(|c| c.user == user && is_new(&c.identity_key)) {
            out.push(user);
        }
    }
    out
}

pub(crate) fn channel(st: &State, id: ChannelId, ch: &Chan) -> Option<ChannelView> {
    let info = ch.info.clone()?;
    let me = st.me();
    let news = news(st, ch);
    let mentions = news.iter().filter(|m| m.mentions_me).count();
    let calls = mentions > 0 || (info.kind == ChannelKind::Direct && !news.is_empty());
    let mut other: Vec<_> = info.members.iter().map(|m| m.user.server().to_owned()).filter(|s| *s != st.server.server).collect();
    other.sort();
    other.dedup();
    let may = |a| policy::allowed(&info, st.user.role, info.role_of(me), a);
    let others: Vec<(&UserAddr, &str)> = if info.kind == ChannelKind::Direct { info.members.iter().filter(|m| m.user != *me).map(|m| (&m.user, m.display_name.as_str())).collect() } else { vec![] };
    let blocked = !others.is_empty() && others.iter().all(|(u, _)| st.blocks(u));
    let hints = others.iter().filter_map(|(u, n)| st.double(u, n)).collect();
    let can = Can { post: may(Action::Post) && !blocked, add: may(Action::AddMember), remove: may(Action::RemoveMember), settings: may(Action::ChangeSettings), moderate: may(Action::Moderate), readmit: info.kind == ChannelKind::Direct || may(Action::AddMember), renew: info.level.is_e2ee() && crate::channel::may_renew(&info, st.user.role, me) };
    let (can_read, strangers) = if info.level.is_e2ee() {
        (st.device.people(id).unwrap_or_default(), st.known.get(&id).map(|k| k.strangers.keys().cloned().collect()).unwrap_or_default())
    } else {
        (info.members.iter().map(|m| m.user.clone()).collect(), vec![])
    };
    let mut doubts: Vec<DoubtView> = vec![];
    for d in st.known.get(&id).into_iter().flat_map(|k| &k.doubts).filter(|d| !d.settled) {
        let d = DoubtView { kind: d.kind, user: d.user.as_ref().map(|u| name(Some(ch), u)) };
        if !doubts.contains(&d) { doubts.push(d) }
    }
    let unlisted = if info.level.is_e2ee() { can_read.iter().filter(|u| info.role_of(u).is_none()).cloned().collect() } else { vec![] };
    Some(ChannelView {
        hints, blocked, can, read_seq: ch.read_seq, notify: ch.notify, new_keys: new_keys(st, id, ch),
        id, title: full_title(st, ch, &info), my_role: info.role_of(me), unread: news.len(), mentions,
        archived: info.archived || (st.prefs.now.archived.contains(&id) && !calls),
        has_news: !news.is_empty(), news_at: news.last().map(|m| m.at), waiting: ch.waiting, bot: info.is_welcome(me.server()), community: info.is_community(me.server()), other_servers: other,
        typing: st.typing.iter().filter(|t| t.channel == id).map(|t| name(Some(ch), &t.user)).collect(),
        can_read, strangers, unlisted, changed: if info.level.is_e2ee() { st.changed(id) } else { vec![] }, level_changed: ch.tampered, doubts, broken: ch.broken,
        info,
    })
}

/// Turns the raw events into what people expect to see: edits applied, reactions counted,
/// deleted messages gone.
pub(crate) fn timeline(st: &State, ch: &Chan) -> Timeline {
    let (me, info) = (st.me(), Some(ch));
    let mut out: Vec<MessageView> = vec![];
    let mut at: HashMap<EventId, usize> = HashMap::new();
    let mut reactions: HashMap<EventId, BTreeMap<String, Vec<UserAddr>>> = HashMap::new();
    let mut edits: Vec<(EventId, UserAddr, String)> = vec![];
    // The same few people write most of it.
    let contacts = std::cell::RefCell::new(HashMap::<UserAddr, bool>::new());
    let contact = |u: &UserAddr| { if let Some(c) = contacts.borrow().get(u) { return *c; } let c = st.is_contact(u); contacts.borrow_mut().insert(u.clone(), c); c };
    let new = std::cell::RefCell::new(HashMap::<UserAddr, bool>::new());
    let is_new = |u: &UserAddr| { if let Some(c) = new.borrow().get(u) { return *c; } let c = st.is_new(u); new.borrow_mut().insert(u.clone(), c); c };
    let blank = |i: &Item| MessageView {
        id: i.event.id, seq: i.event.seq, at: i.event.at, sender: i.event.sender.clone(), sender_name: name(info, &i.event.sender), sender_avatar: member(ch, &i.event.sender).and_then(|m| m.avatar.clone()),
        via: i.event.payload.get("via").and_then(|v| v.as_str()).filter(|_| i.event.kind == EventKind::Message).map(str::to_owned),
        bot: member(ch, &i.event.sender).is_some_and(|m| m.bot), mine: &i.event.sender == me,
        body: String::new(), blocks: vec![], edited: false, reply_to: None, thread: None, answers: 0, last_answer: None, mentions_me: false, attachments: vec![], reactions: vec![], state: MessageState::Ok, gone: None, written: transcript::other_time(i), system: None,
        hidden: st.blocks(&i.event.sender), trusted: contact(&i.event.sender), warnings: vec![],
    };
    let id = ch.info.as_ref().map(|i| i.id);
    let mut gone = id.map(|id| transcript::gone(st, id, ch)).unwrap_or_default();
    let mut doubts = id.and_then(|id| st.known.get(&id)).map(|k| k.doubts.iter().filter(|d| d.seq >= ch.from).collect::<Vec<_>>()).unwrap_or_default().into_iter().peekable();
    let doubt = |d: &transcript::Doubt, near: &Item| {
        let user = d.user.as_ref().map(|u| name(info, u));
        let system = Some(match d.kind { DoubtKind::Missing => System::Missing { user }, DoubtKind::Order => System::Order { user }, DoubtKind::Differs => System::Differs { user }, DoubtKind::Changed => System::Changed });
        MessageView { id: EventId(uuid::Uuid::from_u128((d.seq as u128) << 64 | (d.kind as u128) << 32 | d.user.as_ref().map_or(0, |u| relay_crypto::log::checksum(u.to_string().as_bytes())[0] as u128))), seq: d.seq, system, written: None, ..blank(near) }
    };
    let mut ids = std::collections::HashSet::new();
    // The newest step of each device about a message. An older one that comes later does not count.
    let mut steps: HashMap<(DeviceId, EventId), (u64, DateTime<Utc>)> = HashMap::new();
    for i in ch.items.values() {
        while let Some(d) = doubts.next_if(|d| d.seq <= i.event.seq) { out.push(doubt(d, i)); }
        // The same message a second time.
        if !ids.insert(i.event.id) { continue }
        if let (Some(Content::Edit { target, .. } | Content::Reaction { target, .. }), Some(d), Some(l)) = (&i.content, i.device, &i.log) {
            let last = steps.entry((d, *target)).or_insert((l.n, l.at));
            if l.n < last.0 && l.at < last.1 { continue }
            *last = (l.n, l.at);
        }
        let mut m = blank(i);
        match (i.event.kind, &i.content, i.problem) {
            (EventKind::Message | EventKind::Encrypted, Some(c), p) => {
                if p.is_some() {
                    m.state = MessageState::IdentityChanged;
                }
                match c {
                    Content::Text { body, reply_to, mentions, attachments } => {
                        (m.body, m.reply_to, m.attachments) = (body.clone(), *reply_to, attachments.clone());
                        m.mentions_me = mentions.contains(me);
                    }
                    Content::Edit { target, body } => {
                        edits.push((*target, i.event.sender.clone(), body.clone()));
                        continue;
                    }
                    Content::Reaction { target, emoji, remove } => {
                        if st.blocks(&i.event.sender) { continue }
                        let u = reactions.entry(*target).or_default().entry(emoji.clone()).or_default();
                        u.retain(|x| x != &i.event.sender);
                        if !remove {
                            u.push(i.event.sender.clone());
                        }
                        continue;
                    }
                    Content::Invite { .. } => continue,
                }
            }
            (EventKind::Message | EventKind::Encrypted, None, p) => {
                m.state = if p == Some(Problem::NoKey) { MessageState::NoKey } else { MessageState::Forged };
            }
            (EventKind::Deleted, ..) => {
                // The marker of a deletion names another event; the emptied event names itself.
                if i.event.payload.get("target").and_then(|t| t.as_str()) != Some(&i.event.id.to_string()) {
                    continue;
                }
                m.state = MessageState::Deleted;
                (m.gone, m.written) = (gone.remove(&m.id), None);
            }
            (EventKind::Membership, ..) => {
                let Ok(p) = serde_json::from_value::<MembershipPayload>(i.event.payload.clone()) else { continue };
                m.system = Some(match p {
                    MembershipPayload::Added { user, .. } if user == i.event.sender => System::Joined,
                    MembershipPayload::Added { user, .. } => System::Added { user: name(info, &user) },
                    MembershipPayload::Removed { user } if user == i.event.sender => System::Left,
                    MembershipPayload::Removed { user } => System::Removed { user: name(info, &user) },
                    MembershipPayload::Several { added, removed, group } => System::Several { added, removed, group },
                    MembershipPayload::NewKeys { user } => System::NewKeys { user: name(info, &user) },
                    MembershipPayload::Renewed => System::Renewed,
                    MembershipPayload::Role { user, role } => System::Role { user: name(info, &user), role },
                });
            }
            (EventKind::ChannelUpdate, ..) => m.system = Some(System::Settings { name: i.event.payload["name"].as_str().unwrap_or_default().into() }),
            (EventKind::Commit | EventKind::EpochLink, ..) => continue,
        }
        at.insert(m.id, out.len());
        out.push(m);
    }
    if let Some(near) = ch.items.values().next_back() { for d in doubts { out.push(doubt(d, near)); } }
    for (target, by, body) in edits {
        // Nobody can put words into other people's mouths.
        if let Some(m) = at.get(&target).map(|i| &mut out[*i]) && m.sender == by && m.system.is_none() && !matches!(m.state, MessageState::Deleted) {
            m.body = body;
            m.edited = true;
        }
    }
    for (target, r) in reactions {
        if let Some(m) = at.get(&target).map(|i| &mut out[*i]) {
            m.reactions = r.into_iter().filter(|(_, u)| !u.is_empty()).map(|(emoji, users)| Reaction { emoji, mine: users.contains(me), users }).collect();
        }
    }
    let mut seq = ch.items.keys().next_back().copied().unwrap_or(0);
    for (id, c) in &ch.sending {
        if let Content::Text { body, reply_to, attachments, .. } = c {
            seq += 1;
            out.push(MessageView {
                id: *id, seq, at: Utc::now(), sender: me.clone(), sender_name: st.user.display_name.clone(), sender_avatar: st.user.avatar.clone(), via: None, bot: false, mine: true, body: body.clone(), blocks: vec![], edited: false,
                reply_to: *reply_to, thread: None, answers: 0, last_answer: None, mentions_me: false, attachments: attachments.clone(), reactions: vec![], state: MessageState::Sending, gone: None, written: None, system: None, hidden: false, trusted: true, warnings: vec![],
            });
        }
    }
    threads(&mut out);
    for m in &mut out {
        m.mentions_me &= !m.hidden;
        if m.system.is_none() && !m.hidden && !m.mine && !(m.body.is_empty() && m.attachments.is_empty()) && is_new(&m.sender) { m.warnings = scam::warnings(&m.body, &m.attachments); }
        m.blocks = crate::format::blocks(&m.body);
    }
    Timeline { messages: out, has_older: ch.from > 1 }
}

/// Finds out which messages belong together, however deep people answered each other.
fn threads(all: &mut [MessageView]) {
    let mut root: HashMap<EventId, usize> = HashMap::new();
    for i in 0..all.len() {
        let r = all[i].reply_to.and_then(|p| root.get(&p).copied()).unwrap_or(i);
        root.insert(all[i].id, r);
        if r != i {
            let (at, first) = (all[i].at, all[r].id);
            if all[i].state != MessageState::Deleted {
                all[r].answers += 1;
                all[r].last_answer = Some(at);
            }
            all[r].thread = Some(first);
            all[i].thread = Some(first);
        } else if all[i].reply_to.is_some() {
            // The question is further back than what is loaded.
            all[i].thread = Some(all[i].id);
        }
    }
}

pub(crate) fn person(st: &State, u: &UserAddr) -> PersonView {
    let pin: Option<&Pin> = st.pins.get(u);
    PersonView {
        user: u.clone(), known: pin.is_some(), verified: pin.is_some_and(|p| p.verified),
        safety_number: pin.filter(|p| u != st.me() && !p.is_short()).map(|p| relay_crypto::identity::safety_number((st.me(), &st.account.identity.public), (u, &p.key.0))),
    }
}
