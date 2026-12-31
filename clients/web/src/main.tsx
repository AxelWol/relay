import '@fontsource-variable/atkinson-hyperlegible-next/index.css';
import '../../../design/relay.css';
import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { App } from './App';
import { language, setLanguage } from './i18n';
import { boot } from './relay';
import { relay_write_keys } from '../../../crates/relay-app/src/write.js';
import { applyTheme, theme } from './theme';

setLanguage(language());
applyTheme(theme());
relay_write_keys();
const root = document.getElementById('root');
if (root) createRoot(root).render(<StrictMode><App /></StrictMode>);
boot();
