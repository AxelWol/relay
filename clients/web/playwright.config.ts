import { existsSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { defineConfig, devices } from '@playwright/test';

// Uses the installed Edge by default; CI sets RELAY_BROWSER=chromium.
const channel = process.env.RELAY_BROWSER ?? 'msedge';
// RELAY_URL tests a server that already runs, for example the containers of deploy/test.sh.
const url = process.env.RELAY_URL;
// RELAY_API puts the test server somewhere else, for example beside a server that already runs.
const api = process.env.RELAY_API ?? 'http://127.0.0.1:8080';
// There the test server leaves the invitation of an administrator and every e-mail.
if (!url) process.env.RELAY_DEV_DIR ??= path.join(tmpdir(), 'relay-e2e');
// Every build of the React client empties this folder. Without the Rust client, its address would
// show the React client, and the tests would check the wrong one.
if (!url && process.env['RELAY_CLIENT'] === 'rust' && !existsSync('dist/app-rs/index.html')) throw new Error('Build the Rust client first: npm run rust-app');

export default defineConfig({
  testDir: 'e2e',
  timeout: 60_000,
  expect: { timeout: 15_000 },
  fullyParallel: true,
  workers: 3,
  reporter: [['list']],
  use: { actionTimeout: 20_000, baseURL: url ?? 'http://localhost:4173', ignoreHTTPSErrors: !!url, locale: 'en-GB', trace: 'retain-on-failure', permissions: ['clipboard-read', 'clipboard-write'], ...(channel === 'chromium' ? {} : { channel }) },
  projects: [
    { name: 'desktop', use: { viewport: { width: 1280, height: 800 } }, testIgnore: /mobile|bot/ },
    { name: 'mobile', use: { ...devices['Pixel 7'], defaultBrowserType: 'chromium' }, testMatch: /mobile/ },
    // The bot greets everybody who joins meanwhile, so it must not run beside other tests.
    { name: 'bot', use: { viewport: { width: 1280, height: 800 } }, testMatch: /bot/, dependencies: ['desktop', 'mobile'] },
  ],
  ...(url ? {} : { webServer: [
    { command: 'cargo run -q -p relay-server --features testing --example dev', cwd: '../..', url: `${api}/healthz`, env: { RELAY_LISTEN: new URL(api).host, RELAY_DEV_PEOPLE: '5000' }, timeout: 300_000, reuseExistingServer: !process.env.CI },
    { command: 'npx vite preview', url: 'http://localhost:4173', reuseExistingServer: !process.env.CI },
  ] }),
});
