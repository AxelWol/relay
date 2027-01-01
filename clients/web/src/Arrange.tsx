// How somebody arranges their own list: favourites, categories and the archive.
import { useState } from 'react';
import { t } from './i18n';
import { act, core, open, prefer, useRelay } from './relay';
import { type ChannelView, isChat } from './types';
import { Check, Dialog, Field, Form, Group, Icon, IconButton, LevelIcon, Line, Problem, saveText, Select, type Task, useAsk, useTask } from './ui';

/** What this person may do to bring a conversation out of the archive, or to get rid of it. */
const closed = (c: ChannelView) => c.info.archived;
export const mayDelete = (c: ChannelView) => isChat(c) || c.can.settings;

export function useArchive(c: ChannelView, given?: Task) {
  const ask = useAsk();
  const own = useTask();
  const task = given ?? own;
  const { run } = task;
  const { snapshot } = useRelay();
  const mine = !!snapshot?.prefs.archived.includes(c.id);
  return {
    task,
    mine,
    put: () => run(() => prefer({ kind: 'archive', channel: c.id, on: true })),
    restore: () => run(async () => {
      if (mine) await prefer({ kind: 'archive', channel: c.id, on: false });
      if (closed(c) && c.can.settings) await act(core.update_channel(c.id, { archived: false }));
    }),
    remove: async () => {
      const direct = isChat(c);
      if (!await ask(t(c.bot ? 'archive.delete_bot' : direct ? 'archive.delete_chat' : 'archive.delete_channel', { name: c.title }), t('archive.delete'))) return;
      await run(async () => {
        // Closed first, so that nobody writes into something that is about to go.
        if (!direct && !closed(c)) await core.update_channel(c.id, { archived: true });
        await act(core.delete_channel(c.id));
      });
    },
  };
}

/** Everything a person can do with a conversation in their own list. */
export function Place({ c }: { c: ChannelView }) {
  const { snapshot } = useRelay();
  const [fresh, setFresh] = useState(false);
  const [name, setName] = useState('');
  const [backup, setBackup] = useState(false);
  // What was just clicked, until it is stored: a second click in between must count, too.
  const [star, setStar] = useState<boolean>();
  const task = useTask();
  const archive = useArchive(c);
  if (!snapshot) return null;
  const { favourites, categories } = snapshot.prefs;
  const now = categories.find((x) => x.channels.includes(c.id))?.id ?? '';
  const sort = (category: string | null) => prefer({ kind: 'sort', channel: c.id, category });
  return (
    <Group top title={t('place.title')} text={t('place.text')}>
      <Check label={t('place.favourite')} checked={star ?? favourites.includes(c.id)}
        onChange={(on) => { setStar(on); void task.run(() => prefer({ kind: 'favourite', channel: c.id, on })).then(() => setStar((s) => (s === on ? undefined : s))); }} />
      <Select label={t('place.category')} value={fresh ? 'new' : now} options={[['', t('place.none')], ...categories.map((x): [string, string] => [x.id, x.name]), ['new', `${t('place.new')} …`]]}
        onChange={(v) => { setFresh(v === 'new'); if (v !== 'new') void task.run(() => sort(v || null)); }} />
      {fresh && (
        <Form task={task} submit={t('place.create')} onSubmit={async () => {
          const id = crypto.randomUUID();
          await prefer({ kind: 'category', id, name: name.trim() });
          await sort(id);
          setFresh(false);
          setName('');
        }}>
          <Field label={t('place.new_name')} value={name} onChange={setName} required focus />
        </Form>
      )}
      {!fresh && <Problem text={task.error} />}
      {!c.archived && <Line text={t('archive.put_text')} action={<button onClick={() => void archive.put()}>{t('archive.put')}</button>} />}
      {c.archived && (archive.mine || c.can.settings) && <Line text={t(c.info.archived ? 'archive.closed' : 'archive.mine')} action={<button onClick={() => void archive.restore()}>{t('archive.back')}</button>} />}
      <Line text={t('backup.text')} action={<button onClick={() => setBackup(true)}>{t('backup.title')} …</button>} />
      {mayDelete(c) && (c.archived || isChat(c)) && <div><button className="with-icon final" onClick={() => void archive.remove()}><Icon name="bin" />{t('archive.delete')}</button></div>}
      <Problem text={archive.task.error} />
      {backup && <BackupDialog c={c} onClose={() => setBackup(false)} />}
    </Group>
  );
}

export function BackupDialog({ c, onClose }: { c: ChannelView; onClose: () => void }) {
  const [files, setFiles] = useState(true);
  const [done, setDone] = useState<string>();
  const task = useTask();
  return (
    <Dialog title={t('backup.title')} onClose={onClose}>
      <p><strong>{c.title}</strong></p>
      <p>{t('backup.text')}</p>
      <p className="warning">{t('backup.warning')}</p>
      <Form task={task} submit={t('backup.save')} working={t('backup.working')} onSubmit={async () => {
        setDone(undefined);
        const b = await core.backup(c.id, files);
        saveText(b.name, b.data as BlobPart, 'application/zip');
        setDone(`${t('backup.done', { n: b.messages, files: b.files })} ${b.missing ? t('backup.missing', { n: b.missing }) : ''}`);
      }}>
        <Check label={t('backup.files')} checked={files} onChange={setFiles} />
      </Form>
      <p role="status">{done}</p>
    </Dialog>
  );
}

function Put({ c, onOpen }: { c: ChannelView; onOpen: () => void }) {
  const archive = useArchive(c);
  const [backup, setBackup] = useState(false);
  const name = c.title;
  return (
    <li>
      <div className="row">
        {c.info.kind === 'channel' && <LevelIcon level={c.info.level} />}
        <span className="grow"><button className="link" aria-label={t('archive.open', { name })} onClick={onOpen}>{name}</button><br /><span className="quiet small">{t(c.info.archived ? 'archive.closed' : 'archive.mine')}</span></span>
        {(archive.mine || c.can.settings) && <button aria-label={t('archive.back_name', { name })} onClick={() => void archive.restore()}>{t('archive.back')}</button>}
        <IconButton icon="data" label={t('backup.name', { name })} onClick={() => setBackup(true)} />
        {mayDelete(c) && <IconButton icon="bin" final label={t('archive.delete_name', { name })} onClick={() => void archive.remove()} />}
      </div>
      <Problem text={archive.task.error} />
      {backup && <BackupDialog c={c} onClose={() => setBackup(false)} />}
    </li>
  );
}
export function ArchiveDialog({ onClose }: { onClose: () => void }) {
  const { snapshot } = useRelay();
  const [q, setQ] = useState('');
  const all = snapshot?.channels.filter((c) => c.archived) ?? [];
  const list = all.filter((c) => c.title.toLowerCase().includes(q.trim().toLowerCase()));
  return (
    <Dialog title={t('archive.title')} onClose={onClose}>
      <p>{t('archive.text')}</p>
      {all.length > 0 && <Field label={t('archive.find')} value={q} onChange={setQ} focus />}
      <p role="status" className="hint">{!all.length ? t('archive.none') : !list.length ? t('common.none') : ''}</p>
      <ul className="box">{list.map((c) => <Put key={c.id} c={c} onOpen={() => { onClose(); void open(c.id); }} />)}</ul>
    </Dialog>
  );
}

export function ArrangeDialog({ onClose }: { onClose: () => void }) {
  const { snapshot } = useRelay();
  const [name, setName] = useState('');
  const [edit, setEdit] = useState<{ id: string; name: string }>();
  const task = useTask();
  const change = useTask();
  const ask = useAsk();
  if (!snapshot) return null;
  const { categories, newest } = snapshot.prefs;
  return (
    <Dialog title={t('side.arrange')} onClose={onClose}>
      <p className="hint">{t('place.text')}</p>
      <Group top>
        <Select label={t('place.newest')} value={String(newest ?? 5)} options={[['0', t('place.newest_none')], ...[5, 10].map((n): [string, string] => [String(n), t('place.newest_n', { n })])]} onChange={(v) => void change.run(() => prefer({ kind: 'newest', count: Number(v) }))} />
      </Group>
      <h3>{t('place.category')}</h3>
      {!categories.length && <p>{t('place.empty')}</p>}
      <ul className="box">
        {categories.map((c, i) => (
          <li key={c.id}>
            {edit?.id === c.id
              ? <Form look="inline" task={change} submit={t('common.save')} extra={<button type="button" onClick={() => setEdit(undefined)}>{t('common.cancel')}</button>} onSubmit={async () => { await prefer({ kind: 'category', id: c.id, name: edit.name.trim() }); setEdit(undefined); }}><Field label={t('place.new_name')} value={edit.name} onChange={(v) => setEdit({ id: c.id, name: v })} required focus /></Form>
              : (
                <div className="row">
                  <span className="grow">{c.name} <span className="quiet small">{t('place.count', { n: c.channels.length })}</span></span>
                  {i > 0 && <IconButton icon="up" label={t('place.up', { name: c.name })} onClick={() => void change.run(() => prefer({ kind: 'move_category', id: c.id, to: i - 1 }))} />}
                  {i < categories.length - 1 && <IconButton icon="down" label={t('place.down', { name: c.name })} onClick={() => void change.run(() => prefer({ kind: 'move_category', id: c.id, to: i + 1 }))} />}
                  <IconButton icon="edit" label={t('place.rename', { name: c.name })} onClick={() => setEdit({ id: c.id, name: c.name })} />
                  <IconButton icon="bin" label={t('place.remove', { name: c.name })} onClick={async () => { if (await ask(t('place.remove_ask', { name: c.name }), t('common.remove'))) void change.run(() => prefer({ kind: 'remove_category', id: c.id })); }} />
                </div>
              )}
          </li>
        ))}
      </ul>
      {!edit && <Problem text={change.error} />}
      <h3>{t('place.new')}</h3>
      <Form look="inline" task={task} submit={t('place.create')} onSubmit={async () => { await prefer({ kind: 'category', id: crypto.randomUUID(), name: name.trim() }); setName(''); }}>
        <Field label={t('place.new_name')} value={name} onChange={setName} required />
      </Form>
    </Dialog>
  );
}
