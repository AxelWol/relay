import { useEffect, useRef } from 'react';
import { Auth, FirstCode, Page } from './Auth';
import { Conversation } from './Conversation';
import { t } from './i18n';
import { boot, useRelay } from './relay';
import { Sidebar } from './Sidebar';
import { AskProvider } from './ui';

export function App() {
  const s = useRelay();
  useNews();
  return (
    <AskProvider>
      {s.phase === 'in' && !s.code && (
        <>
          <a className="skip" href="#main" onClick={(e) => { e.preventDefault(); document.getElementById('main')?.focus(); }}>{t('app.skip')}</a>
          {!s.online && <p className="offline">{t('app.offline')}</p>}
          <div className={s.current ? 'app has-chat' : 'app'}><Sidebar /><Conversation /></div>
        </>
      )}
      {s.phase === 'in' && s.code && <FirstCode />}
      {s.phase === 'out' && <Auth />}
      {s.phase === 'loading' && <Page title="Relay"><p role="status">{t('app.loading')}</p></Page>}
      {s.phase === 'elsewhere' && <Page title={t('app.elsewhere')}><p>{t('app.elsewhere_text')}</p><button className="primary" onClick={() => boot(true)}>{t('app.use_here')}</button></Page>}
      {s.phase === 'broken' && <Page title={t('app.broken')}><p>{t('error.storage')}</p><button className="primary" onClick={() => location.reload()}>{t('app.reload')}</button></Page>}
      <div id="live" className="sr" aria-live="polite" />
      <div className="sr" role="status">{s.phase === 'in' && !s.online ? t('app.offline') : ''}</div>
    </AskProvider>
  );
}

/** Unread messages in the tab title and, if wanted, as a notice of the operating system. */
function useNews() {
  const { snapshot } = useRelay();
  const before = useRef(new Map<string, number>());
  useEffect(() => {
    const list = snapshot?.channels ?? [];
    const n = list.reduce((a, c) => a + c.unread, 0);
    document.title = n ? `(${n}) Relay` : 'Relay';
    let wanted = false;
    try { wanted = localStorage.getItem('notify') === 'yes' && Notification.permission === 'granted'; } catch { /* not available */ }
    for (const c of list) {
      if (wanted && document.hidden && c.unread > (before.current.get(c.id) ?? c.unread)) {
        // Only the name: the text would end up in the notification store of the system.
        const x = new Notification('Relay', { body: c.title, tag: c.id });
        x.addEventListener('click', () => window.focus());
      }
      before.current.set(c.id, c.unread);
    }
  }, [snapshot]);
}
