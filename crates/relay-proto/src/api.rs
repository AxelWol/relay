//! Request and response bodies of the HTTP API.

use crate::*;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// Public facts about a server (`GET /.well-known/relay`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerInfo {
    pub server: String,
    pub display_name: String,
    pub protocol: u32,
    pub crypto_profile: CryptoProfile,
    /// ECDSA P-384 key that signs federation traffic.
    pub federation_key: B64,
    /// Whether people can register without an invitation.
    pub open_registration: bool,
    pub max_upload_bytes: u64,
    pub imprint_url: Option<String>,
    pub privacy_url: Option<String>,
    /// Set when the organisation can recover accounts; clients must show this to the user.
    pub org_recovery: Option<OrgRecoveryInfo>,
    /// People who sign up without an invitation start as newcomers.
    #[serde(default)]
    pub starts_as_newcomer: bool,
    /// Notices about new messages by e-mail are possible.
    #[serde(default)]
    pub email_notices: bool,
    /// A forgotten password can be replaced with a code from an e-mail.
    #[serde(default)]
    pub email_reset: bool,
    /// Teams and channels are created by administrators only.
    #[serde(default)]
    pub teams_by_admins: bool,
    #[serde(default)]
    pub channels_by_admins: bool,
    /// Storage period that new channels start with.
    #[serde(default)]
    pub retention_days: Option<u32>,
    /// The colour of the organisation, already readable.
    #[serde(default)]
    pub colors: Option<Colors>,
    /// Fingerprint of the logo, see `/v1/logo/{hash}`.
    #[serde(default)]
    pub logo: Option<String>,
    /// A bot greets new people and answers questions, see `/v1/welcome`.
    #[serde(default)]
    pub welcome_bot: bool,
    /// People can publish a card about themselves, see `/v1/cards`.
    #[serde(default)]
    pub cards: bool,
}
impl ServerInfo {
    /// The organisation shows itself with its own look, so its name stands where "Relay" would.
    pub fn title(&self) -> &str { if self.colors.is_some() || self.logo.is_some() { &self.display_name } else { "Relay" } }
}

/// What administrators can change while the server runs. `None` means: as in the environment of the
/// server, or the default.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ServerSettings {
    pub display_name: Option<String>,
    /// Main colour, such as `#0b5c6b`.
    pub brand_color: Option<String>,
    pub registration: Option<Registration>,
    /// Newcomers become members after this many days. `None`: an administrator decides.
    pub newcomer_days: Option<u32>,
    /// Every new account joins these groups. Newcomers do so when they become members.
    pub default_groups: Vec<GroupId>,
    /// Only administrators create teams.
    pub teams_by_admins: Option<bool>,
    /// Only administrators create channels. Direct conversations are always possible.
    pub channels_by_admins: Option<bool>,
    /// Storage period that new channels start with.
    pub retention_days: Option<u32>,
    pub max_upload_mb: Option<u32>,
    /// Days without use after which a device has to sign in again.
    pub session_days: Option<u32>,
    pub imprint_url: Option<String>,
    pub privacy_url: Option<String>,
    /// Notices about new messages by e-mail.
    pub email_notices: Option<bool>,
    /// A new password by e-mail.
    pub email_reset: Option<bool>,
    /// A bot greets new people and answers questions from the manual.
    pub welcome_bot: Option<bool>,
    /// What it says first. `{name}` and `{server}` stand for the names. `None`: a short greeting in
    /// the language of the person.
    pub welcome_message: Option<String>,
    /// People can publish a card about themselves in the channel "Community". On unless switched off.
    pub cards: Option<bool>,
    /// Stricter defaults for people who have not chosen for themselves.
    pub privacy: PrivacyChange,
}

/// What a person allows others and the server. The server enforces it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Privacy {
    /// Who can start a conversation with the person. Others can send a request, unless it is nobody.
    pub write_first: Reach,
    /// Who can add the person to channels. Everybody else has to ask.
    pub add_me: Reach,
    /// People of connected servers who know the address find name and picture before they write.
    pub found_elsewhere: bool,
    /// Who sees the profile picture, and that somebody is an administrator.
    pub profile: Audience,
    /// Connected servers with a common channel get the picture.
    pub picture_elsewhere: bool,
    /// Others see that the person is typing.
    pub typing: bool,
    /// E-mails about new messages name the channels that are not encrypted.
    pub mail_names: bool,
}
impl Default for Privacy {
    fn default() -> Self {
        Self { write_first: Reach::Shared, add_me: Reach::Nobody, found_elsewhere: false, profile: Audience::Shared, picture_elsewhere: true, typing: true, mail_names: false }
    }
}
impl Privacy {
    pub fn with(mut self, c: &PrivacyChange) -> Self {
        if let Some(v) = c.write_first { self.write_first = v }
        if let Some(v) = c.add_me { self.add_me = v }
        if let Some(v) = c.found_elsewhere { self.found_elsewhere = v }
        if let Some(v) = c.profile { self.profile = v }
        if let Some(v) = c.picture_elsewhere { self.picture_elsewhere = v }
        if let Some(v) = c.typing { self.typing = v }
        if let Some(v) = c.mail_names { self.mail_names = v }
        self
    }
    /// The stricter of both in every point.
    pub fn strictest(self, o: Self) -> Self {
        Self {
            write_first: self.write_first.max(o.write_first), add_me: self.add_me.max(o.add_me), found_elsewhere: self.found_elsewhere && o.found_elsewhere, profile: self.profile.max(o.profile),
            picture_elsewhere: self.picture_elsewhere && o.picture_elsewhere, typing: self.typing && o.typing, mail_names: self.mail_names && o.mail_names,
        }
    }
}
/// Some of the choices in [`Privacy`]. What is missing stays as it is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PrivacyChange {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub write_first: Option<Reach>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub add_me: Option<Reach>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub found_elsewhere: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile: Option<Audience>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub picture_elsewhere: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub typing: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mail_names: Option<bool>,
}
/// Somebody wants to write to this person or add them to a channel. Nothing is known there about
/// whether the request arrived.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContactRequest {
    /// Identifies the request.
    pub channel: ChannelId,
    /// The server that manages the conversation.
    pub hub: String,
    pub by: UserInfo,
    /// The day the account was created, as its server states it.
    #[serde(default)]
    pub since: Option<DateTime<Utc>>,
    pub kind: ChannelKind,
    /// Name of the channel; empty for a conversation.
    pub name: String,
    pub level: SecurityLevel,
    /// What the person says about themselves. The servers can read it.
    #[serde(default)]
    pub intro: String,
    pub at: DateTime<Utc>,
}
/// Longest introduction in a [`ContactRequest`], in characters.
pub const MAX_INTRO: usize = 200;
/// A change to the account, for the eyes of its owner.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecurityNote {
    pub id: uuid::Uuid,
    pub kind: NoteKind,
    /// For example the name of a device.
    #[serde(default)]
    pub detail: String,
    /// The device where it was done. That one does not need to show it.
    #[serde(default)]
    pub device: Option<DeviceId>,
    pub at: DateTime<Utc>,
}
/// Somebody as [`GET /v1/users/{address}`] shows them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    pub user: UserInfo,
    /// The day the account was created. Only for people of the same server.
    #[serde(default)]
    pub since: Option<DateTime<Utc>>,
}
/// Facts about the server for people who want to know where their data is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageFacts {
    /// Connected servers. They get the channels their people are in.
    pub connected: Vec<String>,
    pub audit_days: i32,
    pub session_days: i32,
    /// Bytes this person has uploaded, and how many they may.
    pub used_bytes: i64,
    pub max_bytes: i64,
}
impl ServerSettings {
    pub fn check(&self) -> Result<(), &'static str> {
        let within = |v: Option<u32>, min, max| v.is_none_or(|v| (min..=max).contains(&v));
        let url = |u: &Option<String>| u.as_ref().is_none_or(|u| u.len() <= 500 && (u.starts_with("https://") || u.starts_with("http://")) && !u.contains(char::is_whitespace));
        if self.display_name.as_ref().is_some_and(|n| n.trim().is_empty() || n.chars().count() > 80) {
            return Err("the name has 1 to 80 characters");
        }
        if self.brand_color.as_ref().is_some_and(|c| Colors::from(c).is_none()) {
            return Err("a colour looks like #0b5c6b");
        }
        if !within(self.newcomer_days, 1, 3650) || !within(self.retention_days, 1, 36500) {
            return Err("the number of days is out of range");
        }
        if !within(self.max_upload_mb, 1, 10_000) {
            return Err("files can have 1 to 10000 MB");
        }
        if !within(self.session_days, 1, 365) {
            return Err("devices stay signed in for 1 to 365 days");
        }
        if self.welcome_message.as_ref().is_some_and(|m| m.trim().is_empty() || m.chars().count() > 4000) {
            return Err("the welcome message has 1 to 4000 characters");
        }
        if Privacy::default().with(&self.privacy).strictest(Privacy::default()) != Privacy::default().with(&self.privacy) {
            return Err("defaults for privacy can only be stricter than usual");
        }
        if !url(&self.imprint_url) || !url(&self.privacy_url) {
            return Err("addresses start with https://");
        }
        Ok(())
    }
}

/// Somebody as administrators see them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountInfo {
    #[serde(flatten)]
    pub info: UserInfo,
    pub created_at: DateTime<Utc>,
    pub last_seen: Option<DateTime<Utc>>,
    pub totp: bool,
    pub groups: Vec<String>,
}
/// Selects accounts in a long list.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Filter {
    pub q: String,
    pub role: Option<ServerRole>,
    pub blocked: Option<bool>,
    pub group: Option<GroupId>,
    pub offset: i64,
    pub limit: Option<i64>,
}
/// Whom an administrative action is for: named people, or everybody a filter finds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Whom {
    Users(Vec<UserAddr>),
    All(Filter),
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum AccountAction {
    Role { role: ServerRole },
    Block,
    Unblock,
    SignOut,
    ResetTotp,
    Join { group: GroupId },
    Leave { group: GroupId },
}

/// Somebody proves with a code from an e-mail who they are, and starts with new keys.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResetRequest {
    pub username: String,
    pub code: String,
    #[serde(default)]
    pub totp: Option<String>,
    #[serde(flatten)]
    pub keys: FreshKeys,
    #[serde(default)]
    pub cookie: bool,
}
/// A new account key with everything that belongs to it, for an account that exists.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FreshKeys {
    pub credentials: Vec<CredentialSetup>,
    pub identity_key: B64,
    pub sealed_identity: B64,
    #[serde(default)]
    pub org_recovery: Option<B64>,
    pub device: DeviceSetup,
}
/// Somebody replaces all keys of their account because a device was stolen. Whoever has that device
/// is signed in, too, and may know the password. So it takes the recovery code or the key file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NewIdentity {
    pub kind: CredentialKind,
    pub auth_key: B64,
    #[serde(default)]
    pub totp: Option<String>,
    #[serde(flatten)]
    pub keys: FreshKeys,
    #[serde(default)]
    pub cookie: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrgRecoveryInfo {
    pub public_key: B64,
    pub threshold: u8,
    pub shares: u8,
}

/// Argon2id settings used on the client.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct KdfParams {
    pub m_kib: u32,
    pub t: u32,
    pub p: u32,
}
impl Default for KdfParams {
    /// RFC 9106, second recommended option (64 MiB, three passes).
    fn default() -> Self {
        Self { m_kib: 64 * 1024, t: 3, p: 1 }
    }
}
impl KdfParams {
    /// A malicious server must not be able to talk a client into weak settings.
    pub fn acceptable(&self) -> bool {
        self.m_kib >= 32 * 1024 && self.m_kib <= 1024 * 1024 && (2..=20).contains(&self.t) && (1..=4).contains(&self.p)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CredentialKind {
    Password,
    Passkey,
    RecoveryCode,
    /// Secret inside a key file that the person keeps.
    KeyFile,
}
impl CredentialKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Password => "password",
            Self::Passkey => "passkey",
            Self::RecoveryCode => "recovery_code",
            Self::KeyFile => "key_file",
        }
    }
}
impl std::str::FromStr for CredentialKind {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        match s {
            "password" => Ok(Self::Password),
            "passkey" => Ok(Self::Passkey),
            "recovery_code" => Ok(Self::RecoveryCode),
            "key_file" => Ok(Self::KeyFile),
            _ => Err(format!("unknown credential kind '{s}'")),
        }
    }
}

/// One way to sign in. Each unlocks the same account key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CredentialSetup {
    pub kind: CredentialKind,
    /// Human-readable name, or the WebAuthn credential id for passkeys.
    pub label: String,
    pub salt: B64,
    pub kdf: KdfParams,
    /// Proves knowledge of the secret to the server; useless for decryption.
    pub auth_key: B64,
    /// The account key, sealed with a key the server never sees.
    pub sealed_account_key: B64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RegisterRequest {
    pub username: String,
    pub display_name: String,
    #[serde(default)]
    pub invite: Option<String>,
    /// Such as `de`. For everything the server writes to this person.
    #[serde(default)]
    pub language: Option<String>,
    pub credentials: Vec<CredentialSetup>,
    pub identity_key: B64,
    /// Private identity key, sealed with the account key.
    pub sealed_identity: B64,
    #[serde(default)]
    pub org_recovery: Option<B64>,
    pub device: DeviceSetup,
    #[serde(default)]
    pub cookie: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceSetup {
    pub id: DeviceId,
    pub name: String,
    pub certificate: DeviceCertificate,
}

/// Body of a request to delete a message. Optional: without it, others see that nobody signed for it.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DeleteMessage {
    /// A sealed [`crate::Deletion`]. In encrypted channels only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proof: Option<EncryptedPayload>,
}

/// Statement by the account's identity key that a device belongs to the account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceCertificate {
    pub user: UserAddr,
    pub device: DeviceId,
    pub device_key: B64,
    pub identity_key: B64,
    pub signature: B64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PreloginRequest {
    pub username: String,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PreloginResponse {
    pub credentials: Vec<PreloginCredential>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreloginCredential {
    pub kind: CredentialKind,
    pub label: String,
    pub salt: B64,
    pub kdf: KdfParams,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoginRequest {
    pub username: String,
    pub kind: CredentialKind,
    pub auth_key: B64,
    #[serde(default)]
    pub totp: Option<String>,
    pub device_name: String,
    /// Browsers ask for an HttpOnly cookie instead of a readable token.
    #[serde(default)]
    pub cookie: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionResponse {
    pub user: UserInfo,
    /// Bearer token; absent when a cookie was requested.
    pub token: Option<String>,
    pub sealed_account_key: B64,
    pub sealed_identity: B64,
    pub identity_key: B64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceInfo {
    pub id: DeviceId,
    pub name: String,
    pub created_at: DateTime<Utc>,
    pub last_seen: DateTime<Utc>,
    pub current: bool,
}

/// Fresh single-use keys that let others add this device to a channel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KeyPackageUpload {
    pub packages: Vec<B64>,
    /// Reusable fallback for when the single-use ones run out.
    pub last_resort: Option<B64>,
    /// Throw away earlier ones, whose secret halves this device no longer has.
    #[serde(default)]
    pub replace: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClaimedKeys {
    pub user: UserAddr,
    pub identity_key: B64,
    pub devices: Vec<ClaimedDevice>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClaimedDevice {
    pub device: DeviceId,
    pub key_package: B64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateTeam {
    pub name: String,
    #[serde(default)]
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateChannel {
    pub team: Option<TeamId>,
    pub kind: ChannelKind,
    pub name: String,
    #[serde(default)]
    pub topic: String,
    pub visibility: Visibility,
    pub level: SecurityLevel,
    #[serde(default)]
    pub federated: bool,
    /// The other person or people of a direct conversation.
    #[serde(default)]
    pub members: Vec<UserAddr>,
    /// Lets people in who signed up on their own. Public channels only.
    #[serde(default)]
    pub newcomers: bool,
    /// Apps do not archive the keys: only devices that were there can read a message. Sealed letters
    /// only.
    #[serde(default)]
    pub keys_stay: bool,
    /// For people who have to be asked first: who is writing. The servers can read it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub intro: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UpdateChannel {
    pub name: Option<String>,
    pub topic: Option<String>,
    pub archived: Option<bool>,
    #[serde(default)]
    pub newcomers: Option<bool>,
    /// Whether people of connected servers may take part.
    #[serde(default)]
    pub federated: Option<bool>,
    /// `Some(None)` keeps messages forever.
    #[serde(default, skip_serializing_if = "Option::is_none", with = "double_option")]
    pub retention_days: Option<Option<u32>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JoinChannel {
    /// The server that manages the channel, as given when it was found.
    pub hub: String,
}
/// Public channels of connected servers.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FoundElsewhere {
    pub channels: Vec<ChannelInfo>,
    /// Servers that did not answer in time.
    pub silent: Vec<String>,
}

mod double_option {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    pub fn serialize<S: Serializer>(v: &Option<Option<u32>>, s: S) -> Result<S::Ok, S::Error> {
        v.as_ref().and_then(|x| x.as_ref()).serialize(s)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Option<u32>>, D::Error> {
        Option::<u32>::deserialize(d).map(Some)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MemberChange {
    pub user: UserAddr,
    /// `None` removes the person.
    pub role: Option<Role>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SendEvent {
    Message { id: EventId, content: Content },
    Encrypted {
        id: EventId,
        #[serde(flatten)]
        payload: EncryptedPayload,
        /// Files that belong to the message, so that deleting it deletes them too.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        blobs: Vec<BlobId>,
    },
    EpochLink { id: EventId, #[serde(flatten)] payload: EpochLinkPayload },
}
impl SendEvent {
    pub fn id(&self) -> EventId {
        match self {
            Self::Message { id, .. } | Self::Encrypted { id, .. } | Self::EpochLink { id, .. } => *id,
        }
    }
}

/// A new encryption epoch, applied together with the membership change it implements.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PostCommit {
    /// Epoch the commit builds on; `None` sets up encryption for a new channel.
    pub base_epoch: Option<u64>,
    #[serde(flatten)]
    pub payload: CommitPayload,
    /// Public state that lets a member's further devices join on their own.
    pub group_info: B64,
    #[serde(default)]
    pub link: Option<B64>,
    #[serde(default)]
    pub members: Vec<MemberChange>,
    /// Sets up the encryption anew, because nobody can use the old group any more. The commit is
    /// empty then, and the epoch may be any later one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub renew: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GroupInfoResponse {
    pub epoch: u64,
    pub group_info: B64,
}

/// An epoch key sealed for the user's own other devices.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VaultEntry {
    pub channel: ChannelId,
    pub epoch: u64,
    pub sealed: B64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SetAvatar {
    None,
    Drawn { seed: String },
    Image { data: B64 },
}

/// Personal settings, sealed with the account key.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SealedPreferences {
    /// Grows by one with every change. Whoever stores a version must have seen the one before.
    pub version: i64,
    pub sealed: Option<B64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncResponse {
    /// Pass back as `since`. The server answers as soon as anything differs.
    pub cursor: String,
    /// Name and role, which administrators can change at any time.
    pub me: UserInfo,
    /// Rules and limits of the server, for the same reason.
    pub server: ServerInfo,
    pub channels: Vec<ChannelState>,
    #[serde(default)]
    pub notify: DefaultNotify,
    /// Version of the personal settings.
    #[serde(default)]
    pub preferences: i64,
    pub typing: Vec<Typing>,
    /// Changes when the server was restored from a backup and may know less than its clients.
    #[serde(default)]
    pub restored: Option<String>,
    #[serde(default)]
    pub privacy: Privacy,
    /// Waiting for an answer of this person.
    #[serde(default)]
    pub requests: Vec<ContactRequest>,
    /// Addresses of people and names of servers.
    #[serde(default)]
    pub blocked: Vec<String>,
    /// Changes to the account that its owner has not confirmed yet.
    #[serde(default)]
    pub notes: Vec<SecurityNote>,
    /// This device should send new keys for being added to conversations.
    #[serde(default)]
    pub needs_keys: bool,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelState {
    pub id: ChannelId,
    pub last_seq: i64,
    /// Newest event that carries content; compare with `read_seq` to find unread channels.
    pub message_seq: i64,
    pub read_seq: i64,
    /// Grows with every change of settings or membership.
    pub version: i64,
    /// Own choice for this conversation; `None` follows the choice for all.
    #[serde(default)]
    pub notify: ChannelNotify,
    /// The epoch this channel had when the server was restored from a backup.
    #[serde(default)]
    pub restored_epoch: Option<u64>,
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChannelNotify {
    pub app: Option<Notify>,
    pub mail: Option<Notify>,
}
/// What applies to conversations without a choice of their own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DefaultNotify {
    pub app: Notify,
    pub mail: Notify,
}
impl Default for DefaultNotify {
    fn default() -> Self {
        Self { app: Notify::Direct, mail: Notify::Off }
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Typing {
    pub channel: ChannelId,
    pub user: UserAddr,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SearchHit {
    pub event: Event,
    pub channel_name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Report {
    /// Missing if the report is about a person.
    #[serde(default)]
    pub channel: Option<ChannelId>,
    #[serde(default)]
    pub event: Option<EventId>,
    /// Whom the report is about.
    #[serde(default)]
    pub accused: Option<UserAddr>,
    pub reason: String,
    /// Decrypted text, only if the reporting person chose to include it.
    #[serde(default)]
    pub excerpt: Option<String>,
    /// More messages, in channels whose content the server knows.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub events: Vec<EventId>,
    /// Messages with the signatures of whoever wrote them, so that the server can check them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence: Vec<Evidence>,
}
/// An encrypted message, opened by somebody who reports it. The signature shows who wrote it; the
/// key of the conversation is not part of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Evidence {
    pub event: EventId,
    pub epoch: u64,
    /// The content exactly as signed.
    pub content: String,
    pub certificate: DeviceCertificate,
    pub signature: B64,
}
/// A reported message as administrators see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reported {
    pub event: EventId,
    pub text: String,
    /// The server has checked the signature, or stores the message itself.
    pub proven: bool,
}
/// Most messages in one report.
pub const MAX_EVIDENCE: usize = 20;

/// Every error answer has this shape. `code` is stable; `message` is for people.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiError {
    pub code: ErrorCode,
    pub message: String,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    BadRequest,
    Unauthorized,
    TotpRequired,
    Forbidden,
    NotFound,
    Conflict,
    /// Access that comes from a group cannot be changed for one person.
    ByGroup,
    /// A code from an e-mail or an app is wrong or too old.
    WrongCode,
    /// The person has to prove again who they are, see `POST /v1/me/confirm`.
    ConfirmNeeded,
    /// The encryption epoch moved on; sync and try again.
    StaleEpoch,
    TooLarge,
    /// The files of the person take up all the space they may use.
    StorageFull,
    RateLimited,
    /// Too many people today with whom the person has nothing in common.
    TooManyPeople,
    PeerUnavailable,
    Internal,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weak_kdf_parameters_are_refused() {
        assert!(KdfParams::default().acceptable());
        assert!(!KdfParams { m_kib: 8, t: 1, p: 1 }.acceptable());
        assert!(!KdfParams { m_kib: u32::MAX, t: 3, p: 1 }.acceptable());
    }

    #[test]
    fn retention_distinguishes_unchanged_from_forever() {
        let unchanged: UpdateChannel = serde_json::from_str("{}").unwrap();
        let forever: UpdateChannel = serde_json::from_str(r#"{"retention_days":null}"#).unwrap();
        let days: UpdateChannel = serde_json::from_str(r#"{"retention_days":30}"#).unwrap();
        assert_eq!((unchanged.retention_days, forever.retention_days, days.retention_days), (None, Some(None), Some(Some(30))));
        assert_eq!(serde_json::to_value(&forever).unwrap()["retention_days"], serde_json::Value::Null);
        assert!(serde_json::to_value(&unchanged).unwrap().get("retention_days").is_none());
    }

    #[test]
    fn send_event_wire_format_is_stable() {
        let id = EventId::new();
        let e = SendEvent::Encrypted { id, payload: EncryptedPayload { epoch: 7, ciphertext: B64(vec![1]) }, blobs: vec![] };
        let v = serde_json::to_value(&e).unwrap();
        assert_eq!((v["kind"].as_str(), v["epoch"].as_u64(), v["ciphertext"].as_str()), (Some("encrypted"), Some(7), Some("AQ")));
        assert_eq!(serde_json::from_value::<SendEvent>(v).unwrap(), e);
    }
}
