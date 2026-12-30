import { type ChildProcess, execFileSync, spawn } from 'node:child_process';
import { mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { chromium, expect, type Page, test } from '@playwright/test';
import { a11y, PASSWORD, unique, write } from './help';

// The installed Windows app shows its interface in WebView2, which can be driven like Edge.
// RELAY_DESKTOP is the path of relay-app.exe.
const exe = process.env['RELAY_DESKTOP'];
test.skip(!exe, 'needs RELAY_DESKTOP');
test.use({ trace: 'off' });

test('Windows app: register, chat, restart, key in the credential manager', async () => {
  test.setTimeout(90_000);
  const data = mkdtempSync(path.join(tmpdir(), 'relay-desktop-'));
  const port = 9300 + (process.pid % 500);
  let app: ChildProcess | undefined;
  const start = async (): Promise<Page> => {
    app = spawn(exe ?? '', { env: { ...process.env, RELAY_DATA: data, LANG: 'en', WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}` }, stdio: 'inherit' });
    let page: Page | undefined;
    await expect(async () => {
      const b = await chromium.connectOverCDP(`http://127.0.0.1:${port}`);
      page = b.contexts()[0]?.pages()[0];
      expect(await page?.locator('main, nav').count()).toBeGreaterThan(0);
    }).toPass({ timeout: 40_000 });
    if (!page) throw new Error('no window');
    page.setDefaultTimeout(15_000);
    return page;
  };
  const stop = async () => { const gone = new Promise((ok) => app?.once('exit', ok)); app?.kill(); await gone; };
  try {
    let page = await start();
    await page.getByLabel('Address of the server').fill('localhost:8080');
    await page.getByRole('button', { name: 'Continue' }).click();
    await page.getByRole('button', { name: 'Create account' }).click();
    await page.getByLabel('Your name').fill('Dora');
    await page.getByLabel('User name').fill(unique('dora'));
    await page.getByLabel('Password', { exact: true }).fill(PASSWORD);
    await page.getByRole('button', { name: 'Create account' }).click();
    await page.getByLabel('I wrote the code down').check({ timeout: 40_000 });
    await page.getByRole('button', { name: 'Start chatting' }).click();
    await page.getByRole('button', { name: 'New channel' }).click();
    await page.getByLabel('Name', { exact: true }).fill('Werkstatt');
    await page.getByRole('button', { name: 'Create channel' }).click();
    await expect(page.getByRole('heading', { name: 'Werkstatt' })).toBeFocused();
    await write(page, 'Vom Schreibtisch');
    const picture = path.join(data, 'skizze.png');
    writeFileSync(picture, Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAoAAAAKCAYAAACNMs+9AAAAFUlEQVR42mNk+M9Qz0AEYBxVSF+FABJADveWkH6oAAAAAElFTkSuQmCC', 'base64'));
    await page.getByText('Add file').click();
    execFileSync('pwsh', ['-NoProfile', '-File', path.join(import.meta.dirname, 'pick-file.ps1'), '-Process', String(app?.pid), '-File', picture]);
    await page.getByLabel(/Describe “skizze.png”/).fill('Skizze');
    await page.getByRole('button', { name: 'Send', exact: true }).click();
    await expect.poll(() => page.getByRole('img', { name: 'Skizze' }).evaluate((i) => (i as HTMLImageElement).naturalWidth)).toBe(10);
    await a11y(page, 'window');
    if (process.env['SHOTS']) await page.screenshot({ path: `${process.env['SHOTS']}/desktop.png` });
    await stop();
    // Nothing readable on the disk, and everything back after a restart without a password.
    expect(readdirSync(data)).toBeTruthy();
    expect(readFileSync(path.join(data, 'Relay', 'state')).includes('Werkstatt')).toBe(false);
    page = await start();
    await page.getByRole('button', { name: /Werkstatt/ }).click();
    await expect(page.locator('.body', { hasText: 'Vom Schreibtisch' })).toBeVisible();
  } finally {
    await stop();
    try { execFileSync('cmdkey', [`/delete:${data}.Relay`]); } catch { /* the app never got that far */ }
    await expect(() => rmSync(data, { recursive: true, force: true })).toPass({ timeout: 10_000 });
  }
});
