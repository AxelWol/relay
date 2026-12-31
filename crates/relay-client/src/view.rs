//! What user interfaces show. Plain data without keys.

use crate::state::{Chan, Item, Pin, Problem, State};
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
    pub can: Can,
    /// Servers other than our own that receive this channel.
    pub other_servers: Vec<String>,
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
    /// Name of the plugin or webhook that wrote this.
    pub via: Option<String>,
    pub bot: bool,
    pub mine: bool,
    pub body: String,
    /// The same text, split into styled pieces.
    pub blocks: Vec<crate::format::Block>,
    pub edited: bool,
    pub reply_to: Option<EventId>,
    pub mentions_me: bool,
    pub attachments: Vec<Attachment>,
    pub reactions: Vec<Reaction>,
    pub state: MessageState,
    pub system: Option<System>,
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
    let v: Vec<_> = info.members.iter().filter(|m| &m.user != me).map(|m| m.display_name.as_str()).collect();
    if v.is_empty() { me.to_string() } else { v.join(", ") }
}

/// What somebody has not read yet. Changes of the channel and own messages do not count.
pub(crate) fn news(st: &State, ch: &Chan) -> Vec<MessageView> {
    if ch.items.keys().next_back().is_none_or(|s| *s <= ch.read_seq) {
        return vec![];
    }
    timeline(st, ch).messages.into_iter().filter(|m| m.seq > ch.read_seq && !m.mine && m.system.is_none() && m.state != MessageState::Deleted).collect()
}

/// People who announced new keys that the encryption group does not contain yet.
fn new_keys(st: &State, id: ChannelId, ch: &Chan) -> Vec<UserAddr> {
    let mut out: Vec<UserAddr> = vec![];
    let Ok(group) = st.device.members(id) else { return out };
    for i in ch.items.values().filter(|i| i.event.kind == EventKind::Membership) {
        let Ok(MembershipPayload::NewKeys { user }) = serde_json::from_value(i.event.payload.clone()) else { continue };
        let is_new = |key: &B64| st.pins.get(&user).is_none_or(|p| (p.key == *key) == p.since.is_some_and(|s| s >= i.event.at));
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
    let mut other: Vec<_> = info.members.iter().map(|m| m.user.server().to_owned()).filter(|s| *s != st.server.server).collect();
    other.sort();
    other.dedup();
    let may = |a| policy::allowed(&info, st.user.role, info.role_of(me), a);
    let can = Can { post: may(Action::Post), add: may(Action::AddMember), remove: may(Action::RemoveMember), settings: may(Action::ChangeSettings), moderate: may(Action::Moderate), readmit: info.kind == ChannelKind::Direct || may(Action::AddMember) };
    Some(ChannelView {
        can, read_seq: ch.read_seq, notify: ch.notify, new_keys: new_keys(st, id, ch),
        id, title: title(&info, me), my_role: info.role_of(me), unread: news.len(), mentions: news.iter().filter(|m| m.mentions_me).count(),
        has_news: !news.is_empty(), waiting: ch.waiting, other_servers: other,
        typing: st.typing.iter().filter(|t| t.channel == id).map(|t| name(Some(ch), &t.user)).collect(),
        can_read: if info.level.is_e2ee() { st.device.people(id).unwrap_or_default() } else { info.members.iter().map(|m| m.user.clone()).collect() },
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
    let blank = |i: &Item| MessageView {
        id: i.event.id, seq: i.event.seq, at: i.event.at, sender: i.event.sender.clone(), sender_name: name(info, &i.event.sender),
        via: i.event.payload.get("via").and_then(|v| v.as_str()).filter(|_| i.event.kind == EventKind::Message).map(str::to_owned),
        bot: member(ch, &i.event.sender).is_some_and(|m| m.bot), mine: &i.event.sender == me,
        body: String::new(), blocks: vec![], edited: false, reply_to: None, mentions_me: false, attachments: vec![], reactions: vec![], state: MessageState::Ok, system: None,
    };
    for i in ch.items.values() {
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
                    MembershipPayload::Role { user, role } => System::Role { user: name(info, &user), role },
                });
            }
            (EventKind::ChannelUpdate, ..) => m.system = Some(System::Settings { name: i.event.payload["name"].as_str().unwrap_or_default().into() }),
            (EventKind::Commit | EventKind::EpochLink, ..) => continue,
        }
        at.insert(m.id, out.len());
        out.push(m);
    }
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
                id: *id, seq, at: Utc::now(), sender: me.clone(), sender_name: st.user.display_name.clone(), via: None, bot: false, mine: true, body: body.clone(), blocks: vec![], edited: false,
                reply_to: *reply_to, mentions_me: false, attachments: attachments.clone(), reactions: vec![], state: MessageState::Sending, system: None,
            });
        }
    }
    for m in &mut out {
        m.blocks = crate::format::blocks(&m.body);
    }
    Timeline { messages: out, has_older: ch.from > 1 }
}

pub(crate) fn person(st: &State, u: &UserAddr) -> PersonView {
    let pin: Option<&Pin> = st.pins.get(u);
    PersonView {
        user: u.clone(), known: pin.is_some(), verified: pin.is_some_and(|p| p.verified),
        safety_number: pin.filter(|_| u != st.me()).map(|p| relay_crypto::identity::safety_number((st.me(), &st.account.identity.public), (u, &p.key.0))),
    }
}
