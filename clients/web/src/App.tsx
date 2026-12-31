import { useEffect } from 'react';
import { Auth, FirstCode, Page } from './Auth';
import { Conversation } from './Conversation';
import { t } from './i18n';
import { boot, core, get, open, useRelay } from './relay';
import { Sidebar } from './Sidebar';
import { AskProvider } from './ui';
import { title } from './theme';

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

async function tell() {
  if (!get().snapshot || !('Notification' in window) || Notification.permission !== 'granted') return;
  const reading = document.hasFocus() ? get().current : undefined;
  for (const n of await core.notices(reading).catch(() => [])) {
    try {
      // Never the text: it would end up in the notification store of the system.
      const x = new Notification(n.title, { body: t('notice.count', { n: n.count }), tag: n.channel, icon: '/icon.svg' });
      x.addEventListener('click', () => { window.focus(); void open(n.channel); x.close(); });
    } catch { /* phones allow this only to installed pages */ }
  }
}

/** Unread messages in the tab title and, if wanted, as a notice of the operating system. */
function useNews() {
  const { snapshot } = useRelay();
  const signedIn = !!snapshot;
  useEffect(() => {
    const n = snapshot?.channels.reduce((a, c) => a + c.unread, 0);
    const name = title(snapshot?.server);
    document.title = n ? `(${n}) ${name}` : name;
    void tell();
  }, [snapshot]);
  useEffect(() => {
    if (!signedIn) return;
    // What waits for its hour or day comes without anything new happening.
    const timer = setInterval(() => void tell(), 60_000);
    return () => clearInterval(timer);
  }, [signedIn]);
}
