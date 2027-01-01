// The cards that people write about themselves: one card, the channel with all of them, and the form.
import { type ReactNode, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { Avatar } from './Avatar';
import { t } from './i18n';
import { usePages } from './Lists';
import { act, core, useRelay } from './relay';
import { Settings } from './Settings';
import { type Card, CARD_LANGUAGES, type CardEntry, type CardFilters, type ChannelView, type Contact, type ContactKind, type Count, type MyCard, OPEN_TO } from './types';
import { announce, Check, Field, Form, Group, Icon, IconButton, Line, LongField, Problem, saveText, Select, useAsk, useTask } from './ui';

const join = (...parts: (string | undefined)[]) => parts.filter(Boolean).join(', ');
const workOf = (c: Card) => join(c.position, c.unit, c.organization);
const placeOf = (c: Card) => join(c.city, c.country);
const href = (c: Contact) => (c.kind === 'email' ? `mailto:${c.value}` : c.kind === 'phone' ? `tel:${c.value.replace(/[^+\d]/g, '')}` : c.value);

/** Everything on a card. The name and the picture are beside it. */
function Whole({ c }: { c: Card }) {
  const tags = (list?: string[]) => list?.length && <span className="tags">{list.map((x) => <span key={x} className="tag">{x}</span>)}</span>;
  const rows: [string, ReactNode][] = [
    ['card.f_pronouns', c.pronouns], ['card.g_work', workOf(c)], ['card.f_place', placeOf(c)],
    ['card.f_languages', c.languages?.map((l) => t(`lang.${l}`)).join(', ')], ['card.f_skills', tags(c.skills)], ['card.f_interests', tags(c.interests)],
    ['card.f_open_to', c.open_to?.map((o) => t(`card.open_${o}`)).join(', ')],
  ];
  return (
    <div>
      {c.headline && <p><strong>{c.headline}</strong></p>}
      {c.about && <p className="lines">{c.about}</p>}
      <dl className="facts">
        {rows.filter((r) => r[1]).map(([k, v]) => <div key={k}><dt>{t(k)}</dt><dd>{v}</dd></div>)}
        {c.contacts?.map((x) => (
          <div key={x.kind + x.value}><dt>{t(`card.f_${x.kind}`)}</dt><dd><a href={href(x)} {...(x.kind === 'web' && { target: '_blank', rel: 'noopener noreferrer nofollow' })}>{x.value}</a>{x.private && <span className="quiet"> ({t('card.private')})</span>}</dd></div>
        ))}
      </dl>
    </div>
  );
}

/** The card of a person, where others look at them. Nothing if there is none. */
export function CardOf({ user, name }: { user: string; name: string }) {
  const { snapshot } = useRelay();
  const [e, setE] = useState<CardEntry>();
  const [edit, setEdit] = useState(false);
  const task = useTask();
  const ask = useAsk();
  const { run } = task;
  const me = user === snapshot?.me.user;
  const on = !!snapshot?.server.cards;
  useEffect(() => {
    let old = false;
    if (on && !edit) void run(async () => { const c = await core.card_of(user); if (!old) setE(c ?? undefined); });
    return () => { old = true; };
  }, [user, on, edit, run]);
  if (!on || (!e && !me && !task.error)) return null;
  const save = () => void run(async () => { if (e) { const f = await core.vcard(e); saveText(f.name, f.text, 'text/vcard'); } });
  const withdraw = async () => {
    if (await ask(t('card.withdraw_ask', { name }), t('card.withdraw'))) void run(async () => { await act(core.api('DELETE', `/v1/cards/${encodeURIComponent(user)}`, undefined)); setE(undefined); });
  };
  return (
    <Group top title={t('card.title')}>
      {e && <Whole c={e.card} />}
      <div className="buttons">
        {e && <button onClick={save}>{t('card.vcard')}</button>}
        {me && <button onClick={() => setEdit(true)}>{t('set.card')}</button>}
        {e && !me && snapshot?.me.role === 'admin' && <button onClick={() => void withdraw()}>{t('card.withdraw')}</button>}
      </div>
      <Problem text={task.error} />
      {edit && <Settings at="card" onClose={() => setEdit(false)} />}
    </Group>
  );
}

const NONE = { organization: '', place: '', skill: '', language: '', open_to: '' };

/** The channel "Community" shows its messages as cards that can be searched and filtered. */
export function Community({ c, onPerson }: { c: ChannelView; onPerson: (user: string, name: string) => void }) {
  const { timeline } = useRelay();
  const [q, setQ] = useState('');
  const [f, setF] = useState(NONE);
  const [all, setAll] = useState<CardFilters>();
  const [edit, setEdit] = useState(false);
  const list = usePages<CardEntry>('/v1/cards', { q: q.trim(), ...f });
  const last = timeline?.messages.at(-1);
  // Somebody has changed, published or withdrawn a card.
  const state = `${last?.seq}/${timeline?.messages.map((m) => `${m.state}${m.edited}${m.body.length}`).join()}`;
  const reload = useRef(list.reload);
  useEffect(() => { reload.current = list.reload; });
  useEffect(() => {
    void reload.current();
    core.api('GET', '/v1/cards/filters', undefined).then((v) => setAll(v as CardFilters), () => {});
  }, [state]);
  useEffect(() => {
    const read = () => { if (last && document.visibilityState === 'visible') void core.mark_read(c.id).then(() => {}, () => {}); };
    read();
    document.addEventListener('visibilitychange', read);
    return () => document.removeEventListener('visibilitychange', read);
  }, [c.id, last]);
  const options = (now: string, list: Count[] | undefined, name = (v: string) => v): [string, string][] => [
    ['', t('card.all')], ...(list ?? []).map((x): [string, string] => [x.value, `${name(x.value)} (${x.count})`]),
    // What was chosen stays, even if its last card is gone.
    ...(now && !list?.some((x) => x.value === now) ? [[now, name(now)] as [string, string]] : []),
  ];
  const set = (x: Partial<typeof NONE>) => setF({ ...f, ...x });
  const narrow = !!q.trim() || Object.values(f).some(Boolean);
  return (
    <div className="scroll community">
      <div className="more-row"><p className="grow quiet">{t('card.intro')}</p><button onClick={() => setEdit(true)}>{t('set.card')}</button></div>
      <search>
        <Field label={t('card.search')} value={q} onChange={setQ} type="search" />
        <div className="filters" role="group" aria-label={t('card.filter')}>
          <Select label={t('card.f_organization')} value={f.organization} onChange={(organization) => set({ organization })} options={options(f.organization, all?.organizations)} />
          <Select label={t('card.f_place')} value={f.place} onChange={(place) => set({ place })} options={options(f.place, all?.places)} />
          <Select label={t('card.f_skill')} value={f.skill} onChange={(skill) => set({ skill })} options={options(f.skill, all?.skills)} />
          <Select label={t('card.f_language')} value={f.language} onChange={(language) => set({ language })} options={options(f.language, all?.languages, (l) => t(`lang.${l}`))} />
          <Select label={t('card.f_open_to')} value={f.open_to} onChange={(open_to) => set({ open_to })} options={options(f.open_to, all?.open_to, (o) => t(`card.open_${o}`))} />
        </div>
      </search>
      <Problem text={list.error} />
      <div className="more-row">
        <p role="status" className="hint">{list.loaded && (list.total ? t('card.found', { n: list.total }) : t(narrow ? 'card.nothing' : 'card.nobody'))}</p>
        {narrow && <button onClick={() => { setQ(''); setF(NONE); }}>{t('card.reset')}</button>}
      </div>
      <ul className="cards">
        {list.items.map((e) => (
          <li key={e.user}>
            <div className="with-face">
              <FaceButton onClick={() => onPerson(e.user, e.display_name)}><Avatar user={e.user} name={e.display_name} avatar={e.avatar ?? null} /></FaceButton>
              <h2 className="grow"><button className="link" onClick={() => onPerson(e.user, e.display_name)}>{e.display_name}</button></h2>
            </div>
            {e.card.headline && <p>{e.card.headline}</p>}
            {workOf(e.card) && <p className="quiet small">{workOf(e.card)}</p>}
            {placeOf(e.card) && <p className="quiet small">{placeOf(e.card)}</p>}
            {!!e.card.skills?.length && <p className="tags">{e.card.skills.slice(0, 6).map((s) => <span key={s} className="tag">{s}</span>)}</p>}
          </li>
        ))}
      </ul>
      {list.items.length < list.total && <button onClick={() => void list.more()}>{t('card.more')}</button>}
      {edit && <Settings at="card" onClose={() => { setEdit(false); void list.reload(); }} />}
    </div>
  );
}

/** A picture to click. The name beside it does the same and is what keyboards and screen readers find. */
export const FaceButton = ({ onClick, children }: { onClick: () => void; children: ReactNode }) => <button type="button" className="face-button" tabIndex={-1} aria-hidden="true" onMouseDown={(e) => e.preventDefault()} onClick={onClick}>{children}</button>;

const KINDS: ContactKind[] = ['email', 'phone', 'web'];
const split = (s: string) => s.split(/[,;]/).map((x) => x.trim()).filter(Boolean);

/** The own card, in the settings. */
export function MyCardForm() {
  const { snapshot } = useRelay();
  // `null`: there is none yet. Until it is known, nothing is shown.
  const [mine, setMine] = useState<MyCard | null>();
  const [c, setC] = useState<Card>({});
  const [skills, setSkills] = useState('');
  const [interests, setInterests] = useState('');
  const [tongue, setTongue] = useState('');
  const [saved, setSaved] = useState(false);
  const task = useTask();
  const more = useRef<HTMLButtonElement>(null);
  const adder = useRef<HTMLButtonElement>(null);
  const rows = useRef<HTMLDivElement>(null);
  const fresh = useRef(false);
  const ask = useAsk();
  const show = (m: MyCard | null) => { setMine(m); setC(m?.card ?? {}); setSkills(m?.card.skills?.join(', ') ?? ''); setInterests(m?.card.interests?.join(', ') ?? ''); };
  const { run } = task;
  useEffect(() => { void run(async () => show(await core.my_card() ?? null)); }, [run]);
  const contacts = c.contacts ?? [];
  useLayoutEffect(() => { if (fresh.current) rows.current?.querySelector<HTMLElement>('.contact:last-of-type select')?.focus(); fresh.current = false; }, [contacts.length]);
  if (mine === undefined || !snapshot) return <Problem text={task.error} />;
  const set = (x: Partial<Card>) => { setSaved(false); setC({ ...c, ...x }); };
  const save = (published: boolean) => async () => {
    show(await act(core.save_card({ ...c, skills: split(skills), interests: split(interests) }, published)));
    setSaved(true);
  };
  const text = (k: 'headline' | 'pronouns' | 'position' | 'unit' | 'organization' | 'city' | 'country', hint?: string) => <Field label={t(`card.f_${k}`)} hint={hint} value={c[k] ?? ''} onChange={(v) => set({ [k]: v })} />;
  const spoken = c.languages ?? [];
  const contact = (i: number, x?: Partial<Contact>) => set({ contacts: contacts.flatMap((o, n) => (n !== i ? [o] : x ? [{ ...o, ...x }] : [])) });
  const remove = async () => {
    if (await ask(t('card.delete_ask'), t('card.delete'))) void run(async () => { await act(core.delete_card()); show(null); setSaved(false); });
  };
  return (
    <>
      <p className="hint">{t('card.text')}</p>
      <Group><Line title={t(mine ? mine.published ? 'card.is_public' : 'card.is_draft' : 'card.is_none')} action={mine && <button onClick={() => void remove()}>{t('card.delete')}</button>} /></Group>
      <Form look="stick" task={task} submit={t(mine?.published ? 'common.save' : 'card.publish')} saved={saved} onSubmit={save(true)}
        extra={<button type="button" aria-disabled={task.busy} onClick={() => { if (!task.busy) void run(save(false)); }}>{t(mine?.published ? 'card.hide' : 'card.save_draft')}</button>}>
        <Group title={t('card.g_about')}>
          <div>
            {text('headline', t('card.h_headline'))}
            {text('pronouns')}
            <LongField label={t('card.f_about')} value={c.about ?? ''} onChange={(about) => set({ about })} max={1000} />
          </div>
        </Group>
        <Group title={t('card.g_work')}>
          <div>{text('position')}{text('unit')}{text('organization')}{text('city')}{text('country')}</div>
        </Group>
        <Group title={t('card.g_skills')}>
          <div>
            <Field label={t('card.f_skills')} hint={t('card.h_list')} value={skills} onChange={(v) => { setSaved(false); setSkills(v); }} />
            <Field label={t('card.f_interests')} hint={t('card.h_list')} value={interests} onChange={(v) => { setSaved(false); setInterests(v); }} />
          </div>
          <div>
            <div className="pick">
              <Select label={t('card.f_languages')} value={tongue} onChange={setTongue} options={[['', ''], ...CARD_LANGUAGES.filter((l) => !spoken.includes(l)).map((l): [string, string] => [l, t(`lang.${l}`)]).toSorted((a, b) => a[1].localeCompare(b[1]))]} />
              <button ref={more} type="button" className="with-icon" onClick={() => { if (tongue) { set({ languages: [...spoken, tongue] }); announce(t(`lang.${tongue}`)); setTongue(''); } }}><Icon name="plus" />{t('card.add_language')}</button>
            </div>
            {spoken.length > 0 && <ul className="plain-list chosen" aria-label={t('card.f_languages')}>{spoken.map((l) => <li key={l}>{t(`lang.${l}`)} <IconButton icon="close" label={t('card.remove', { name: t(`lang.${l}`) })} onClick={() => { set({ languages: spoken.filter((x) => x !== l) }); more.current?.focus(); }} /></li>)}</ul>}
          </div>
          <div><fieldset className="choice">
            <legend>{t('card.f_open_to')}</legend>
            {OPEN_TO.map((o) => <Check key={o} label={t(`card.open_${o}`)} checked={!!c.open_to?.includes(o)} onChange={(on) => set({ open_to: OPEN_TO.filter((x) => (x === o ? on : c.open_to?.includes(x))) })} />)}
          </fieldset></div>
        </Group>
        <Group title={t('card.g_contact')}>
          <div ref={rows}>
            {contacts.map((x, i) => (
              // oxlint-disable-next-line react/no-array-index-key -- they have no other name, and the values are kept here
              <div key={i} className="contact" role="group" aria-label={`${t('card.g_contact')} ${i + 1}`}>
                <Select label={t('card.kind')} value={x.kind} onChange={(kind) => contact(i, { kind: kind as ContactKind })} options={KINDS.map((k) => [k, t(`card.f_${k}`)])} />
                <Field label={t('card.value')} value={x.value} onChange={(value) => contact(i, { value })} />
                <Check label={t('card.private')} checked={!!x.private} onChange={(on) => contact(i, { private: on })} />
                <IconButton icon="bin" label={t('card.remove', { name: x.value || t(`card.f_${x.kind}`) })} onClick={() => { contact(i); adder.current?.focus(); }} />
              </div>
            ))}
            {contacts.length < 10 && <button ref={adder} type="button" className="with-icon" onClick={() => { fresh.current = true; set({ contacts: [...contacts, { kind: 'email', private: false, value: '' }] }); }}><Icon name="plus" />{t('card.add_contact')}</button>}
          </div>
        </Group>
      </Form>
    </>
  );
}
