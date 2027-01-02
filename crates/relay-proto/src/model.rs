use crate::*;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

macro_rules! text_enum {
    ($($(#[$doc:meta])* $name:ident { $($(#[$vdoc:meta])* $var:ident = $s:literal),+ $(,)? })+) => {$(
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum $name { $($(#[$vdoc])* $var),+ }
        impl $name {
            pub const ALL: &'static [Self] = &[$(Self::$var),+];
            pub fn as_str(self) -> &'static str { match self { $(Self::$var => $s),+ } }
        }
        impl std::str::FromStr for $name {
            type Err = String;
            fn from_str(s: &str) -> Result<Self, String> {
                match s { $($s => Ok(Self::$var),)+
                    _ => Err(format!("'{s}' is not one of: {}", [$($s),+].join(", "))) }
            }
        }
        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str(self.as_str()) }
        }
    )+};
}

text_enum! {
    /// Role on the whole server. Ordered from least to most powerful.
    ServerRole {
        /// Outside person: sees only channels they were explicitly added to.
        Guest = "guest",
        /// Signed up without an invitation: finds and joins only channels that are open to newcomers.
        Newcomer = "newcomer",
        /// Automated account. Always labelled as such in every client.
        Bot = "bot",
        Member = "member",
        Admin = "admin",
    }
    /// How often somebody wants to hear about new messages in a conversation.
    Notify {
        Off = "off",
        /// As soon as something arrives.
        Direct = "direct",
        /// At most once in this time.
        Hourly = "hourly",
        Daily = "daily",
        Weekly = "weekly",
    }
    /// Who can create an account.
    Registration {
        /// Only people with an invitation.
        Invite = "invite",
        /// Everybody, but as a newcomer.
        Newcomer = "newcomer",
        /// Everybody, with all rights of a member.
        Member = "member",
    }
    /// From whom somebody accepts something without being asked.
    Reach {
        /// Everybody on the same server. People of other servers always have to ask.
        Everybody = "everybody",
        /// People with a common team, or a common channel that is not open to everybody.
        Shared = "shared",
        Nobody = "nobody",
    }
    /// Who sees something.
    Audience {
        Everybody = "everybody",
        /// People with a common channel or team.
        Shared = "shared",
    }
    /// Something about an account that its owner should know.
    NoteKind {
        Password = "password",
        RecoveryCode = "recovery_code",
        PasskeyAdded = "passkey_added",
        PasskeyRemoved = "passkey_removed",
        KeyFile = "key_file",
        TotpOn = "totp_on",
        TotpOff = "totp_off",
        Email = "email",
        EmailRemoved = "email_removed",
        OrgRecoveryOn = "org_recovery_on",
        OrgRecoveryOff = "org_recovery_off",
        DeviceAdded = "device_added",
        DeviceRemoved = "device_removed",
        /// Somebody asked for a code to set a new password.
        CodeSent = "code_sent",
        /// Many wrong passwords.
        Attempts = "attempts",
    }
    /// Role within a team or channel. Ordered from least to most powerful.
    Role { Reader = "reader", Member = "member", Admin = "admin" }
    ChannelKind { Channel = "channel", Direct = "direct" }
    /// Who can find and join a channel.
    Visibility {
        /// Only people who were added.
        Private = "private",
        /// Every member of the team can find and join.
        Team = "team",
        /// Everybody on the server except guests can find and join.
        Public = "public",
    }
    /// How messages are protected. Ordered from weakest to strongest.
    SecurityLevel {
        /// Encrypted in transit; the server can read it. Allows server search, plugins, webhooks.
        Open = "open",
        /// End-to-end encrypted. The server stores only ciphertext. New members can read earlier messages.
        Protected = "protected",
        /// End-to-end encrypted, no guests, bots or federation; new members cannot read earlier messages.
        Confidential = "confidential",
    }
    EventKind {
        /// Readable content (open channels only).
        Message = "message",
        /// End-to-end encrypted content.
        Encrypted = "encrypted",
        /// Change of the encryption group.
        Commit = "commit",
        /// Lets members of an epoch read the epoch before it.
        EpochLink = "epoch_link",
        /// Membership change.
        Membership = "membership",
        /// Name, topic or other settings changed.
        ChannelUpdate = "channel_update",
        /// Content that was removed; the original payload is gone from the server.
        Deleted = "deleted",
    }
}

impl ServerRole {
    /// Outside people and those nobody has vouched for yet.
    pub fn is_limited(self) -> bool {
        self <= Self::Newcomer
    }
}
impl Notify {
    /// Shortest time between two notices.
    pub fn pause(self) -> Option<chrono::Duration> {
        Some(match self {
            Self::Off => return None,
            Self::Direct => chrono::Duration::zero(),
            Self::Hourly => chrono::Duration::hours(1),
            Self::Daily => chrono::Duration::days(1),
            Self::Weekly => chrono::Duration::weeks(1),
        })
    }
}

impl SecurityLevel {
    pub fn is_e2ee(self) -> bool {
        self != Self::Open
    }
}

/// Which algorithms protect encrypted channels on a server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum CryptoProfile {
    /// ML-KEM-768 + X25519 (X-Wing), AES-256-GCM, SHA-384, Ed25519.
    #[default]
    #[serde(rename = "hybrid-pq")]
    HybridPq,
    /// ECDH P-384, AES-256-GCM, SHA-384, ECDSA P-384: BSI TR-02102-1 (2026-01), Table C.1.
    #[serde(rename = "bsi-c1")]
    BsiC1,
}
impl CryptoProfile {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::HybridPq => "hybrid-pq",
            Self::BsiC1 => "bsi-c1",
        }
    }
}
impl std::str::FromStr for CryptoProfile {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        match s {
            "hybrid-pq" => Ok(Self::HybridPq),
            "bsi-c1" => Ok(Self::BsiC1),
            _ => Err(format!("'{s}' is not one of: hybrid-pq, bsi-c1")),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserInfo {
    pub user: UserAddr,
    pub display_name: String,
    pub role: ServerRole,
    #[serde(default)]
    pub deactivated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar: Option<Avatar>,
}

/// What is shown next to a name. Without one, the apps show the initials.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Avatar {
    /// A face that every app draws the same way from this seed.
    Drawn(String),
    /// SHA-256 of a picture that the server keeps.
    Image(String),
}
impl std::fmt::Display for Avatar {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self { Self::Drawn(s) => write!(f, "drawn:{s}"), Self::Image(h) => write!(f, "image:{h}") }
    }
}
impl std::str::FromStr for Avatar {
    type Err = &'static str;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.split_once(':') {
            Some(("drawn", s)) if (1..=32).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric()) => Ok(Self::Drawn(s.into())),
            Some(("image", h)) if h.len() == 64 && h.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) => Ok(Self::Image(h.into())),
            _ => Err("invalid profile picture"),
        }
    }
}
impl Serialize for Avatar {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> { s.collect_str(self) }
}
impl<'de> Deserialize<'de> for Avatar {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> { String::deserialize(d)?.parse().map_err(serde::de::Error::custom) }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeamInfo {
    pub id: TeamId,
    pub name: String,
    pub description: String,
    pub my_role: Option<Role>,
}

/// People who are given access together, managed by the administrators of the server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupInfo {
    pub id: GroupId,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub members: i64,
}
/// A group that has access to a team or channel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupLink {
    pub group: GroupId,
    #[serde(default)]
    pub name: String,
    pub role: Role,
    /// People of the group that the encryption of the channel does not include yet.
    #[serde(default)]
    pub missing: Vec<UserAddr>,
    #[serde(default)]
    pub members: i64,
}
/// Part of a long list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Page<T> {
    pub items: Vec<T>,
    /// How many there are altogether.
    pub total: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Member {
    pub user: UserAddr,
    pub display_name: String,
    pub role: Role,
    #[serde(default)]
    pub bot: bool,
    #[serde(default)]
    pub guest: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar: Option<Avatar>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelInfo {
    pub id: ChannelId,
    /// Server that orders this channel's events.
    pub hub: String,
    pub team: Option<TeamId>,
    pub kind: ChannelKind,
    pub name: String,
    pub topic: String,
    pub visibility: Visibility,
    pub level: SecurityLevel,
    pub federated: bool,
    pub created_by: UserAddr,
    pub created_at: DateTime<Utc>,
    /// Days until messages are erased; `None` keeps them until someone deletes them.
    pub retention_days: Option<u32>,
    pub archived: bool,
    /// Open to people who signed up on their own.
    #[serde(default)]
    pub newcomers: bool,
    /// Apps do not archive the keys: only devices that were there can read a message.
    #[serde(default)]
    pub keys_stay: bool,
    pub last_seq: i64,
    /// Current encryption epoch; `None` until the creator set up encryption.
    pub epoch: Option<u64>,
    /// Everybody in encrypted channels. In large open channels only the reader, the administrators
    /// and people the server mentions for another reason; `member_count` tells how many there are.
    #[serde(default)]
    pub members: Vec<Member>,
    #[serde(default)]
    pub member_count: i64,
    /// People who were asked to join and have not answered. Nobody learns whether somebody declined.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub invited: Vec<Invited>,
}
/// Somebody who was asked to join a conversation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Invited {
    pub user: UserAddr,
    pub display_name: String,
    pub at: DateTime<Utc>,
}

impl ChannelInfo {
    /// Whether [`Self::members`] is only a part.
    pub fn is_partial(&self) -> bool {
        self.member_count > self.members.len() as i64
    }
    /// The conversation of somebody with the welcome bot of this server. Another server could give
    /// its bot the same name, but ours is the only one that greets our people.
    pub fn is_welcome(&self, server: &str) -> bool {
        self.created_by.name() == WELCOME_BOT && self.created_by.server() == server && self.hub == server
    }
    /// The channel with everybody's cards. The server made it and is the only one that writes there.
    pub fn is_community(&self, server: &str) -> bool {
        self.created_by.name() == SYSTEM && self.created_by.server() == server && self.hub == server
    }
    pub fn role_of(&self, user: &UserAddr) -> Option<Role> {
        self.members.iter().find(|m| &m.user == user).map(|m| m.role)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub id: EventId,
    pub channel: ChannelId,
    /// Position in the channel; strictly increasing without gaps.
    pub seq: i64,
    pub kind: EventKind,
    pub sender: UserAddr,
    pub device: Option<DeviceId>,
    pub at: DateTime<Utc>,
    pub payload: serde_json::Value,
}

/// Payload of [`EventKind::Encrypted`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EncryptedPayload {
    pub epoch: u64,
    pub ciphertext: B64,
}

/// Payload of [`EventKind::Commit`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitPayload {
    /// Epoch that this commit creates.
    pub epoch: u64,
    pub commit: B64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub welcome: Option<B64>,
    /// Devices the welcome message is for.
    #[serde(default)]
    pub welcome_for: Vec<DeviceId>,
}

/// Payload of [`EventKind::EpochLink`]: the key of `epoch - 1`, sealed with the key of `epoch`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EpochLinkPayload {
    pub epoch: u64,
    pub sealed: B64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum MembershipPayload {
    Added { user: UserAddr, role: Role },
    Removed { user: UserAddr },
    Role { user: UserAddr, role: Role },
    /// Many at once, for example through a group.
    Several { added: u32, removed: u32, #[serde(default, skip_serializing_if = "Option::is_none")] group: Option<String> },
    /// Somebody lost their keys and started with new ones. Members should check who that is.
    NewKeys { user: UserAddr },
    /// Somebody set up the encryption of the channel anew.
    Renewed,
}
