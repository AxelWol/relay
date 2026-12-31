import '@fontsource-variable/atkinson-hyperlegible-next/index.css';
import '../../../design/relay.css';
import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { App } from './App';
import { choose, setLanguage } from './i18n';
import { boot } from './relay';
import { relay_write_keys } from '../../../crates/relay-app/src/write.js';
import { applyTheme, theme } from './theme';

applyTheme(theme());
relay_write_keys();
void setLanguage(choose()).catch(() => {}).then(() => {
  const root = document.getElementById('root');
  if (root) createRoot(root).render(<StrictMode><App /></StrictMode>);
  boot();
});
