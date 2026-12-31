// A message with everything that was answered to it, also to the answers.
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { Composer } from './Composer';
import { MessageRow } from './Message';
import { act, core, useRelay } from './relay';
import { t } from './i18n';
import type { ChannelView, Message } from './types';
import { Problem, useTask } from './ui';

interface Props { c: ChannelView; id: string; onClose: () => void; onPerson: (user: string, name: string) => void; onMedia: (key: string) => void }
export function Thread({ c, id, onClose, onPerson, onMedia }: Props) {
  const { timeline } = useRelay();
  const [reply, setReply] = useState<Message>();
  const [edit, setEdit] = useState<Message>();
  const task = useTask();
  const { run } = task;
  const head = useRef<HTMLHeadingElement>(null);
  const pane = useRef<HTMLElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const close = useRef(onClose);
  // Earlier answers may not be on this device yet.
  useEffect(() => { void run(() => act(core.load_thread(c.id, id))); }, [run, c.id, id]);
  useEffect(() => {
    head.current?.focus();
    const p = pane.current;
    const key = (e: KeyboardEvent) => { if (e.key === 'Escape' && !e.defaultPrevented) close.current(); };
    p?.addEventListener('keydown', key);
    return () => p?.removeEventListener('keydown', key);
  }, []);
  const all = timeline?.messages.filter((m) => m.id === id || m.thread === id) ?? [];
  const last = all.at(-1)?.id;
  useLayoutEffect(() => { const l = list.current; if (l) l.scrollTop = l.scrollHeight; }, [last]);
  const byId = new Map(all.map((m) => [m.id, m]));
  const done = useCallback(() => { setReply(undefined); setEdit(undefined); }, []);
  const onReply = useCallback((m: Message) => { setEdit(undefined); setReply(m); }, []);
  const onEdit = useCallback((m: Message) => { setReply(undefined); setEdit(m); }, []);
  const jump = useCallback((m: string) => { const x = document.getElementById(`t-${m}`); x?.scrollIntoView({ block: 'center' }); x?.focus(); }, []);
  return (
    <aside ref={pane} className="details thread" aria-label={t('thread.title')}>
      <header><h2 ref={head} tabIndex={-1} className="grow">{t('thread.title')}</h2><button className="plain" onClick={onClose}>{t('common.close')}</button></header>
      <div ref={list} className="scroll" role="region" aria-label={t('thread.label')} tabIndex={0}>
        {task.busy && <p className="hint">{t('common.working')}</p>}
        {timeline && !task.busy && !byId.has(id) && <p className="quiet">{t('thread.gone')}</p>}
        <ol>{all.map((m) => <MessageRow key={m.id} c={c} m={m} head fresh={false} answer={m.reply_to && m.reply_to !== id ? byId.get(m.reply_to) : undefined} onReply={onReply} onEdit={onEdit} onPerson={onPerson} onJump={jump} onMedia={onMedia} />)}</ol>
        <Problem text={task.error} />
      </div>
      <Composer c={c} thread={id} reply={reply} edit={edit} onDone={done} onEdit={onEdit} />
    </aside>
  );
}
