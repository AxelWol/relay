import { useState } from 'react';
import { dateTime, t } from './i18n';
import { core, openAt } from './relay';
import type { SearchResult } from './types';
import { Dialog, Field, Form, useTask } from './ui';

export function SearchDialog({ onClose }: { onClose: () => void }) {
  const [q, setQ] = useState('');
  const [list, setList] = useState<SearchResult[]>();
  const task = useTask();
  return (
    <Dialog title={t('search.title')} onClose={onClose} wide>
      <Form task={task} submit={t('search.title')} onSubmit={async () => setList(await core.search(q))}>
        <Field label={t('search.label')} hint={t('search.hint')} value={q} onChange={setQ} required focus />
      </Form>
      <p role="status">{list ? t('search.count', { n: list.length }) : ''}</p>
      <ul className="plain-list">
        {list?.map((r) => (
          <li key={r.id}>
            <button className="row result" onClick={() => { onClose(); void openAt(r.channel, r.id); }}>
              <span className="quiet">{r.channel_title}, {dateTime(r.at)}</span>
              <span><strong>{r.sender_name}</strong> {r.body.slice(0, 200)}</span>
            </button>
          </li>
        ))}
      </ul>
    </Dialog>
  );
}
