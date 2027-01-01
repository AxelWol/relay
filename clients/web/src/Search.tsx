import { useState } from 'react';
import { dateTime, t } from './i18n';
import { core, openAt } from './relay';
import type { SearchResult } from './types';
import { Check, Dialog, Field, Form, useTask } from './ui';

export function SearchDialog({ onClose }: { onClose: () => void }) {
  const [q, setQ] = useState('');
  const [archive, setArchive] = useState(false);
  const [list, setList] = useState<SearchResult[]>();
  const task = useTask();
  return (
    <Dialog title={t('search.title')} onClose={onClose} look="wide">
      <Form task={task} submit={t('search.title')} onSubmit={async () => setList(await core.search(q, archive))}>
        <Field label={t('search.label')} hint={t('search.hint')} value={q} onChange={setQ} required focus />
        <Check label={t('search.archive')} checked={archive} onChange={setArchive} />
      </Form>
      <p role="status">{list ? t('search.count', { n: list.length }) : ''}</p>
      <ul className="box">
        {list?.map((r) => (
          <li key={r.id}>
            <button className="row result" onClick={() => { onClose(); void openAt(r.channel, r.id); }}>
              <span className="quiet">{r.channel_title}{r.archived && ` (${t('search.in_archive')})`}, {dateTime(r.at)}</span>
              <span><strong>{r.sender_name}</strong> {r.body.slice(0, 200)}</span>
            </button>
          </li>
        ))}
      </ul>
    </Dialog>
  );
}
