// Long lists: the server searches and sends them in parts, so that they also work with many
// thousand people.
import { useCallback, useEffect, useRef, useState } from 'react';
import { errorText, t } from './i18n';
import { act, core } from './relay';
import type { GroupInfo, GroupLink, Page, Role } from './types';
import { Field, Problem, Select, useAsk, useTask } from './ui';

export interface Pages<T> { items: T[]; total: number; error: string | undefined; loaded: boolean; more: () => Promise<void>; reload: () => Promise<void> }

/** Without a path, nothing is loaded. */
export function usePages<T>(path: string | undefined, query: Record<string, string | undefined> = {}): Pages<T> {
  const key = path && `${path}?${new URLSearchParams(Object.entries(query).filter((e): e is [string, string] => !!e[1]))}`;
  const [page, setPage] = useState<{ key: string | undefined; items: T[]; total: number }>();
  const [error, setError] = useState<string>();
  const run = useRef(0);
  const shown = useRef(0);
  const get = useCallback(async (offset: number, limit: number) => {
    if (!key) return;
    const mine = ++run.current;
    try {
      const p = await core.api('GET', `${key}&offset=${offset}&limit=${limit}`, undefined) as Page<T>;
      // An answer to an older question must not replace a newer one.
      if (mine !== run.current) return;
      setError(undefined);
      setPage((old) => ({ key, items: offset ? [...(old?.items ?? []), ...p.items] : p.items, total: p.total }));
      shown.current = offset + p.items.length;
    } catch (e) {
      if (mine === run.current) setError(errorText(e));
    }
  }, [key]);
  const first = useRef(true);
  useEffect(() => {
    const timer = setTimeout(() => void get(0, 50), first.current ? 0 : 250);
    first.current = false;
    return () => clearTimeout(timer);
  }, [get]);
  return {
    items: page?.items ?? [], total: page?.total ?? 0, error, loaded: !!key && page?.key === key,
    more: () => get(shown.current, 50), reload: () => get(0, Math.min(200, Math.max(50, shown.current))),
  };
}

/** How much of the list is visible, and a button for the next part. */
export function More({ list }: { list: Pages<unknown> }) {
  return (
    <div className="more-row">
      <p role="status" className="hint">{list.loaded && (list.total ? t('list.count', { shown: list.items.length, total: list.total }) : t('common.none'))}</p>
      {list.items.length < list.total && <button onClick={() => void list.more()}>{t('list.more')}</button>}
    </div>
  );
}

export function GroupPicker({ label, exclude, onPick }: { label: string; exclude: string[]; onPick: (g: GroupInfo) => void }) {
  const [q, setQ] = useState('');
  const list = usePages<GroupInfo>(q.trim() ? '/v1/groups' : undefined, { q });
  const items = !q.trim() ? [] : list.items.filter((g) => !exclude.includes(g.id)).slice(0, 8);
  return (
    <div>
      <Field label={label} value={q} onChange={setQ} />
      <Problem text={list.error} />
      <p role="status" className="hint">{list.loaded && !items.length ? t('common.none') : ''}</p>
      <ul className="plain-list">
        {items.map((g) => <li key={g.id}><button type="button" className="row" onClick={() => { onPick(g); setQ(''); }}><strong>{g.name}</strong> <span className="quiet">{t('details.group_people', { n: g.members })}</span></button></li>)}
      </ul>
    </div>
  );
}

/** At most one group: a filter, or the group for an invitation. */
export function GroupChoice({ label, value, onChange }: { label: string; value: { id: string; name: string } | undefined; onChange: (g: { id: string; name: string } | undefined) => void }) {
  if (!value) return <GroupPicker label={label} exclude={NONE} onPick={onChange} />;
  return <p className="row"><span className="grow">{label}: <strong>{value.name}</strong></span><button type="button" className="plain" aria-label={t('details.remove', { name: value.name })} onClick={() => onChange(undefined)}>{t('common.remove')}</button></p>;
}
const NONE: string[] = [];

/** Which groups have access to a team or channel, and as what. */
export function GroupAccess({ kind, id, admin, onChange }: { kind: 'teams' | 'channels'; id: string; admin: boolean; onChange?: () => Promise<unknown> }) {
  const [links, setLinks] = useState<GroupLink[]>([]);
  const task = useTask();
  const { run } = task;
  const ask = useAsk();
  const url = `/v1/${kind}/${id}/groups`;
  const load = useCallback(async () => setLinks(await core.api('GET', url, undefined) as GroupLink[]), [url]);
  useEffect(() => void run(load), [load, run]);
  const link = (group: string, role: string | null) => run(async () => { await core.api('PUT', url, { group, role }); await load(); await onChange?.(); });
  const letIn = async (l: GroupLink) => {
    const names = l.missing.slice(0, 20).join(', ') + (l.missing.length > 20 ? ' …' : '');
    if (await ask(t('details.group_let_in_ask', { names }), t('details.group_let_in'))) await run(async () => { await act(core.add_members(id, l.missing, l.role)); await load(); });
  };
  if (!links.length && !admin) return null;
  return (
    <section className="groups">
      <h4>{t('details.groups')}</h4>
      <p className="hint">{t('details.groups_text')}</p>
      <Problem text={task.error} />
      <ul className="plain-list">
        {links.map((l) => (
          <li key={l.group} className="row">
            <span className="grow">{l.name} <span className="quiet small">{t('details.group_people', { n: l.members })}</span></span>
            {admin
              ? <Select hideLabel label={t('details.group_role', { name: l.name })} value={l.role} options={(['reader', 'member', 'admin'] as Role[]).map((r) => [r, t(`role.${r}`)])} onChange={(r) => void link(l.group, r)} />
              : t(`role.${l.role}`)}
            {admin && <button className="plain" aria-label={t('details.remove', { name: l.name })} onClick={async () => { if (await ask(t('details.group_remove_ask', { name: l.name }), t('common.remove'))) await link(l.group, null); }}>{t('common.remove')}</button>}
            {admin && l.missing.length > 0 && <div className="warning full"><p>{t('details.group_missing', { n: l.missing.length, name: l.name })}</p><button aria-disabled={task.busy} onClick={() => { if (!task.busy) void letIn(l); }}>{t('details.group_let_in')}</button></div>}
          </li>
        ))}
      </ul>
      {admin && <GroupPicker label={t('details.group_add')} exclude={links.map((l) => l.group)} onPick={(g) => void link(g.id, 'member')} />}
      <p role="status" className="hint">{task.busy ? t('common.working') : ''}</p>
    </section>
  );
}
