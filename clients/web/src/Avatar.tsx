// Pictures next to names. Without a picture, the initials stand there.
import { useEffect, useState } from 'react';
import { t } from './i18n';
import { act, core, useRelay } from './relay';
import { Problem, useTask } from './ui';

/** Same rules as `initials` and `tone` in crates/relay-client/src/avatar.rs. */
export function initials(name: string): string {
  const words = name.split(/[\s._\-@:]/u).flatMap((w) => [...w].find((c) => /[\p{L}\p{N}]/u.test(c)) ?? []);
  const [first] = words;
  if (!first) return '?';
  return (words.length > 1 ? first + (words.at(-1) ?? '') : first).toUpperCase();
}
export const tone = (user: string) => [...new TextEncoder().encode(user)].reduce((h, b) => (Math.imul(h, 31) + b) >>> 0, 7) % 8;

/** One address per picture for as long as the page is open: people have the same one everywhere. */
const loaded = new Map<string, Promise<string>>();
function url(user: string, avatar: string): Promise<string> {
  const have = loaded.get(avatar);
  if (have) return have;
  const load = async () => {
    const p = await core.picture(user, avatar);
    return URL.createObjectURL(new Blob([p.data as BlobPart], { type: p.mime }));
  };
  const p = load();
  loaded.set(avatar, p);
  p.catch(() => setTimeout(() => loaded.delete(avatar), 30_000)); // the other server may be away
  return p;
}

/** Decoration: the name is always written next to it. */
export function Avatar({ user, name, avatar, size }: { user: string; name: string; avatar?: string | null | undefined; size?: 'small' | 'large' }) {
  const [got, setGot] = useState<{ of: string; src: string }>();
  useEffect(() => {
    if (!avatar) return;
    let old = false;
    url(user, avatar).then((src) => { if (!old) setGot({ of: avatar, src }); }, () => {});
    return () => { old = true; };
  }, [user, avatar]);
  return (
    <span className={`face tone${tone(user)}${size ? ` ${size}` : ''}`} aria-hidden="true">
      {avatar && got?.of === avatar ? <img src={got.src} alt="" /> : initials(name)}
    </span>
  );
}

const SIDE = 256;
const MAX = 128 * 1024;
/** The middle of a picture, small. Drawing it again also removes the place and time it was taken. */
export async function shrink(f: Blob): Promise<Uint8Array> {
  const no = () => ({ code: 'picture', message: '' });
  // Like a picture on a page: that also turns photos the right way up and forgives small damage.
  const b = new Image();
  b.src = URL.createObjectURL(f);
  try { await b.decode(); } catch { throw no(); } finally { URL.revokeObjectURL(b.src); }
  const c = document.createElement('canvas');
  c.width = c.height = SIDE;
  const s = Math.min(b.naturalWidth, b.naturalHeight);
  const g = c.getContext('2d');
  if (!g || !s) throw no();
  // Paper behind pictures with holes.
  g.fillStyle = '#fff';
  g.fillRect(0, 0, SIDE, SIDE);
  g.imageSmoothingQuality = 'high';
  g.drawImage(b, (b.naturalWidth - s) / 2, (b.naturalHeight - s) / 2, s, s, 0, 0, SIDE, SIDE);
  for (const quality of [0.88, 0.7, 0.5]) {
    const out = await new Promise<Blob | null>((ok) => c.toBlob(ok, 'image/jpeg', quality));
    if (out && out.size <= MAX) return new Uint8Array(await out.arrayBuffer());
  }
  throw no();
}

/** A logo keeps its shape and its holes. Drawings (SVG) become pixels here: they could contain code. */
export async function shrinkLogo(f: Blob): Promise<Uint8Array> {
  const no = () => ({ code: 'picture', message: '' });
  const b = new Image();
  b.src = URL.createObjectURL(f);
  try { await b.decode(); } catch { throw no(); } finally { URL.revokeObjectURL(b.src); }
  if (!b.naturalWidth || !b.naturalHeight) throw no();
  for (const height of [160, 112, 80]) {
    const by = Math.min((height * 3.2) / b.naturalWidth, height / b.naturalHeight, f.type === 'image/svg+xml' ? Infinity : 1);
    const c = document.createElement('canvas');
    c.width = Math.max(1, Math.round(b.naturalWidth * by));
    c.height = Math.max(1, Math.round(b.naturalHeight * by));
    const g = c.getContext('2d');
    if (!g) break;
    g.imageSmoothingQuality = 'high';
    g.drawImage(b, 0, 0, c.width, c.height);
    const out = await new Promise<Blob | null>((ok) => c.toBlob(ok, 'image/png'));
    if (out && out.size <= MAX) return new Uint8Array(await out.arrayBuffer());
  }
  throw no();
}

const seeds = () => Array.from({ length: 12 }, () => [...crypto.getRandomValues(new Uint8Array(8))].map((b) => (b % 36).toString(36)).join(''));

export function AvatarSettings() {
  const { snapshot } = useRelay();
  const [faces, setFaces] = useState<string[]>();
  const [done, setDone] = useState(false);
  const task = useTask();
  if (!snapshot) return null;
  const me = snapshot.me;
  const save = (f: () => Promise<{ seed?: string; image?: Uint8Array }>) => void task.run(async () => { setDone(false); const a = await f(); await act(core.set_avatar(a.seed, a.image)); setDone(true); });
  return (
    <div>
      <strong>{t('face.title')}</strong>
      <div className="with-face">
        <Avatar user={me.user} name={me.display_name} avatar={me.avatar} size="large" />
        <div className="buttons">
          <label className="button">{t('face.upload')}<input className="sr" type="file" accept="image/*" onChange={(e) => { const f = e.target.files?.[0]; e.target.value = ''; if (f) save(async () => ({ image: await shrink(f) })); }} /></label>
          <button aria-expanded={!!faces} onClick={() => setFaces(faces ? undefined : seeds())}>{t('face.draw')}</button>
          {me.avatar && <button onClick={() => save(async () => ({}))}>{t('face.remove')}</button>}
        </div>
      </div>
      {faces && (
        <>
          <ul className="faces">
            {faces.map((s, i) => <li key={s}><button aria-label={t('face.pick', { n: i + 1 })} aria-pressed={me.avatar === `drawn:${s}`} onClick={() => save(async () => ({ seed: s }))}><Avatar user={me.user} name={me.display_name} avatar={`drawn:${s}`} /></button></li>)}
          </ul>
          <button className="link" onClick={() => setFaces(seeds())}>{t('face.more')}</button>
        </>
      )}
      <p role="status" className="done">{done && t('face.saved')}</p>
      <p className="hint">{t('face.text')}</p>
      <Problem text={task.error} />
    </div>
  );
}
