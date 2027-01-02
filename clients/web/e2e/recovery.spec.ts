import { readFileSync } from 'node:fs';
import { expect, type Page } from '@playwright/test';
import { a11y, DEV, device, entry, mailCode, PASSWORD, person, settings, signOut, START, startChat, test, write } from './help';

test.skip(!DEV, 'needs the throw-away server');

const NEW = 'neues pferd batterie';
const inside = (page: Page) => expect(page.getByRole('navigation', { name: 'Conversations' })).toBeVisible();
async function giveMail(page: Page, address: string) {
  const d = await settings(page, 'Notifications');
  await d.getByRole('button', { name: 'Set address' }).click();
  await d.getByLabel('E-mail address', { exact: true }).fill(address);
  await d.getByLabel('Current password').fill(PASSWORD);
  await d.getByRole('button', { name: 'Send code' }).click();
  await expect(d.getByText(`We sent a code to ${address}.`)).toBeVisible();
  await d.getByLabel('Code from the e-mail').fill(await mailCode(address));
  await d.getByRole('button', { name: 'Confirm address' }).click();
  await expect(d.getByText(`Confirmed: ${address}`)).toBeVisible();
  return d;
}

test('key file, notifications and a forgotten password on a signed-in device', async ({ browser }) => {
  test.setTimeout(120_000);
  const anna = await person(browser, 'Anna');
  const { page } = anna;
  const address = `${anna.user}@example.org`;
  // Without an address, the way to a new password leads to the place where it is set.
  let d = await settings(page, 'Sign-in and security');
  await d.getByRole('button', { name: 'Change password' }).click();
  await d.getByRole('button', { name: 'Forgot your password?' }).click();
  await d.getByRole('button', { name: 'Set address' }).click();
  await expect(d.getByRole('heading', { name: 'Notifications', level: 3 })).toBeVisible();
  d = await giveMail(page, address);
  await d.getByLabel('On your devices, while Relay is open').selectOption({ label: 'At most once an hour' });
  await d.getByLabel('By e-mail, when you have not read something').selectOption({ label: 'At most once a day' });
  await a11y(page, 'settings with e-mail');

  await settings(page, 'Sign-in and security');
  await d.getByRole('button', { name: 'Save key file' }).click();
  await d.getByLabel('Current password').fill(PASSWORD);
  await d.getByLabel(/^Passphrase for the file/).fill('drei kleine worte');
  const saved = page.waitForEvent('download');
  await d.getByRole('button', { name: 'Save key file' }).last().click();
  const file = await saved;
  expect(file.suggestedFilename()).toBe(`relay-${anna.user}.relaykey`);
  const path = await file.path();
  await expect(d.getByText('The key file was saved.')).toBeVisible();

  await d.getByRole('button', { name: 'Change password' }).click();
  await d.getByRole('button', { name: 'Forgot your password?' }).click();
  await d.getByRole('button', { name: 'Send code' }).click();
  await d.getByLabel('Code from the e-mail').fill(await mailCode(address, 1));
  await d.getByLabel('New password').fill(NEW);
  await d.getByRole('button', { name: 'Change password' }).last().click();
  await expect(d.getByText(/^Password changed/)).toBeVisible();

  // The choice is still there after a reload.
  await page.reload();
  await inside(page);
  await expect((await settings(page, 'Notifications')).getByLabel('On your devices, while Relay is open')).toHaveValue('hourly');
  await signOut(page);
  await page.getByRole('button', { name: 'Forgot your password?' }).click();
  await page.getByRole('button', { name: 'Use key file' }).click();
  await page.getByLabel('Key file', { exact: true }).setInputFiles({ name: 'falsch.relaykey', mimeType: 'text/plain', buffer: Buffer.from('{}') });
  await page.getByRole('button', { name: 'Sign in', exact: true }).click();
  await expect(page.getByRole('alert').filter({ hasText: 'not a key file' })).toBeVisible();
  await page.getByLabel('Key file', { exact: true }).setInputFiles(path);
  await page.getByRole('button', { name: 'Sign in', exact: true }).click();
  await page.getByLabel('Passphrase of the key file').fill('drei kleine worte');
  await page.getByRole('button', { name: 'Sign in', exact: true }).click();
  await inside(page);
  anna.check();
});

test('a new start by e-mail, and the way back to the old messages', async ({ browser }) => {
  test.setTimeout(120_000);
  const [anna, ben] = await Promise.all([person(browser, 'Anna'), person(browser, 'Ben')]);
  const address = `${ben.user}@example.org`;
  await giveMail(ben.page, address);
  await ben.page.keyboard.press('Escape');
  await startChat(anna.page, ben.user);
  await write(anna.page, 'vor dem Verlust');
  await entry(ben.page, /^Anna/).click();
  await expect(ben.page.locator('.body', { hasText: 'vor dem Verlust' })).toBeVisible();
  await ben.page.getByRole('button', { name: 'New channel' }).click();
  await ben.page.getByRole('dialog').getByLabel('Name', { exact: true }).fill('Notizen');
  await ben.page.getByRole('button', { name: 'Create channel' }).click();
  await expect(ben.page.getByRole('heading', { name: 'Notizen' })).toBeVisible();
  await write(ben.page, 'nur für mich');
  await signOut(ben.page);

  const { page } = ben;
  await page.getByRole('button', { name: 'Forgot your password?' }).click();
  await page.getByRole('button', { name: 'New start with an e-mail' }).click();
  await a11y(page, 'new start');
  await page.getByLabel('User name').fill(ben.user);
  await page.getByRole('button', { name: 'Send code' }).click();
  await page.getByLabel('Code from the e-mail').fill('AAAAA-AAAAA');
  await page.getByLabel('New password').fill(NEW);
  await page.getByRole('button', { name: 'Start with new keys' }).click();
  await expect(page.getByRole('alert').filter({ hasText: 'not correct or too old' })).toBeVisible();
  await page.getByLabel('Code from the e-mail').fill(await mailCode(address, 1));
  await page.getByRole('button', { name: 'Start with new keys' }).click();
  await page.getByLabel('I wrote the code down').check();
  await page.getByRole('button', { name: 'Start chatting' }).click();
  await inside(page);

  // Anna is told, and decides.
  await expect(anna.page.getByText(/Ben started with new keys, for example/)).toBeVisible();
  await a11y(anna.page, 'new keys');
  await anna.page.getByRole('button', { name: 'Let Ben in again' }).click();
  await entry(page, /^Anna/).click();
  await write(anna.page, 'willkommen zurück');
  await expect(page.locator('.body', { hasText: 'willkommen zurück' })).toBeVisible();
  // New members of a letter may read what was written before, so somebody who comes back may, too.
  await expect(page.locator('.body', { hasText: 'vor dem Verlust' })).toBeVisible();
  await entry(page, /^Notizen/).click();
  await expect(page.getByRole('heading', { name: 'Notizen' })).toBeVisible();
  await expect(page.locator('.body', { hasText: 'nur für mich' })).toHaveCount(0);

  // The old recovery code turns up again.
  const d = await settings(page, 'Sign-in and security');
  await d.getByLabel('Open with').selectOption({ label: 'Recovery code' });
  await d.getByLabel('Recovery code', { exact: true }).fill(ben.code);
  await a11y(page, 'settings with earlier keys');
  await d.getByRole('button', { name: 'Open earlier messages' }).click();
  await expect(d.getByText('You can read the earlier messages again.')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.locator('.body', { hasText: 'nur für mich' })).toBeVisible();
  anna.check();
  ben.check();
});

test('a stolen device is worth nothing after new keys', async ({ browser }) => {
  test.setTimeout(150_000);
  const [anna, ben] = await Promise.all([person(browser, 'Anna'), person(browser, 'Ben')]);
  await startChat(anna.page, ben.user);
  await write(anna.page, 'vor dem Diebstahl');
  const { page } = ben;
  await entry(page, /^Anna/).click();
  await expect(page.locator('.body', { hasText: 'vor dem Diebstahl' })).toBeVisible();
  const { page: stolen } = await device(browser, ben.user);

  const d = await settings(page, 'Your devices');
  await expect(d.getByRole('heading', { name: 'A device was stolen' })).toBeVisible();
  await d.getByRole('button', { name: 'Start with new keys' }).click();
  await a11y(page, 'a stolen device');
  await d.getByLabel('Recovery code', { exact: true }).fill(anna.code);
  await d.getByLabel('New password').fill(NEW);
  await d.getByRole('button', { name: 'Start with new keys' }).last().click();
  await expect(d.getByRole('alert').filter({ hasText: 'not correct' })).toBeVisible();
  await d.getByLabel('Recovery code', { exact: true }).fill(ben.code);
  await d.getByRole('button', { name: 'Start with new keys' }).last().click();
  const code = (await page.getByTestId('recovery-code').textContent()) ?? '';
  expect(code).not.toBe(ben.code);
  await page.getByLabel('I wrote the code down').check();
  await page.getByRole('button', { name: 'Start chatting' }).click();
  await inside(page);

  // Whoever has the device is out, and the old password does not help.
  await expect(stolen.getByRole('heading', { name: /^Sign in to / })).toBeVisible({ timeout: 30_000 });
  await stolen.goto(START);
  await stolen.getByLabel('User name').fill(ben.user);
  await stolen.getByLabel('Password', { exact: true }).fill(PASSWORD);
  await stolen.getByRole('button', { name: 'Sign in', exact: true }).click();
  await expect(stolen.getByRole('alert').filter({ hasText: 'not correct' })).toBeVisible();

  // What was there moved along. Anna is asked once.
  await entry(page, /^Anna/).click();
  await expect(page.locator('.body', { hasText: 'vor dem Diebstahl' })).toBeVisible();
  await expect(anna.page.getByText(/Ben started with new keys, for example/)).toBeVisible();
  await anna.page.getByRole('button', { name: 'Let Ben in again' }).click();
  await write(anna.page, 'nur für das neue Gerät');
  await expect(page.locator('.body', { hasText: 'nur für das neue Gerät' })).toBeVisible();
  await write(page, 'ich bin es');
  await expect(anna.page.locator('.body', { hasText: 'ich bin es' })).toBeVisible();
  anna.check();
  ben.check();
});

test('consent to recovery by the organisation can be given and taken back', async ({ browser }) => {
  const { page, context } = await person(browser, 'Olga');
  // The test server does not offer it, because then every sign-up would ask. So it is added here.
  const vectors = JSON.parse(readFileSync('../../docs/api-vectors.json', 'utf8')) as { suites: { crypto_profile: string; org_recovery: { public_key: string } }[] };
  const sent: (string | null)[] = [];
  const offer = (info: Record<string, unknown>) => ({ ...info, org_recovery: { public_key: vectors.suites.find((s) => s.crypto_profile === info['crypto_profile'])?.org_recovery.public_key, threshold: 2, shares: 3 } });
  await context.route('**/.well-known/relay', async (r) => {
    const answer = await r.fetch();
    await r.fulfill({ response: answer, json: offer(await answer.json() as Record<string, unknown>) });
  });
  await context.route('**/v1/sync?*', async (r) => {
    // A waiting request ends when the page closes.
    const answer = await r.fetch().catch(() => null);
    if (!answer) return;
    const news = await answer.json() as { server: Record<string, unknown> };
    await r.fulfill({ response: answer, json: { ...news, server: offer(news.server) } });
  });
  await context.route('**/v1/me', async (r) => {
    const answer = await r.fetch();
    await r.fulfill({ response: answer, json: { ...await answer.json() as object, org_recovery: !!sent.at(-1) } });
  });
  await context.route('**/v1/me/org-recovery', async (r) => { sent.push((r.request().postDataJSON() as { sealed: string | null }).sealed); await r.fulfill({ status: 204 }); });
  await page.reload();
  await inside(page);
  const d = await settings(page, 'Sign-in and security');
  await expect(d.getByText('You did not agree.')).toBeVisible();
  await d.getByRole('button', { name: 'Agree', exact: true }).click();
  await expect(d.getByText('You agreed. 2 administrators together can open your account.')).toBeVisible();
  await a11y(page, 'consent to recovery');
  await d.getByRole('button', { name: 'Withdraw consent' }).click();
  await expect(d.getByText('You did not agree.')).toBeVisible();
  expect(sent).toEqual([expect.any(String), null]);
});
