import { createHmac } from 'node:crypto';
import { expect, type Page } from '@playwright/test';
import { a11y, device, entry, newChannel, PASSWORD, person, settings, signOut, START, test, write } from './help';

const inside = (page: Page) => expect(page.getByRole('navigation', { name: 'Conversations' })).toBeVisible();

test('only one tab uses the keys', async ({ browser }) => {
  const anna = await person(browser, 'Anna');
  const second = await anna.context.newPage();
  await second.goto(START);
  await expect(second.getByRole('heading', { name: 'Relay is open in another tab' })).toBeVisible();
  await second.getByRole('button', { name: 'Use here' }).click();
  await inside(second);
  await expect(anna.page.getByRole('heading', { name: 'Relay is open in another tab' })).toBeVisible();
});

test('a passkey opens the account without a password', async ({ browser }) => {
  test.skip(START !== '/', 'passkeys work in the React client only');
  const anna = await person(browser, 'Anna');
  const cdp = await anna.context.newCDPSession(anna.page);
  await cdp.send('WebAuthn.enable');
  await cdp.send('WebAuthn.addVirtualAuthenticator', { options: { protocol: 'ctap2', ctap2Version: 'ctap2_1', transport: 'internal', hasResidentKey: true, hasUserVerification: true, isUserVerified: true, hasPrf: true, automaticPresenceSimulation: true } });
  await settings(anna.page, 'Sign-in and security');
  await anna.page.getByRole('button', { name: 'Add passkey' }).click();
  await anna.page.getByLabel('Current password').fill(PASSWORD);
  await anna.page.getByRole('button', { name: 'Add passkey' }).last().click();
  await expect(anna.page.getByText('The passkey is ready.')).toBeVisible();
  await anna.page.getByRole('button', { name: 'Close' }).click();
  await signOut(anna.page);
  await anna.page.getByLabel('User name').fill(anna.user);
  await anna.page.getByRole('button', { name: 'Sign in with a passkey' }).click();
  await inside(anna.page);
  anna.check();
});

test('second factor, wrong password and recovery code', async ({ browser }) => {
  const anna = await person(browser, 'Anna');
  const { page } = anna;
  await settings(page, 'Sign-in and security');
  await page.getByRole('button', { name: /Second factor/ }).click();
  await page.getByRole('button', { name: 'Continue' }).click();
  await expect(page.getByRole('img', { name: /QR code/ })).toBeVisible();
  const key = (await page.locator('.qr + .code').textContent()) ?? '';
  await page.getByLabel(/Code from your authenticator/).fill(totp(key));
  await page.getByRole('button', { name: 'Set up' }).last().click();
  await expect(page.getByText('The second factor is on.')).toBeVisible();
  await page.getByRole('button', { name: 'Close' }).click();
  await signOut(page);

  await page.getByLabel('User name').fill(anna.user);
  await page.getByLabel('Password', { exact: true }).fill('falsches passwort hier');
  await page.getByRole('button', { name: 'Sign in', exact: true }).click();
  await expect(page.getByRole('alert').filter({ hasText: 'not correct' })).toBeVisible();
  await page.getByRole('button', { name: 'Forgot your password?' }).click();
  await page.getByRole('button', { name: 'Use recovery code' }).click();
  await page.getByLabel('Recovery code').fill(anna.code);
  await page.getByRole('button', { name: 'Sign in', exact: true }).click();
  // The next time step, because every code works only once.
  await page.getByLabel(/Code from your authenticator/).fill(totp(key, 1));
  await page.getByRole('button', { name: 'Sign in', exact: true }).click();
  await inside(page);
});

function totp(base32: string, step = 0) {
  let bits = '';
  for (const c of base32.replace(/\s/g, '')) bits += 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567'.indexOf(c).toString(2).padStart(5, '0');
  const key = Buffer.from(bits.match(/.{8}/g)?.map((b) => Number.parseInt(b, 2)) ?? []);
  const t = Buffer.alloc(8);
  t.writeBigUInt64BE(BigInt(Math.floor(Date.now() / 30_000) + step));
  const h = createHmac('sha1', key).update(t).digest();
  const o = (h.at(-1) ?? 0) & 15;
  return String((h.readUInt32BE(o) & 0x7fffffff) % 1_000_000).padStart(6, '0');
}

test('several lost devices are signed out one after the other, without waiting', async ({ browser }) => {
  test.slow();
  const { page, context, user, check } = await person(browser, 'Lea');
  await newChannel(page, 'Werkstatt');
  await write(page, 'Der Schlüssel liegt oben');
  const lost = [await device(browser, user), await device(browser, user)];
  for (const l of lost) {
    await entry(l.page, 'Werkstatt').click();
    await expect(l.page.getByText('Der Schlüssel liegt oben')).toBeVisible();
  }
  // With many channels, renewing the keys takes long. Here it takes until the test lets it go on.
  let go = () => {};
  const held = new Promise<void>((ok) => { go = ok; });
  await context.route('**/commits', async (r) => { await held; await r.continue(); });
  let removed = 0;
  page.on('request', (r) => { if (r.method() === 'DELETE' && r.url().includes('/v1/devices/')) removed++; });

  const d = await settings(page, 'Your devices');
  const rows = d.locator('.pane').getByRole('listitem');
  await expect(rows).toHaveCount(3);
  for (const n of [1, 2]) {
    await rows.nth(n).getByRole('button', { name: /^Sign out / }).click();
    await page.getByRole('dialog', { name: 'Sign out', exact: true }).getByRole('button', { name: 'Sign out', exact: true }).click();
    await expect(rows.nth(n).getByRole('status')).toHaveText('Signing out and renewing the keys …');
    await expect.poll(() => removed, `device ${n}`).toBe(n);
  }
  // Both are out already, although the keys are still waiting: nothing of the conversations is left on their screens.
  for (const l of lost) await expect(l.page.getByLabel('User name')).toBeVisible({ timeout: 5000 });
  for (const l of lost) expect((await l.page.context().request.get(new URL('/v1/me', l.page.url()).href)).status()).toBe(401);
  await a11y(page, 'devices while signing out');
  // Pressing again does nothing.
  await rows.nth(1).getByRole('button', { name: /^Sign out / }).click({ force: true });
  await expect(page.getByRole('dialog', { name: 'Sign out', exact: true })).toHaveCount(0);
  go();
  await expect(rows).toHaveCount(1);
  await expect(rows.getByText('this device')).toBeVisible();
  await expect(d.getByRole('heading', { name: 'Your devices', level: 3 })).toBeFocused();
  await page.keyboard.press('Escape');
  await write(page, 'Jetzt liegt er woanders');
  check();
});

test('a device that could not be signed out stays in the list, and says why', async ({ browser }) => {
  const { page, context, user } = await person(browser, 'Tom');
  await device(browser, user);
  await context.route('**/v1/devices/*', (r) => r.abort());
  const d = await settings(page, 'Your devices');
  const rows = d.locator('.pane').getByRole('listitem');
  const row = rows.nth(1);
  await row.getByRole('button', { name: /^Sign out / }).click();
  await page.getByRole('dialog', { name: 'Sign out', exact: true }).getByRole('button', { name: 'Sign out', exact: true }).click();
  await expect(row.getByRole('alert')).toContainText(/\w/);
  await expect(row.getByRole('status')).toHaveText('');
  await context.unroute('**/v1/devices/*');
  await row.getByRole('button', { name: /^Sign out / }).click();
  await page.getByRole('dialog', { name: 'Sign out', exact: true }).getByRole('button', { name: 'Sign out', exact: true }).click();
  await expect(rows).toHaveCount(1);
});
