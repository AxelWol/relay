// The data that crates/relay-client hands to user interfaces (view.rs, relay-proto).

export type ServerRole = 'guest' | 'bot' | 'member' | 'admin';
export type Role = 'reader' | 'member' | 'admin';
export type Level = 'open' | 'protected' | 'confidential';
export type Visibility = 'private' | 'team' | 'public';

export interface UserInfo { user: string; display_name: string; role: ServerRole; deactivated: boolean }
export interface Member { user: string; display_name: string; role: Role; bot: boolean; guest: boolean }
export interface TeamInfo { id: string; name: string; description: string; my_role: Role | null }
export interface OrgRecovery { threshold: number; shares: number }
export interface ServerInfo {
  server: string; display_name: string; crypto_profile: string; open_registration: boolean; max_upload_bytes: number;
  imprint_url: string | null; privacy_url: string | null; org_recovery: OrgRecovery | null;
}
export interface ChannelInfo {
  id: string; hub: string; team: string | null; kind: 'channel' | 'direct'; name: string; topic: string; visibility: Visibility; level: Level;
  federated: boolean; retention_days: number | null; archived: boolean; members: Member[];
}
export interface Can { post: boolean; add: boolean; remove: boolean; settings: boolean; moderate: boolean }
export interface ChannelView {
  id: string; title: string; info: ChannelInfo; my_role: Role | null; unread: number; mentions: number; typing: string[];
  waiting: boolean; can_read: string[]; can: Can; other_servers: string[];
}
export interface Snapshot { me: UserInfo; server: ServerInfo; channels: ChannelView[] }
export interface Attachment { blob: string; server: string; name: string; mime: string; size: number; key?: string | null; alt?: string | null }
export interface Reaction { emoji: string; users: string[]; mine: boolean }
export interface Span { style: 'text' | 'bold' | 'italic' | 'code' | 'code_block' | 'link' | 'mention'; text: string }
export type System =
  | { kind: 'added' | 'removed'; user: string } | { kind: 'joined' | 'left' } | { kind: 'role'; user: string; role: Role } | { kind: 'settings'; name: string };
export interface Message {
  id: string; seq: number; at: string; sender: string; sender_name: string; via: string | null; bot: boolean; mine: boolean; body: string; spans: Span[];
  edited: boolean; reply_to: string | null; mentions_me: boolean; attachments: Attachment[]; reactions: Reaction[];
  state: 'ok' | 'sending' | 'deleted' | 'no_key' | 'forged' | 'identity_changed'; system: System | null;
}
export interface Timeline { messages: Message[]; has_older: boolean }
export interface SearchResult { channel: string; channel_title: string; id: string; at: string; sender_name: string; body: string }
export interface Person { user: string; known: boolean; verified: boolean; safety_number: string | null }
export interface Device { id: string; name: string; last_seen: string; current: boolean }
export interface Me { user: UserInfo; totp: boolean; org_recovery: boolean }
export interface Method { kind: 'password' | 'recovery_code' | 'passkey'; label: string; salt: string }
export type Content =
  | { type: 'text'; body: string; reply_to?: string; mentions?: string[]; attachments?: Attachment[] }
  | { type: 'edit'; target: string; body: string } | { type: 'reaction'; target: string; emoji: string; remove: boolean };
export interface NewChannel {
  kind: 'channel' | 'direct'; team: string | null; name: string; topic: string; visibility: Visibility; level: Level; federated: boolean; members: string[];
}
export type SecretKind = Method['kind'];

/** Types that are safe to show inside the page; same list as `is_inline_safe` in relay-proto. */
export const INLINE = new Set(['image/png', 'image/jpeg', 'image/gif', 'image/webp', 'image/avif', 'video/mp4', 'video/webm', 'video/ogg',
  'audio/mpeg', 'audio/ogg', 'audio/mp4', 'audio/webm', 'audio/wav', 'audio/flac']);
