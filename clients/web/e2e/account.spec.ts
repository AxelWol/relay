import { createHmac } from 'node:crypto';
import { expect, type Page } from '@playwright/test';
import { PASSWORD, person, START, test } from './help';

async function signOut(page: Page) {
  await page.getByRole('button', { name: 'Settings' }).click();
  await page.getByRole('button', { name: 'Sign out', exact: true }).last().click();
  await page.getByRole('dialog', { name: 'Sign out' }).getByRole('button', { name: 'Sign out' }).click();
  await expect(page.getByRole('heading', { name: /^Sign in to / })).toBeVisible();
}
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
  await anna.page.getByRole('button', { name: 'Settings' }).click();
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
  await page.getByRole('button', { name: 'Settings' }).click();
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
