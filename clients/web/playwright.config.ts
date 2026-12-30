import { defineConfig, devices } from '@playwright/test';

// Uses the installed Edge by default; CI sets RELAY_BROWSER=chromium.
const channel = process.env.RELAY_BROWSER ?? 'msedge';
// RELAY_URL tests a server that already runs, for example the containers of deploy/test.sh.
const url = process.env.RELAY_URL;
export default defineConfig({
  testDir: 'e2e',
  timeout: 60_000,
  expect: { timeout: 15_000 },
  fullyParallel: true,
  workers: 3,
  reporter: [['list']],
  use: { baseURL: url ?? 'http://localhost:4173', ignoreHTTPSErrors: !!url, locale: 'en-GB', trace: 'retain-on-failure', permissions: ['clipboard-read', 'clipboard-write'], ...(channel === 'chromium' ? {} : { channel }) },
  projects: [
    { name: 'desktop', use: { viewport: { width: 1280, height: 800 } }, testIgnore: /mobile/ },
    { name: 'mobile', use: { ...devices['Pixel 7'], defaultBrowserType: 'chromium' }, testMatch: /mobile/ },
  ],
  ...(url ? {} : { webServer: [
    { command: 'cargo run -q -p relay-server --features testing --example dev', cwd: '../..', url: 'http://127.0.0.1:8080/healthz', timeout: 300_000, reuseExistingServer: !process.env.CI },
    { command: 'npx vite preview', url: 'http://localhost:4173', reuseExistingServer: !process.env.CI },
  ] }),
});
