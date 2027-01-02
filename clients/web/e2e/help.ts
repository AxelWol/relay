import { AxeBuilder } from '@axe-core/playwright';
import { readdirSync, readFileSync } from 'node:fs';
import { type Browser, type BrowserContext, expect, type Locator, type Page, test as base } from '@playwright/test';

const windows: BrowserContext[] = [];
/** Closes the windows of `person` after each test, so they do not slow down the next ones. */
export const test = base.extend<{ tidy: void }>({
  // eslint-disable-next-line no-empty-pattern
  tidy: [async ({}, use) => { await use(); await Promise.all(windows.splice(0).map((w) => w.close())); }, { auto: true }],
});

/** The same tests check both clients: `RELAY_CLIENT=rust` for the one written in Rust. */
export const START = process.env['RELAY_CLIENT'] === 'rust' ? '/app-rs/' : '/';
export const PASSWORD = 'korrekt pferd batterie';
let n = 0;
export const unique = (name: string) => `${name}${Date.now().toString(36)}${process.pid.toString(36)}${n++}`;

/** Every error on the page counts, also anything the security headers block. */
export function strict(page: Page) {
  const problems: string[] = [];
  page.on('console', (m) => { if (m.type() === 'error' && !/status of (4\d\d|5\d\d)|ERR_INTERNET_DISCONNECTED|Failed to fetch/.test(m.text())) problems.push(m.text()); });
  page.on('pageerror', (e) => problems.push(String(e)));
  return () => expect(problems).toEqual([]);
}
export async function register(page: Page, user: string, name: string, invite?: string): Promise<string> {
  await page.goto(START + (invite ? `#invite=${invite}` : ''));
  if (!invite) await page.getByRole('button', { name: 'Create account' }).click();
  await page.getByLabel('Your name').fill(name);
  await page.getByLabel('User name').fill(user);
  await page.getByLabel('Password', { exact: true }).fill(PASSWORD);
  await page.getByRole('button', { name: 'Create account' }).click();
  const code = (await page.getByTestId('recovery-code').textContent()) ?? '';
  await page.getByLabel('I wrote the code down').check();
  await page.getByRole('button', { name: 'Start chatting' }).click();
  await expect(page.getByRole('navigation', { name: 'Conversations' })).toBeVisible();
  return code;
}
export async function person(browser: Browser, name: string, invite?: string) {
  const context = await browser.newContext();
  windows.push(context);
  const page = await context.newPage();
  const check = strict(page);
  const user = unique(name.toLowerCase());
  const code = await register(page, user, name, invite);
  return { page, context, user, code, check };
}
/** The folder of the throw-away server. Missing when the tests run against another server. */
export const DEV = process.env['RELAY_DEV_DIR'];
export const administrator = (browser: Browser) => person(browser, 'Ada', readFileSync(`${DEV}/invite`, 'utf8'));
/** The code in the newest e-mail with one to this address, after `before` earlier ones. */
export async function mailCode(address: string, before = 0): Promise<string> {
  const code = /^\s*(\w{5}-\w{5})\s*$/m;
  const letters = () => readdirSync(DEV ?? '').filter((f) => f.endsWith('.txt')).toSorted((a, b) => Number.parseInt(a, 10) - Number.parseInt(b, 10))
    .map((f) => readFileSync(`${DEV}/${f}`, 'utf8')).filter((l) => l.includes(`<${address}>`) && code.test(l));
  await expect.poll(() => letters().length).toBeGreaterThan(before);
  return code.exec(letters().at(-1) ?? '')?.[1] ?? '';
}
/** Goes to one area of a dialog. On phones, the names of the areas are behind a button. */
export async function area(d: Locator, name: string) {
  const menu = d.getByRole('button', { name: 'Areas', exact: true });
  if (await menu.isVisible() && await menu.getAttribute('aria-expanded') === 'false') await menu.click();
  await d.getByRole('navigation', { name: 'Areas' }).getByRole('button', { name, exact: true }).click();
  await expect(d.getByRole('heading', { name, exact: true, level: 3 })).toBeVisible();
  return d;
}
/** Opens the settings, or goes on to another area of them. */
export async function settings(page: Page, name?: string) {
  const d = page.getByRole('dialog', { name: 'Settings', exact: true });
  if (await d.count() === 0) await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await expect(d).toBeVisible();
  return name ? area(d, name) : d;
}
export async function signOut(page: Page) {
  const d = await settings(page, 'Profile');
  await d.getByRole('button', { name: 'Sign out', exact: true }).click();
  await page.getByRole('dialog', { name: 'Sign out' }).getByRole('button', { name: 'Sign out' }).click();
  await expect(page.getByRole('heading', { name: /^Sign in to / })).toBeVisible();
}
export async function write(page: Page, text: string, shown = text) {
  await page.getByRole('textbox', { name: /^Message to/ }).fill(text);
  // On a phone, Enter begins a new line.
  if (await page.evaluate(() => matchMedia('(hover: none) and (pointer: coarse)').matches)) await page.getByRole('button', { name: 'Send', exact: true }).click();
  else await page.keyboard.press('Enter');
  await expect(page.locator('li[id^="m-"] .body').last()).toContainText(shown);
}
export async function startChat(page: Page, user: string) {
  await page.getByRole('button', { name: 'New message' }).click();
  await page.getByLabel('Who do you want to write to?').fill(user);
  await page.getByRole('dialog').getByRole('listitem').getByRole('button').first().click();
  await page.getByRole('button', { name: 'Start conversation' }).click();
  await expect(page.getByRole('dialog')).toHaveCount(0); // Until then, the conversation before is still there.
  await expect(page.getByRole('textbox', { name: /^Message to/ })).toBeVisible();
}
export async function a11y(page: Page, what: string) {
  await page.waitForTimeout(250);
  // Half open, a dialog has too little contrast.
  await page.evaluate(() => Promise.allSettled(document.getAnimations().map((a) => a.finished)));
  const r = await new AxeBuilder({ page }).withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa', 'best-practice']).analyze();
  expect(r.violations.map((v) => `${what}: ${v.id} ${v.nodes.map((x) => x.target.join(' ')).join(' | ')}`)).toEqual([]);
}

/** The contrast of two colours as `getComputedStyle` gives them, from 1 to 21 (WCAG 1.4.3, 1.4.11). */
export function contrast(a: string, b: string): number {
  const light = (c: string) => (c.match(/[\d.]+/g) ?? []).slice(0, 3).map((v) => Number(v) / 255).map((v) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4)).reduce((sum, v, i) => sum + v * ([0.2126, 0.7152, 0.0722][i] ?? 0), 0);
  const [x, y] = [light(a), light(b)];
  return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
}

/** A small PDF, one page per entry. */
export function pdf(pages: string[]): Buffer {
  const objects = ['<</Type/Catalog/Pages 2 0 R>>', `<</Type/Pages/Count ${pages.length}/Kids[${pages.map((_, i) => `${4 + 2 * i} 0 R`).join(' ')}]>>`, '<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>'];
  pages.forEach((text, i) => {
    const body = `BT /F 24 Tf 40 320 Td (${text}) Tj ET`;
    objects.push(`<</Type/Page/Parent 2 0 R/MediaBox[0 0 300 400]/Resources<</Font<</F 3 0 R>>>>/Contents ${5 + 2 * i} 0 R>>`, `<</Length ${body.length}>>stream\n${body}\nendstream`);
  });
  let out = '%PDF-1.7\n';
  const at = objects.map((o, i) => { const p = out.length; out += `${i + 1} 0 obj\n${o}\nendobj\n`; return p; });
  const x = out.length;
  out += `xref\n0 ${at.length + 1}\n0000000000 65535 f \n${at.map((p) => `${String(p).padStart(10, '0')} 00000 n \n`).join('')}trailer<</Size ${at.length + 1}/Root 1 0 R>>\nstartxref\n${x}\n%%EOF`;
  return Buffer.from(out, 'latin1');
}
/** Half a second of a real video, recorded by the browser itself. */
export async function video(page: Page): Promise<Buffer> {
  return Buffer.from(await page.evaluate(async () => {
    const c = Object.assign(document.createElement('canvas'), { width: 160, height: 90 });
    const g = c.getContext('2d');
    const r = new MediaRecorder(c.captureStream(20), { mimeType: 'video/webm' });
    const parts: Blob[] = [];
    r.ondataavailable = (e) => parts.push(e.data);
    const done = new Promise((ok) => { r.onstop = ok; });
    r.start(100);
    // The very first recording of a browser starts late, so go by what has arrived.
    for (let i = 0; i < 200 && (i < 10 || parts.reduce((x, p) => x + p.size, 0) < 1500); i++) { if (g) { g.fillStyle = `hsl(${i * 36} 80% 50%)`; g.fillRect(0, 0, 160, 90); } await new Promise((ok) => setTimeout(ok, 50)); }
    r.stop();
    await done;
    const bytes = new Uint8Array(await new Blob(parts).arrayBuffer());
    return btoa(String.fromCharCode(...bytes));
  }), 'base64');
}
export const PNG = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAoAAAAKCAYAAACNMs+9AAAAFUlEQVR42mNk+M9Qz0AEYBxVSF+FABJADveWkH6oAAAAAElFTkSuQmCC', 'base64');
/** A conversation in the list. New ones are there twice: at the top and at their usual place. */
/** Conversations in the list or in a part of it, without the buttons of their menus. */
export const entries = (within: Locator, name?: string | RegExp) => within.getByRole('button', name === undefined ? {} : { name }).and(within.page().locator('.entry'));
export const entry = (page: Page, name: string | RegExp) => entries(page.getByRole('navigation', { name: 'Conversations' }), name).last();
/** The same account on one more device. */
export async function device(browser: Browser, user: string) {
  const context = await browser.newContext();
  windows.push(context);
  const page = await context.newPage();
  const check = strict(page);
  await page.goto(START);
  await page.getByLabel('User name').fill(user);
  await page.getByLabel('Password', { exact: true }).fill(PASSWORD);
  await page.getByRole('button', { name: 'Sign in', exact: true }).click();
  await expect(page.getByRole('navigation', { name: 'Conversations' })).toBeVisible();
  return { page, check };
}
export async function newChannel(page: Page, name: string, level: 'Postcard' | 'Letter' = 'Letter') {
  await page.getByRole('button', { name: 'New channel' }).click();
  await page.getByRole('dialog').getByLabel('Name', { exact: true }).fill(name);
  await page.getByRole('radio', { name: new RegExp(`^${level}`) }).check();
  await page.getByRole('button', { name: 'Create channel' }).click();
  await expect(page.getByRole('heading', { name, level: 1 })).toBeVisible();
}
