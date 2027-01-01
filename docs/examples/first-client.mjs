// A complete small client for open channels, written only from docs/api.md. No libraries.
//
//   node docs/examples/first-client.mjs http://127.0.0.1:8080 [invitation]
//
// It signs up a new person, so use it with a throw-away server (see docs/api.md). Needs Node.js
// 24.7 or newer. Real clients also store their keys safely and do not print recovery codes.

import * as c from 'node:crypto';
import { pathToFileURL } from 'node:url';

// ---- Notation ----

export const b64 = (b) => Buffer.from(b).toString('base64').replaceAll('=', '');
export const bytes = (s) => Buffer.from(s, 'base64');
const sha = (name, ...parts) => c.createHash(name).update(Buffer.concat(parts.map((p) => Buffer.from(p)))).digest();
const u32 = (n) => { const b = Buffer.alloc(4); b.writeUInt32BE(n); return b; };
export const u64 = (n) => { const b = Buffer.alloc(8); b.writeBigUInt64BE(BigInt(n)); return b; };
export const uuid = (s) => Buffer.from(s.replaceAll('-', ''), 'hex');
export const encode = (...fields) => Buffer.concat(fields.flatMap((f) => [u32(Buffer.from(f).length), Buffer.from(f)]));
export const hkdf = (salt, secret, info, n = 32) => Buffer.from(c.hkdfSync('sha384', secret, salt, info, n));
export const derive = (key, purpose) => hkdf('', key, purpose);

const sealKeys = (key, salt) => { const k = hkdf(salt, key, 'relay seal v1', 76); return [k.subarray(0, 32), k.subarray(32, 44), k.subarray(44)]; };
export function seal(key, context, plain) {
  const salt = c.randomBytes(32);
  const [aes, nonce, commitment] = sealKeys(key, salt);
  const g = c.createCipheriv('aes-256-gcm', aes, nonce).setAAD(encode(...context));
  return Buffer.concat([salt, commitment, g.update(plain), g.final(), g.getAuthTag()]);
}
export function open(key, context, sealed) {
  const [aes, nonce, commitment] = sealKeys(key, sealed.subarray(0, 32));
  if (sealed.length < 80 || !c.timingSafeEqual(commitment, sealed.subarray(32, 64))) throw new Error('wrong key');
  const g = c.createDecipheriv('aes-256-gcm', aes, nonce).setAAD(encode(...context)).setAuthTag(sealed.subarray(-16));
  return Buffer.concat([g.update(sealed.subarray(64, -16)), g.final()]);
}

// ---- Signatures: Ed25519 or ECDSA P-384, as the server's crypto_profile says ----

const jwk = (curve, pub, priv) => ({
  kty: curve === 'Ed25519' ? 'OKP' : 'EC', crv: curve,
  ...(curve === 'Ed25519' ? { x: pub.toString('base64url') } : { x: pub.subarray(1, 49).toString('base64url'), y: pub.subarray(49).toString('base64url') }),
  ...(priv ? { d: priv.toString('base64url') } : {}),
});
const curve = (profile) => (profile === 'bsi-c1' ? 'P-384' : 'Ed25519');
export function newKeyPair(profile) {
  const k = (profile === 'bsi-c1' ? c.generateKeyPairSync('ec', { namedCurve: 'P-384' }) : c.generateKeyPairSync('ed25519')).privateKey.export({ format: 'jwk' });
  const part = (x) => Buffer.from(x, 'base64url');
  return { private: part(k.d), public: profile === 'bsi-c1' ? Buffer.concat([Buffer.from([4]), part(k.x), part(k.y)]) : part(k.x) };
}
const signed = (purpose, fields) => Buffer.concat([encode('relay signature v1', purpose), encode(...fields)]);
const hash = (profile) => (profile === 'bsi-c1' ? 'sha384' : null); // ECDSA signatures are DER by default
export const sign = (profile, k, purpose, ...fields) => c.sign(hash(profile), signed(purpose, fields), c.createPrivateKey({ format: 'jwk', key: jwk(curve(profile), k.public, k.private) }));
export const verify = (profile, pub, signature, purpose, ...fields) => c.verify(hash(profile), signed(purpose, fields), c.createPublicKey({ format: 'jwk', key: jwk(curve(profile), pub) }), signature);

// ---- Sign-in secrets ----

export const DEFAULT_KDF = { m_kib: 65536, t: 3, p: 1 };
/** Turns a password (text) or another secret (bytes) into the two keys that come from it. */
export function unlock(user, secret, salt, kdf) {
  let master;
  if (typeof secret === 'string') {
    if (kdf.m_kib < 32768 || kdf.m_kib > 1048576 || kdf.t < 2 || kdf.t > 20 || kdf.p < 1 || kdf.p > 4) throw new Error('the server asks for a hash that is not safe');
    master = c.argon2Sync('argon2id', { message: Buffer.from(secret.normalize('NFKC')), nonce: salt, memory: kdf.m_kib, passes: kdf.t, parallelism: kdf.p, tagLength: 32 });
  } else {
    master = hkdf(salt, secret, 'relay high-entropy secret v1');
  }
  return { auth: hkdf(user, master, 'relay auth v1'), wrap: hkdf(user, master, 'relay wrap v1') };
}
export function credential(user, accountKey, kind, secret) {
  const salt = c.randomBytes(32);
  const k = unlock(user, secret, salt, DEFAULT_KDF);
  return { kind, label: '', salt: b64(salt), kdf: DEFAULT_KDF, auth_key: b64(k.auth), sealed_account_key: b64(seal(k.wrap, ['account key', user], accountKey)) };
}
const LETTERS = '0123456789ABCDEFGHJKMNPQRSTVWXYZ';
const check = (data) => [...sha('sha256', 'relay recovery check v1', data).subarray(0, 3)].map((x) => x & 31);
export function newRecoveryCode() {
  const data = Buffer.from(c.randomBytes(25).map((x) => x & 31));
  const all = Buffer.from([...data, ...check(data)]);
  return { secret: all, text: [...all].map((x) => LETTERS[x]).join('').match(/.{4}/g).join('-') };
}
export function readRecoveryCode(text) {
  const s = text.toUpperCase().replace(/[\s-]/g, '').replaceAll('O', '0').replace(/[IL]/g, '1').replaceAll('U', 'V');
  const all = Buffer.from([...s].map((x) => LETTERS.indexOf(x)));
  if (s.length !== 28 || [...s].some((x) => !LETTERS.includes(x)) || !check(all.subarray(0, 25)).every((x, i) => x === all[25 + i])) throw new Error('this recovery code has a typing mistake');
  return all;
}

// ---- Identity and devices ----

const about = (d) => encode(d.user, uuid(d.device), bytes(d.device_key));
export function certify(profile, user, identity, device, deviceKey) {
  const d = { user, device, device_key: b64(deviceKey.public), identity_key: b64(identity.public) };
  return { ...d, signature: b64(sign(profile, identity, 'device', about(d))) };
}
export const isGenuine = (profile, d) => verify(profile, bytes(d.identity_key), bytes(d.signature), 'device', about(d));
export function safetyNumber([userA, keyA], [userB, keyB]) {
  const half = (user, key) => {
    let h = sha('sha512', encode('relay safety number v1', user, key));
    for (let i = 0; i < 5200; i++) h = sha('sha512', h, key);
    return [0, 1, 2, 3, 4, 5].map((i) => String(h.readUIntBE(i * 5, 5) % 100000).padStart(5, '0')).join('');
  };
  return [half(userA, keyA), half(userB, keyB)].sort().join('').match(/.{5}/g).join(' ');
}

// ---- Requests ----

export function uuid7() {
  const b = Buffer.concat([u64(Date.now()).subarray(2), c.randomBytes(10)]);
  b[6] = (b[6] & 15) | 0x70; b[8] = (b[8] & 63) | 0x80;
  return b.toString('hex').replace(/^(.{8})(.{4})(.{4})(.{4})(.{12})$/, '$1-$2-$3-$4-$5');
}
export class Refused extends Error {
  constructor(e) { super(`${e.code}: ${e.message}`); this.code = e.code; }
}
export class Client {
  constructor(base) {
    const u = new URL(base);
    if (u.protocol !== 'https:' && !['localhost', '127.0.0.1', '[::1]'].includes(u.hostname)) throw new Error('the address must start with https://');
    this.base = u.origin;
  }
  async call(method, path, body, headers = {}) {
    const raw = body instanceof Uint8Array;
    const r = await fetch(this.base + path, {
      method, signal: AbortSignal.timeout(60_000), body: body === undefined ? undefined : raw ? body : JSON.stringify(body),
      headers: { ...(raw ? {} : { 'content-type': 'application/json' }), ...(this.token ? { authorization: `Bearer ${this.token}` } : {}), ...headers },
    });
    const data = Buffer.from(await r.arrayBuffer());
    if (!r.ok) {
      let e; try { e = JSON.parse(data); } catch { throw new Error(`no answer from Relay (${r.status})`); }
      throw new Refused(e);
    }
    if (r.headers.get('content-type')?.startsWith('application/json')) return JSON.parse(data);
    return data.length ? data : null;
  }
  async hello() {
    this.server = await this.call('GET', '/.well-known/relay');
    if (this.server.protocol !== 2) throw new Error('this client is too old or too new for the server');
    this.profile = this.server.crypto_profile;
  }
  address(username) { return `@${username.toLowerCase()}:${this.server.server}`; }
  newDevice(name) {
    this.deviceKey = newKeyPair(this.profile);
    const id = uuid7();
    return { id, name, certificate: certify(this.profile, this.user, this.identity, id, this.deviceKey) };
  }
  /** Returns the recovery code, which the person must write down. */
  async signUp(username, displayName, password, invite = null) {
    await this.hello();
    this.user = this.address(username);
    this.accountKey = c.randomBytes(32);
    this.identity = newKeyPair(this.profile);
    const code = newRecoveryCode();
    this.device = this.newDevice('First client');
    const s = await this.call('POST', '/v1/register', {
      username, display_name: displayName, invite, identity_key: b64(this.identity.public),
      credentials: [credential(this.user, this.accountKey, 'password', password), credential(this.user, this.accountKey, 'recovery_code', code.secret)],
      sealed_identity: b64(seal(this.accountKey, ['identity', this.user, this.identity.public], this.identity.private)),
      device: this.device,
    });
    this.token = s.token;
    return code.text;
  }
  async signIn(username, kind, secret, deviceName) {
    await this.hello();
    this.user = this.address(username);
    const { credentials } = await this.call('POST', '/v1/prelogin', { username });
    const m = credentials.find((x) => x.kind === kind);
    if (!m) throw new Error('this account has no such way to sign in');
    const k = unlock(this.user, secret, bytes(m.salt), m.kdf);
    const s = await this.call('POST', '/v1/login', { username, kind, auth_key: b64(k.auth), device_name: deviceName });
    this.token = s.token;
    this.accountKey = open(k.wrap, ['account key', this.user], bytes(s.sealed_account_key));
    const pub = bytes(s.identity_key);
    this.identity = { public: pub, private: open(this.accountKey, ['identity', this.user, pub], bytes(s.sealed_identity)) };
    this.device = this.newDevice(deviceName);
    await this.call('POST', '/v1/devices', this.device);
  }
  async send(channel, content) {
    const event = { kind: 'message', id: uuid7(), content };
    for (let pause = 1000; ; pause *= 2) {
      // The same id again after a lost connection: the server keeps the message only once.
      try { return await this.call('POST', `/v1/channels/${channel}/events`, event); } catch (e) {
        if (e instanceof Refused || pause > 32_000) throw e;
        await new Promise((r) => setTimeout(r, pause));
      }
    }
  }
  /** Calls `onEvent` for everything new in all channels, until `done()` is true. */
  async follow(onEvent, done) {
    const last = new Map(); let cursor = '';
    for (let wait = 0; !done(); wait = 25) {
      const s = await this.call('GET', `/v1/sync?wait=${wait}&since=${encodeURIComponent(cursor)}`);
      for (const ch of s.channels) {
        let after = last.get(ch.id) ?? 0;
        while (after < ch.last_seq) {
          const page = await this.call('GET', `/v1/channels/${ch.id}/events?after=${after}&limit=500`);
          if (!page.length) break;
          for (const e of page) await onEvent(e);
          after = page.at(-1).seq;
        }
        last.set(ch.id, after);
      }
      cursor = s.cursor;
    }
  }
}

/** What people see of an open channel: applies edits, reactions and deletions to the messages. */
export function timeline(events) {
  const shown = new Map();
  for (const e of events) {
    const p = e.payload, m = shown.get(p?.target);
    if (e.kind === 'deleted') shown.delete(p.target);
    else if (e.kind !== 'message') continue;
    else if (p.type === 'text') shown.set(e.id, { sender: p.via ?? e.sender, body: p.body, attachments: p.attachments ?? [], reactions: new Set() });
    else if (!m) continue;
    else if (p.type === 'edit' && e.sender === events.find((x) => x.id === p.target)?.sender) Object.assign(m, { body: p.body, edited: true });
    else if (p.type === 'reaction') m.reactions[p.remove ? 'delete' : 'add'](`${p.emoji} ${e.sender}`);
  }
  return [...shown.values()];
}

// ---- A tour ----

async function tour(base, invite) {
  const name = `tour-${Date.now().toString(36)}`, password = 'every tour has 1 password';
  const first = new Client(base);
  const code = await first.signUp(name, 'Tour Guide', password, invite);
  console.log(`Signed up as ${first.user} on ${first.server.display_name} (${first.profile}). Recovery code: ${code}`);

  const second = new Client(base);
  await second.signIn(name, 'recovery_code', readRecoveryCode(code), 'Second device');
  if (!second.accountKey.equals(first.accountKey)) throw new Error('both devices must have the same account key');
  console.log('Signed in on a second device:', (await second.call('GET', '/v1/devices')).map((d) => d.name).join(', '));

  const ch = await first.call('POST', '/v1/channels', { team: null, kind: 'channel', name, topic: 'A tour of the API', visibility: 'public', level: 'open' });
  const found = (await second.call('GET', `/v1/channels/discover?q=${name}`)).length + (await second.call('GET', '/v1/channels')).filter((x) => x.id === ch.id).length;
  if (!found) throw new Error('the channel must be visible');

  const seen = [];
  const following = second.follow((e) => { if (e.channel === ch.id) seen.push(e); }, () => seen.some((e) => e.kind === 'deleted'));

  const hello = await first.send(ch.id, { type: 'text', body: 'Hello *wrold*' });
  await first.send(ch.id, { type: 'edit', target: hello.id, body: 'Hello *world*' });
  await second.send(ch.id, { type: 'reaction', target: hello.id, emoji: '👍' });
  const file = Buffer.from('A file of the tour\n');
  const { blob } = await first.call('POST', `/v1/channels/${ch.id}/files`, file);
  await first.send(ch.id, { type: 'text', body: '', reply_to: hello.id, attachments: [{ blob, server: first.server.server, name: 'tour.txt', mime: 'text/plain', size: file.length }] });
  const mistake = await first.send(ch.id, { type: 'text', body: 'This was a mistake' });
  await first.call('DELETE', `/v1/channels/${ch.id}/events/${mistake.id}`);
  await following;

  const messages = timeline(seen);
  for (const m of messages) console.log(`  ${m.sender}: ${m.body}${m.edited ? ' (edited)' : ''} ${[...m.reactions].join(' ')}${m.attachments.map((a) => `[${a.name}]`)}`);
  const a = messages[1].attachments[0];
  const back = await second.call('GET', `/v1/files/${a.blob}?channel=${ch.id}&server=${encodeURIComponent(a.server)}`);
  const ok = messages.length === 2 && messages[0].body === 'Hello *world*' && messages[0].edited && messages[0].reactions.size === 1 && back.equals(file);

  await first.call('PATCH', `/v1/channels/${ch.id}`, { archived: true });
  await first.call('DELETE', `/v1/channels/${ch.id}`);
  const { credentials } = await first.call('POST', '/v1/prelogin', { username: name });
  const m = credentials.find((x) => x.kind === 'password');
  await first.call('POST', '/v1/me/erase', { confirm: { kind: 'password', auth_key: b64(unlock(first.user, password, bytes(m.salt), m.kdf).auth) } });
  if (!ok) throw new Error('the second device did not see what the first one wrote');
  console.log('Everything arrived. The channel and the account are deleted again.');
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) await tour(process.argv[2] ?? 'http://127.0.0.1:8080', process.argv[3]);
