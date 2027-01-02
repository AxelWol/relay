import { type ChildProcess, execFileSync, spawn } from 'node:child_process';
import { mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { chromium, expect, type Page } from '@playwright/test';
import { a11y, entry, PASSWORD, pdf, PNG, settings, test, unique, write } from './help';

// The installed Windows app shows its interface in WebView2, which can be driven like Edge.
// RELAY_DESKTOP is the path of relay.exe.
const exe = process.env['RELAY_DESKTOP'];
test.skip(!exe, 'needs RELAY_DESKTOP');
test.use({ trace: 'off' });

const server = new URL(process.env['RELAY_API'] ?? 'http://127.0.0.1:8080').host.replace('127.0.0.1', 'localhost');

/** Starts the app with a folder of its own, and removes everything it left behind. */
async function installed(run: (data: string, start: (folder?: string) => Promise<Page>, stop: () => Promise<void>, pid: () => number) => Promise<void>, entries: (data: string) => string[] = () => []) {
  const data = realpathSync.native(mkdtempSync(path.join(tmpdir(), 'relay-desktop-')));
  const port = 9300 + (process.pid % 500);
  let app: ChildProcess | undefined;
  const start = async (folder = data): Promise<Page> => {
    app = spawn(exe ?? '', { env: { ...process.env, RELAY_DATA: folder, LANG: 'en', WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}` }, stdio: 'inherit' });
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
  const stop = async () => { if (!app || app.exitCode !== null || app.signalCode) return; const gone = new Promise((ok) => app?.once('exit', ok)); app.kill(); await gone; };
  try {
    await run(data, start, stop, () => app?.pid ?? 0);
  } finally {
    await stop();
    for (const e of [data, ...entries(data)]) try { execFileSync('cmdkey', [`/delete:${e}.Relay`], { stdio: 'ignore' }); } catch { /* the app never got that far */ }
    await expect(() => rmSync(data, { recursive: true, force: true })).toPass({ timeout: 10_000 });
  }
}
async function join(page: Page, name: string, user: string) {
  await page.getByLabel('Address of the server').fill(server);
  await page.getByRole('button', { name: 'Continue' }).click();
  await page.getByRole('button', { name: 'Create account' }).click();
  await page.getByLabel('Your name').fill(name);
  await page.getByLabel('User name', { exact: true }).fill(user);
  await page.getByLabel('Password', { exact: true }).fill(PASSWORD);
  await page.getByRole('button', { name: 'Create account' }).click();
  await page.getByLabel('I wrote the code down').check({ timeout: 40_000 });
  await page.getByRole('button', { name: 'Start chatting' }).click();
}
/** The file window belongs to Windows, not to the page. */
const inFileWindow = (pid: number, file: string) => execFileSync('pwsh', ['-NoProfile', '-File', path.join(import.meta.dirname, 'pick-file.ps1'), '-Process', String(pid), '-File', file]);

test('Windows app: register, chat, restart, key in the credential manager', async () => {
  test.setTimeout(90_000);
  await installed(async (data, start, stop, pid) => {
    let page = await start();
    await join(page, 'Dora', unique('dora'));
    await page.getByRole('button', { name: 'New channel' }).click();
    await page.getByLabel('Name', { exact: true }).fill('Werkstatt');
    await page.getByRole('button', { name: 'Create channel' }).click();
    await expect(page.getByRole('heading', { name: 'Werkstatt' })).toBeFocused();
    await write(page, 'Vom Schreibtisch');
    // The buttons for writing: here the page and the app talk to each other over a bridge.
    const box = page.getByRole('textbox', { name: /^Message to/ });
    await box.click();
    // Nothing gets lost, however quickly somebody (or a password manager) types.
    await page.keyboard.type('Zwölf Boxkämpfer jagen Viktor');
    await expect(box).toHaveValue('Zwölf Boxkämpfer jagen Viktor');
    await page.keyboard.press('Enter');
    await expect(page.locator('.body').last()).toHaveText('Zwölf Boxkämpfer jagen Viktor');
    await expect(box).toHaveValue('');
    await page.getByRole('button', { name: 'Bold', exact: true }).click();
    await page.keyboard.type('fett');
    await page.keyboard.press('Control+b');
    await page.keyboard.type(' :avoc');
    await page.locator('.suggest').getByRole('button', { name: /avocado/ }).click();
    await page.getByRole('button', { name: 'Insert emoji' }).click();
    await page.getByLabel('Search emojis').fill('party popper');
    await page.getByRole('dialog').getByRole('button', { name: 'party popper' }).click();
    await expect(box).toHaveValue('**fett** 🥑 🎉');
    await expect(box).toBeFocused();
    await page.keyboard.press('Enter');
    await expect(page.locator('.body strong').last()).toHaveText('fett');
    await box.fill('/help');
    await page.keyboard.press('Enter');
    await expect(page.getByRole('dialog', { name: 'Help for writing' })).toBeVisible();
    await page.keyboard.press('Escape');
    await expect(page.getByRole('dialog')).toHaveCount(0);
    const add = async (name: string, content: Buffer) => {
      const file = path.join(data, name);
      writeFileSync(file, content);
      await page.getByText('Add file').click();
      inFileWindow(pid(), file);
      await expect(page.getByRole('button', { name: `Remove ${name}` })).toBeVisible();
    };
    await add('skizze.png', PNG);
    await page.getByLabel(/Describe “skizze.png”/).fill('Skizze');
    await add('vertrag.pdf', pdf(['Erste Seite', 'Zweite Seite']));
    await page.getByRole('button', { name: 'Send', exact: true }).click();
    const natural = (name: string) => page.getByRole('button', { name }).locator('img').evaluate((i) => (i as HTMLImageElement).naturalWidth);
    await expect.poll(() => natural('Open picture: Skizze')).toBe(10);
    await expect.poll(() => natural('Open PDF: vertrag.pdf')).toBe(400);
    // The app draws PDF pages itself, without a browser worker.
    await page.getByRole('button', { name: 'Open PDF: vertrag.pdf' }).click();
    const viewer = page.getByRole('dialog', { name: 'Preview' });
    await expect(viewer.getByRole('region', { name: /page 1 of 2/ })).toContainText('Erste Seite');
    await page.keyboard.press('ArrowRight');
    await expect(viewer.getByRole('region', { name: /page 2 of 2/ })).toContainText('Zweite Seite');
    await expect(viewer.getByRole('img', { name: /page 2 of 2/ })).toBeVisible();
    await a11y(page, 'window');
    if (process.env['SHOTS']) await page.screenshot({ path: `${process.env['SHOTS']}/desktop.png` });
    await page.keyboard.press('Escape');
    await expect(viewer).toHaveCount(0);

    // The back gesture of phones: first the dialog, then the conversation, then nothing is left.
    const back = () => page.evaluate('relay_back()');
    // Closed at once, while the dialog still waits for its lists. That must not end the app.
    for (const name of ['Settings', 'New message', 'New channel', 'Find channels', 'Teams', 'Settings']) {
      await page.getByRole('button', { name, exact: true }).click();
      await page.locator('dialog[open]').waitFor();
      expect(await back()).toBe(true);
      await expect(page.getByRole('dialog')).toHaveCount(0);
    }
    await page.waitForTimeout(1000);
    const cdp = await page.context().newCDPSession(page);
    await cdp.send('Emulation.setDeviceMetricsOverride', { width: 400, height: 800, deviceScaleFactor: 1, mobile: false });
    await expect(page.getByRole('navigation', { name: 'Conversations' })).toBeHidden();
    expect(await back()).toBe(true);
    await expect(page.getByRole('navigation', { name: 'Conversations' })).toBeVisible();
    // In the settings, first the list of areas closes, then the dialog.
    const d = await settings(page);
    await d.getByRole('button', { name: 'Areas' }).click();
    await expect(d.getByRole('navigation', { name: 'Areas' })).toBeVisible();
    expect(await back()).toBe(true);
    await expect(d.getByRole('navigation', { name: 'Areas' })).toBeHidden();
    await expect(d).toBeVisible();
    expect(await back()).toBe(true);
    await expect(d).toHaveCount(0);
    expect(await back()).toBe(false);
    await stop();
    // Nothing readable on the disk, and everything back after a restart without a password.
    expect(readdirSync(data)).toBeTruthy();
    expect(readFileSync(path.join(data, 'Relay', 'state')).includes('Werkstatt')).toBe(false);
    page = await start();
    await entry(page, /Werkstatt/).click();
    await expect(page.locator('.body', { hasText: 'Vom Schreibtisch' })).toBeVisible();
  });
});

test('Windows app: remembers what it should, and a key file opens the account', async () => {
  test.setTimeout(120_000);
  const user = unique('emil');
  await installed(async (data, start, stop, pid) => {
    let page = await start();
    const signOut = async (then = page.getByRole('heading', { name: /^Sign in/ })) => {
      const d = await settings(page, 'Profile');
      await d.getByRole('button', { name: 'Sign out', exact: true }).click();
      await page.getByRole('dialog', { name: 'Sign out' }).getByRole('button', { name: 'Sign out' }).click();
      await expect(then).toBeVisible();
    };
    const signIn = async () => {
      await page.getByRole('button', { name: 'Sign in', exact: true }).click();
      await expect(page.getByRole('navigation', { name: 'Conversations' })).toBeVisible({ timeout: 40_000 });
    };
    await join(page, 'Emil', user);
    await signOut();
    await expect(page.getByLabel('User name', { exact: true })).toHaveValue(user);
    await expect(page.getByLabel('Password', { exact: true })).toHaveValue('');
    await page.getByLabel('Password', { exact: true }).fill(PASSWORD);
    await page.getByLabel('Remember password').check();
    await a11y(page, 'sign in');
    await signIn();

    await settings(page, 'Sign-in and security');
    await page.getByRole('button', { name: 'Save key file' }).first().click();
    await page.getByLabel('Current password').fill(PASSWORD);
    await page.getByRole('button', { name: 'Save key file' }).last().click();
    const keys = path.join(data, 'emil.relaykey');
    await page.waitForTimeout(1500);
    inFileWindow(pid(), keys);
    await expect(page.getByText('The key file was saved.')).toBeVisible();
    expect(readFileSync(keys, 'utf8')).toContain('relay-key-1');
    await page.keyboard.press('Escape');
    await expect(page.getByRole('dialog', { name: 'Settings', exact: true })).toHaveCount(0);
    await signOut();
    await stop();

    // After a restart everything is there, but the password only in the credential manager.
    page = await start();
    await expect(page.getByLabel('Password', { exact: true })).toHaveValue(PASSWORD);
    expect(readFileSync(path.join(data, 'Relay', 'settings.json'), 'utf8')).not.toContain(PASSWORD);
    await page.getByLabel('Remember server and user name').uncheck();
    await expect(page.getByLabel('Remember password')).toHaveCount(0);
    await signIn();
    await signOut(page.getByLabel('Address of the server'));
    await stop();

    page = await start();
    await expect(page.getByLabel('Address of the server')).toHaveValue('');
    await page.getByLabel('Address of the server').fill(server);
    await page.getByRole('button', { name: 'Continue' }).click();
    await expect(page.getByLabel('User name', { exact: true })).toHaveValue('');
    await expect(page.getByLabel('Password', { exact: true })).toHaveValue('');
    await page.getByRole('button', { name: 'Forgot your password?' }).click();
    await page.getByRole('button', { name: 'Use key file' }).click();
    const field = page.getByLabel('Key file', { exact: true });
    await field.click();
    inFileWindow(pid(), keys);
    // The window is gone a moment before the field has its file.
    await expect.poll(() => field.evaluate((e) => (e as HTMLInputElement).files?.length)).toBe(1);
    await signIn();
  }, (data) => [`password of ${user} at http://${server} in ${data}`]);
});

test('Windows app: nothing foreign ever runs in the window', async () => {
  await installed(async (_, start) => {
    const page = await start();
    const ran = await page.evaluate(async () => {
      const w = window as unknown as Record<string, unknown>;
      const blocked: string[] = [];
      document.addEventListener('securitypolicyviolation', (e) => blocked.push(e.effectiveDirective));
      const add = (html: string) => document.body.insertAdjacentHTML('beforeend', html);
      const script = document.createElement('script');
      script.textContent = 'window.ran1 = 1';
      document.body.append(script);
      const module = Object.assign(document.createElement('script'), { type: 'module', src: 'data:text/javascript,window.ran2=1' });
      document.body.append(module);
      add('<img src="x:y" onerror="window.ran3 = 1">');
      add('<iframe srcdoc="<script>parent.ran4 = 1</script>"></iframe>');
      const link = Object.assign(document.createElement('a'), { href: 'javascript:window.ran5=1' });
      document.body.append(link);
      link.click();
      // In a timer: what a debugger evaluates directly is exempt.
      await new Promise((ok) => setTimeout(() => { try { new Function('window.ran6 = 1')(); } catch { /* as it should be */ } ok(0); }));
      const sent = await new Promise((ok) => setTimeout(() => void fetch('https://example.org/?secret').then(() => ok(true), () => ok(false))));
      await new Promise((ok) => setTimeout(ok, 500));
      return { ran: Object.keys(w).filter((k) => k.startsWith('ran')), sent, blocked: [...new Set(blocked)].sort() };
    });
    expect(ran).toEqual({ ran: [], sent: false, blocked: expect.arrayContaining(['connect-src', 'script-src', 'script-src-attr', 'script-src-elem']) });
    await expect(page.getByLabel('Address of the server')).toBeVisible();
    expect(await page.evaluate(() => getComputedStyle(document.body).fontFamily)).not.toBe('');
    expect(await page.evaluate(() => document.fonts.size)).toBeGreaterThan(0);
  });
});

test('Windows app: a card is published, found and seen', async () => {
  test.setTimeout(90_000);
  await installed(async (_data, start) => {
    const page = await start();
    await join(page, 'Mona', unique('mona'));
    const d = await settings(page, 'My card');
    const city = unique('Mainz');
    await d.getByLabel('Headline').fill('Ask me about tea');
    await d.getByLabel('City').fill(city);
    await d.getByRole('button', { name: 'Add a contact' }).click();
    await d.getByLabel('Number or address').fill('mona@example.org');
    await d.getByRole('button', { name: 'Publish' }).click();
    await expect(d.getByText('Your card is published in Community.')).toBeVisible();
    await page.keyboard.press('Escape');
    await entry(page, 'Community').click();
    await page.getByLabel('Place').selectOption(city);
    const card = page.locator('ul.cards > li');
    await expect(card).toHaveCount(1);
    await card.locator('.face').click();
    const who = page.getByRole('dialog', { name: 'Mona' });
    await expect(who.getByRole('link', { name: 'mona@example.org' })).toBeVisible();
    await expect(who.getByRole('button', { name: 'Save as vCard' })).toBeVisible();
    await a11y(page, 'a card in the Windows app');
  });
});

test('Windows app: one folder has one key, however it is written', async () => {
  test.setTimeout(120_000);
  await installed(async (data, start, stop) => {
    let page = await start(data.replaceAll('\\', '/'));
    await join(page, 'Nils', unique('nils'));
    for (const folder of [data, data.toLowerCase(), `${data}\\.`]) {
      await stop();
      page = await start(folder);
      await expect(page.getByRole('navigation', { name: 'Conversations' })).toBeVisible();
    }
    // Without the right key the app says so, names the folder, and leaves the data alone.
    await stop();
    const before = readFileSync(path.join(data, 'Relay', 'state'));
    execFileSync('cmdkey', [`/delete:${data}.Relay`], { stdio: 'ignore' });
    page = await start();
    await expect(page.getByRole('heading', { name: 'Relay could not start' })).toBeVisible();
    await expect(page.getByText(path.join(data, 'Relay'), { exact: true })).toBeVisible();
    await expect(page.getByText('does not open the data in this folder')).toBeVisible();
    await a11y(page, 'the wrong key');
    await page.getByRole('button', { name: 'Try again' }).click();
    await expect(page.getByRole('heading', { name: 'Relay could not start' })).toBeVisible();
    expect(readFileSync(path.join(data, 'Relay', 'state')).equals(before)).toBe(true);
    expect(execFileSync('cmdkey', ['/list']).toString()).not.toContain(`${data}.Relay`);
  });
});
