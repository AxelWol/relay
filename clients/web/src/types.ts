// The data that crates/relay-client hands to user interfaces (view.rs, relay-proto).

export type ServerRole = 'guest' | 'newcomer' | 'bot' | 'member' | 'admin';
export type Notify = 'off' | 'direct' | 'hourly' | 'daily' | 'weekly';
export type Role = 'reader' | 'member' | 'admin';
export type Level = 'open' | 'protected' | 'confidential';
export type Visibility = 'private' | 'team' | 'public';

export interface UserInfo { user: string; display_name: string; role: ServerRole; deactivated: boolean; avatar?: string | null }
export interface Member { user: string; display_name: string; role: Role; bot: boolean; guest: boolean; avatar?: string | null }
export interface TeamInfo { id: string; name: string; description: string; my_role: Role | null }
export interface Page<T> { items: T[]; total: number }
export interface GroupInfo { id: string; name: string; description: string; members: number }
export interface GroupLink { group: string; name: string; role: Role; missing: string[]; members: number }
export interface OrgRecovery { threshold: number; shares: number }
export interface ServerInfo {
  server: string; display_name: string; crypto_profile: string; open_registration: boolean; max_upload_bytes: number;
  imprint_url: string | null; privacy_url: string | null; org_recovery: OrgRecovery | null;
  starts_as_newcomer: boolean; email_notices: boolean; email_reset: boolean; teams_by_admins: boolean; channels_by_admins: boolean; retention_days: number | null; welcome_bot: boolean; cards: boolean;
  colors?: { light: string; dark: string } | null; logo?: string | null;
}
export interface ChannelInfo {
  id: string; hub: string; team: string | null; kind: 'channel' | 'direct'; name: string; topic: string; visibility: Visibility; level: Level;
  federated: boolean; retention_days: number | null; archived: boolean; newcomers: boolean;
  /** Devices do not archive the keys. */
  keys_stay: boolean;
  /** In large open channels only a part; `member_count` tells how many there are. */
  members: Member[]; member_count: number;
  /** Asked, but without an answer so far. Missing if there is nobody. */
  invited?: { user: string; display_name: string; at: string }[];
}
export type Reach = 'everybody' | 'shared' | 'nobody';
/** What others and the server may do. The server enforces it. */
export interface Privacy { write_first: Reach; add_me: Reach; found_elsewhere: boolean; profile: 'everybody' | 'shared'; picture_elsewhere: boolean; typing: boolean; mail_names: boolean }
/** Something to know about a person before trusting them. */
export type Hint = { kind: 'first_contact' } | { kind: 'young'; days: number } | { kind: 'elsewhere'; server: string } | { kind: 'same_name'; name: string; user: string };
export type Warning = 'money' | 'code' | 'link' | 'bank' | 'program';
export interface ContactRequest {
  request: { channel: string; hub: string; by: UserInfo; since: string | null; kind: 'channel' | 'direct'; name: string; level: Level; intro: string; at: string };
  hints: Hint[]; common: string[];
}
export interface SecurityNote { id: string; kind: string; detail: string; device: string | null; at: string }
export interface Profile { user: UserInfo; since: string | null }
export interface StorageFacts { connected: string[]; audit_days: number; session_days: number; used_bytes: number; max_bytes: number }
export interface Can { post: boolean; add: boolean; remove: boolean; settings: boolean; moderate: boolean; readmit: boolean; renew: boolean }
export interface ChannelView {
  id: string; title: string; info: ChannelInfo; my_role: Role | null; unread: number; mentions: number; typing: string[];
  waiting: boolean; can_read: string[]; can: Can; other_servers: string[];
  /** Closed for everybody, or put away by this person. */
  archived: boolean;
  /** The conversation with the welcome bot. */
  bot: boolean;
  /** The channel with the cards of everybody. */
  community: boolean;
  /** Everything after this position is new. It moves on when somebody reads. */
  read_seq: number; notify: { app: Notify | null; mail: Notify | null }; new_keys: string[];
  /** Can read, although nobody this device knows has added them. Nothing is sent until somebody checks them. */
  strangers: string[];
  /** Can read, but are not on the member list. */
  unlisted: string[];
  /** Have another security key than the one this device knows. */
  changed: string[];
  /** The server says that the channel is less protected than this device remembers. */
  level_changed: boolean;
  /** Signs that not everybody sees the same conversation, until somebody has looked into them. */
  doubts: { kind: Doubt; user: string | null }[];
  /** The encryption has to be set up anew. */
  broken: boolean;
  /** In a private conversation: what to know about the other person. */
  hints: Hint[];
  /** A conversation with nobody but blocked people. */
  blocked: boolean;
}
export type Doubt = 'missing' | 'order' | 'differs' | 'changed';
/** A conversation with people or with the welcome bot. Everything else is a channel. */
export const isChat = (c: ChannelView) => c.info.kind === 'direct' || c.bot;
export interface Snapshot { me: UserInfo; server: ServerInfo; channels: ChannelView[]; notify: DefaultNotify; prefs: Prefs; newest: string[]; privacy: Privacy; requests: ContactRequest[]; blocked: string[]; notes: SecurityNote[] }
export interface Category { id: string; name: string; channels: string[] }
/** Personal settings, the same on all devices of a person. */
export interface Prefs { favourites: string[]; categories: Category[]; archived: string[]; theme: string | null; language: string | null; newest: number | null; folded: string[];
  /** Remove place, time and device from files; on until somebody switches it off. */
  strip: boolean | null;
  /** What loads by itself. Nothing chosen: `contacts`. */
  media: Media | null; server_search: boolean | null }
export type Media = 'always' | 'wifi' | 'contacts' | 'tap';
export type Change =
  | { kind: 'favourite' | 'archive'; channel: string; on: boolean } | { kind: 'category'; id: string; name: string } | { kind: 'remove_category'; id: string }
  | { kind: 'move_category'; id: string; to: number } | { kind: 'sort'; channel: string; category: string | null } | { kind: 'theme'; theme: string }
  | { kind: 'language'; language: string } | { kind: 'newest'; count: number }
  | { kind: 'fold'; group: string; on: boolean } | { kind: 'strip' | 'server_search'; on: boolean } | { kind: 'media'; when: Media };
export interface Backup { name: string; messages: number; files: number; missing: number; data: Uint8Array }
export interface DefaultNotify { app: Notify; mail: Notify }
export interface Notice { channel: string; title: string; count: number }
export interface Attachment { blob: string; server: string; name: string; mime: string; size: number; key?: string | null; alt?: string | null }
export interface Reaction { emoji: string; users: string[]; mine: boolean }
export interface Span { style: 'text' | 'code' | 'link' | 'mention'; bold: boolean; italic: boolean; text: string }
export type Block = { kind: 'text'; spans: Span[] } | { kind: 'heading'; size: number; depth: number; spans: Span[] } | { kind: 'list'; start: number | null; items: Span[][] } | { kind: 'code'; text: string };
export type System =
  | { kind: 'added' | 'removed'; user: string } | { kind: 'joined' | 'left' } | { kind: 'role'; user: string; role: Role } | { kind: 'settings'; name: string }
  | { kind: 'several'; added: number; removed: number; group: string | null } | { kind: 'new_keys'; user: string } | { kind: 'renewed' | 'changed' }
  | { kind: 'missing' | 'order' | 'differs'; user: string | null };
export interface Message {
  id: string; seq: number; at: string; sender: string; sender_name: string; sender_avatar: string | null; via: string | null; bot: boolean; mine: boolean; body: string; blocks: Block[];
  edited: boolean; reply_to: string | null;
  /** First message of the thread this one belongs to. */
  thread: string | null; answers: number; last_answer: string | null; mentions_me: boolean; attachments: Attachment[]; reactions: Reaction[];
  state: 'ok' | 'sending' | 'deleted' | 'no_key' | 'forged' | 'identity_changed'; system: System | null;
  /** Why a deleted message of an encrypted conversation is gone. */
  gone: { kind: 'deleted' | 'expired' | 'unsigned' } | { kind: 'by'; user: string } | null;
  /** What the clock of the sender said, if the server says something else. */
  written: string | null;
  /** From somebody this person has blocked. */
  hidden: boolean;
  /** From a contact: pictures and films may load by themselves. */
  trusted: boolean;
  warnings: Warning[];
}
export interface Timeline { messages: Message[]; has_older: boolean }
export interface SearchResult { channel: string; channel_title: string; archived: boolean; id: string; at: string; sender_name: string; body: string }
export interface Person { user: string; known: boolean; verified: boolean; safety_number: string | null }
export interface Device { id: string; name: string; last_seen: string; current: boolean }
export interface Me { user: UserInfo; totp: boolean; org_recovery: boolean }
export interface Method { kind: 'password' | 'recovery_code' | 'passkey' | 'key_file'; label: string; salt: string }
export interface EarlierKeys { id: string; at: string; methods: Method[] }
export interface MailSettings { address: string | null; waiting: boolean; language: string; notify: DefaultNotify }
export type Content =
  | { type: 'text'; body: string; reply_to?: string; mentions?: string[]; attachments?: Attachment[] }
  | { type: 'edit'; target: string; body: string } | { type: 'reaction'; target: string; emoji: string; remove: boolean };
export interface NewChannel {
  kind: 'channel' | 'direct'; team: string | null; name: string; topic: string; visibility: Visibility; level: Level; federated: boolean; members: string[]; newcomers?: boolean; keys_stay?: boolean;
  /** For people who do not know this person yet. The servers can read it. */
  intro?: string;
}

// ---- Administration ----
export interface Settings {
  display_name: string | null; brand_color: string | null; registration: 'invite' | 'newcomer' | 'member' | null; newcomer_days: number | null; default_groups: string[];
  teams_by_admins: boolean | null; channels_by_admins: boolean | null; retention_days: number | null; max_upload_mb: number | null; session_days: number | null;
  imprint_url: string | null; privacy_url: string | null; email_notices: boolean | null; email_reset: boolean | null;
  welcome_bot: boolean | null; welcome_message: string | null;
  /** On until somebody switches it off. */
  cards: boolean | null;
  /** Stricter defaults for everybody. */
  privacy: Partial<Privacy>;
}
export interface ReportRow {
  id: string; reporter: string; channel: string | null; event: string | null; accused: string; reason: string; excerpt: string | null; messages: { event: string; text: string; proven: boolean }[]; created_at: string;
}
export interface Account extends UserInfo { created_at: string; last_seen: string | null; totp: boolean; groups: string[] }
export interface TeamRow { id: string; name: string; description: string; members: number; channels: number }
export interface ChannelRow {
  id: string; hub: string; name: string; team: string | null; visibility: Visibility; level: Level; archived: boolean; newcomers: boolean; members: number; admins: number; events: number;
}
export interface AuditEntry { id: number; at: string; actor: string; action: string; target: string; detail: unknown }
export interface Overview {
  version: string; newcomers: number; reports: number; crypto_profile: string; mail: string | null; last_backup: { at: string; bytes: number } | null;
  stats: { users: number; teams: number; channels: number; encrypted_channels: number; files: number; file_bytes: number; peers: number };
}
export type SecretKind = Method['kind'];

/** Types that are safe to show inside the page; same list as `is_inline_safe` in relay-proto. */
export const INLINE = new Set(['image/png', 'image/jpeg', 'image/gif', 'image/webp', 'image/avif', 'video/mp4', 'video/webm', 'video/ogg',
  'audio/mpeg', 'audio/ogg', 'audio/mp4', 'audio/webm', 'audio/wav', 'audio/flac']);

export type ContactKind = 'email' | 'phone' | 'web';
export interface Contact { kind: ContactKind; private?: boolean; value: string }
export const OPEN_TO = ['questions', 'projects', 'mentoring', 'exchange'] as const;
/** The same list as in relay-proto: ISO 639 codes, `sgn` is sign language. */
export const CARD_LANGUAGES = 'ar bg bs cs da de el en es et fa fi fr ga he hi hr hu is it ja ko lt lv mk mt nb nl pl pt ro ru sgn sk sl sq sr sv tr uk ur zh'.split(' ');
/** What somebody publishes about themselves. What is empty is missing. */
export interface Card {
  headline?: string; pronouns?: string; about?: string; organization?: string; unit?: string; position?: string; city?: string; country?: string;
  skills?: string[]; interests?: string[]; languages?: string[]; open_to?: (typeof OPEN_TO)[number][]; contacts?: Contact[];
}
export interface CardEntry { user: string; display_name: string; avatar?: string | null; card: Card; updated_at: string }
export interface MyCard { card: Card; published: boolean; updated_at: string }
export interface Count { value: string; count: number }
export interface CardFilters { organizations: Count[]; places: Count[]; skills: Count[]; languages: Count[]; open_to: Count[] }
