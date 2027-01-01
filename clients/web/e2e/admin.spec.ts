import { expect, type Page } from '@playwright/test';
import { a11y, administrator, area, DEV, entry, person, startChat, test, unique, write } from './help';

test.skip(!DEV, 'needs the throw-away server');

async function admin(page: Page, name: string) {
  if (await page.getByRole('dialog', { name: 'Administration' }).count() === 0) await page.getByRole('button', { name: 'Administration' }).click();
  const d = page.getByRole('dialog', { name: 'Administration' });
  return area(d, name);
}
async function channel(page: Page, name: string, level?: RegExp) {
  await page.getByRole('button', { name: 'New channel' }).click();
  await page.getByRole('dialog').getByLabel('Name', { exact: true }).fill(name);
  if (level) await page.getByLabel(level).check();
  await page.getByRole('button', { name: 'Create channel' }).click();
  await expect(page.getByRole('heading', { name })).toBeVisible();
}

test('groups give many people access at once', async ({ browser }) => {
  test.setTimeout(120_000);
  const [ada, ben] = await Promise.all([administrator(browser), person(browser, 'Ben')]);
  const { page } = ada;
  const crowd = unique('Belegschaft ');
  const board = unique('Vorstand ');

  let d = await admin(page, 'Groups');
  for (const name of [crowd, board]) {
    await d.getByRole('button', { name: 'New group' }).click();
    await expect(d.getByLabel('Name of the group')).toBeFocused();
    await d.getByLabel('Name of the group').fill(name);
    await d.getByRole('button', { name: 'Create group' }).click();
    // The form goes away, and the keyboard goes on where it was opened.
    await expect(d.getByLabel('Name of the group')).toHaveCount(0);
    await expect(d.getByRole('button', { name: 'New group' })).toBeFocused();
    await d.getByLabel('Find in this list').fill(name);
    await expect(d.getByRole('button', { name: new RegExp(`^${name} 0 people`) })).toBeVisible();
    await d.getByLabel('Find in this list').fill('');
  }
  await d.getByLabel('Find in this list').fill(board);
  await d.getByRole('button', { name: new RegExp(`^${board}`) }).click();
  await d.getByLabel('Add to the group').fill(ben.user);
  await d.getByRole('button', { name: new RegExp(`^Ben @${ben.user}`) }).click();
  await expect(d.getByRole('button', { name: new RegExp(`^${board} 1 person`) })).toBeVisible();

  // 111 of several thousand people, without opening one of them.
  d = await admin(page, 'Accounts');
  await expect(d.getByText(/^50 of \d{4}$/)).toBeVisible();
  await d.getByRole('button', { name: 'Show more' }).click();
  await expect(d.getByText(/^100 of \d{4}$/)).toBeVisible();
  await d.getByLabel('Find by name').fill('Person 12');
  await expect(d.getByText('50 of 111')).toBeVisible();
  await d.getByLabel('Select everybody shown').check();
  await expect(d.getByText('50 accounts selected')).toBeVisible();
  await d.getByLabel('Select everybody found (111)').check();
  await expect(d.getByText('111 accounts selected')).toBeVisible();
  await d.getByLabel('What should happen?').selectOption({ label: 'Put into group' });
  const bulk = d.locator('.bulk');
  await bulk.getByLabel('Group', { exact: true }).fill(crowd);
  await bulk.getByRole('button', { name: new RegExp(`^${crowd}`) }).click();
  await a11y(page, 'accounts with selection');
  await bulk.getByRole('button', { name: 'Apply' }).click();
  await page.getByRole('dialog', { name: 'Put into group' }).getByRole('button', { name: 'Put into group' }).click();
  await expect(d.getByText('111 accounts changed')).toBeVisible();
  await page.keyboard.press('Escape');

  // An open channel: everybody in the group is in at once.
  const news = unique('Aktuelles ');
  await channel(page, news, /Postcard/);
  await page.getByRole('button', { name: /^Postcard/ }).click();
  const pane = page.getByRole('complementary');
  await pane.getByLabel('Give a group access').fill(crowd);
  await pane.getByRole('button', { name: new RegExp(`^${crowd}`) }).click();
  await expect(pane.getByRole('heading', { name: 'People (112)' })).toBeVisible();
  await pane.getByLabel('Find in this list').fill('Person 1234');
  await expect(pane.getByRole('button', { name: /^Person 1234/ })).toBeVisible();
  await expect(pane.getByText('1 of 1', { exact: true })).toBeVisible();

  // An encrypted channel: the server may not add anybody, so a person has to let them in.
  const secret = unique('Strategie ');
  await channel(page, secret);
  await write(page, 'Schon vorher da');
  await pane.getByLabel('Give a group access').fill(board);
  await pane.getByRole('button', { name: new RegExp(`^${board}`) }).click();
  await expect(pane.getByText(new RegExp(`1 person of ${board} is not in this encrypted channel yet`))).toBeVisible();
  await a11y(page, 'details with groups');
  await expect(ben.page.getByRole('button', { name: new RegExp(secret) })).toHaveCount(0);
  await pane.getByRole('button', { name: 'Check and add' }).click();
  await page.getByRole('dialog').getByRole('button', { name: 'Check and add' }).click();
  await entry(ben.page, new RegExp(secret)).click();
  await write(page, 'Hallo Vorstand');
  await expect(ben.page.locator('.body', { hasText: 'Hallo Vorstand' })).toBeVisible();

  // Out of the group, out of the channel.
  d = await admin(page, 'Groups');
  await d.getByLabel('Find in this list').fill(board);
  await d.getByRole('button', { name: new RegExp(`^${board}`) }).click();
  await d.getByRole('button', { name: 'Remove Ben' }).click();
  await expect(ben.page.getByRole('button', { name: new RegExp(secret) })).toHaveCount(0);
  ada.check();
  ben.check();
});

test('new members see only what is open to them', async ({ browser }) => {
  const ada = await administrator(browser);
  const { page } = ada;
  const [hall, inner] = [unique('Empfang '), unique('Intern ')];
  for (const [name, fresh] of [[hall, true], [inner, false]] as const) {
    await page.getByRole('button', { name: 'New channel' }).click();
    const d = page.getByRole('dialog');
    await d.getByLabel('Name', { exact: true }).fill(name);
    await d.getByLabel(/Postcard/).check();
    await d.getByLabel(/Everybody on this server/).check();
    if (fresh) await d.getByLabel('Open to new members').check();
    await d.getByRole('button', { name: 'Create channel' }).click();
    await expect(page.getByRole('heading', { name })).toBeVisible();
  }
  let d = await admin(page, 'Accounts');
  await d.getByRole('button', { name: 'Invite people' }).click();
  await d.getByLabel('As', { exact: true }).selectOption({ label: 'New member' });
  await d.getByRole('button', { name: 'Create invitation link' }).click();
  const invite = /invite=([\w-]+)/.exec((await d.locator('.code').textContent()) ?? '')?.[1];
  const neo = await person(browser, 'Neo', invite);
  await expect(neo.page.getByText('You are new here.')).toBeVisible();
  for (const name of ['New message', 'New channel', 'Teams']) await expect(neo.page.getByRole('button', { name, exact: true })).toHaveCount(0);
  await neo.page.getByRole('button', { name: 'Find channels' }).click();
  await neo.page.getByLabel('Name or topic').fill(inner);
  await expect(neo.page.getByRole('button', { name: `Join ${inner}` })).toHaveCount(0);
  await neo.page.getByLabel('Name or topic').fill(hall);
  await neo.page.getByRole('button', { name: `Join ${hall}` }).click();
  await write(neo.page, 'Guten Tag');

  // An administrator lets the person in further. The overview leads to those who wait.
  d = await admin(page, 'Overview');
  await d.getByRole('definition').first().waitFor();
  await d.getByRole('button', { name: 'New members waiting' }).click();
  await expect(d.getByRole('heading', { name: 'Accounts', level: 3 })).toBeVisible();
  await expect(d.getByLabel('Role', { exact: true })).toHaveValue('newcomer');
  await d.getByLabel('Find by name').fill(neo.user);
  await d.getByLabel(new RegExp(`Select Neo @${neo.user}`)).check();
  await d.getByRole('button', { name: 'Apply' }).click();
  await expect(d.getByText('1 account changed')).toBeVisible();
  await expect(neo.page.getByRole('button', { name: 'New channel' })).toBeVisible();
  await expect(neo.page.getByText('You are new here.')).toHaveCount(0);

  // Channels, in order without reading them.
  d = await admin(page, 'Channels');
  await d.getByLabel('Find in this list').fill(inner);
  await d.getByRole('button', { name: new RegExp(`^${inner}`) }).click();
  await d.getByRole('button', { name: 'Close for everybody' }).click();
  await expect(d.getByRole('button', { name: new RegExp(`^${inner}.*archived`) })).toBeVisible();
  ada.check();
  neo.check();
});

test('settings, teams, log and a test e-mail', async ({ browser }) => {
  test.setTimeout(120_000);
  const ada = await administrator(browser);
  const { page } = ada;
  for (const area of ['Overview', 'Server settings', 'Accounts', 'Groups', 'Teams', 'Channels', 'Log']) {
    await admin(page, area);
    await page.waitForTimeout(300);
    await a11y(page, area);
  }
  let d = await admin(page, 'Overview');
  await d.getByLabel('Address', { exact: true }).fill('ada@example.org');
  await d.getByRole('button', { name: 'Send a test e-mail' }).click();
  await expect(d.getByText('The mail server accepted the message.')).toBeVisible();

  d = await admin(page, 'Server settings');
  await expect(d.getByLabel('Name of the server')).toHaveValue('Relay Test');
  await d.getByLabel('Address of the imprint').fill('kein link');
  await d.getByLabel('Address of the imprint').fill('https://example.org/impressum');
  await d.getByRole('button', { name: 'Save' }).click();
  await expect(d.getByText('Saved')).toBeVisible();
  const start = await (await browser.newContext()).newPage();
  await start.goto('/');
  await expect(start.getByRole('link', { name: 'Imprint' })).toHaveAttribute('href', 'https://example.org/impressum');

  // The look of the organisation: at once for everybody who is signed in, and before signing in.
  const color = (p: Page) => p.evaluate(() => { const b = document.querySelector('.primary'); return b && getComputedStyle(b).backgroundColor; });
  await d.getByLabel('Colour of your organisation').fill('#7a1fa2');
  await d.getByRole('button', { name: 'Save' }).click();
  await expect.poll(() => color(page)).toBe('rgb(122, 31, 162)');
  await d.getByLabel('Upload a logo').setInputFiles({ name: 'logo.svg', mimeType: 'image/svg+xml', buffer: Buffer.from('<svg xmlns="http://www.w3.org/2000/svg" width="90" height="30"><rect width="90" height="30" fill="#7a1fa2"/></svg>') });
  const mark = page.locator('.side > header img.logo');
  await expect(mark).toBeVisible();
  await expect.poll(() => mark.evaluate((i: HTMLImageElement) => i.naturalWidth)).toBe(480);
  await expect(page).toHaveTitle(/Relay Test$/);
  await a11y(page, 'the look of an organisation');
  await start.reload();
  await expect(start.locator('.brand img.logo')).toBeVisible();
  await expect(start.locator('.brand .name')).toHaveText('Relay Test');
  await expect.poll(() => color(start)).toBe('rgb(122, 31, 162)');
  await d.getByRole('button', { name: 'Remove logo' }).click();
  await d.getByLabel('Colour of your organisation').fill('');
  await d.getByRole('button', { name: 'Save' }).click();
  await expect(mark).toHaveCount(0);
  await expect.poll(() => color(page)).not.toBe('rgb(122, 31, 162)');
  await start.context().close();

  d = await admin(page, 'Teams');
  const team = unique('Technik ');
  await d.getByRole('button', { name: 'New team' }).click();
  await d.getByLabel('Name of the team').fill(team);
  await d.getByRole('button', { name: 'Create team' }).click();
  await d.getByLabel('Find in this list').fill(team);
  await d.getByRole('button', { name: new RegExp(`^${team}`) }).click();
  await d.getByLabel('Add to the team').fill('Person 1234');
  await d.getByRole('button', { name: /^Person 1234 @user1234/ }).click();
  await expect(d.getByRole('button', { name: new RegExp(`^${team} 2 people`) })).toBeVisible();
  await d.getByRole('button', { name: 'Delete team' }).click();
  await page.getByRole('dialog', { name: 'Delete team' }).getByRole('button', { name: 'Delete team' }).click();
  await expect(d.getByRole('button', { name: new RegExp(`^${team}`) })).toHaveCount(0);

  d = await admin(page, 'Log');
  await expect(d.getByText('settings.changed').first()).toBeVisible();
  await expect(d.getByText('team.deleted').first()).toBeVisible();
  ada.check();
});

test('what is new is marked after coming back', async ({ browser }) => {
  const [anna, ben] = await Promise.all([person(browser, 'Anna'), person(browser, 'Ben')]);
  await startChat(anna.page, ben.user);
  await write(anna.page, 'gestern');
  await entry(ben.page, /^Anna/).click();
  await expect(ben.page.locator('.body', { hasText: 'gestern' })).toBeVisible();
  await expect(ben.page.locator('.message.fresh')).toHaveCount(1);
  await write(ben.page, 'danke');
  await ben.page.getByRole('button', { name: 'New channel' }).click();
  await ben.page.getByRole('dialog').getByLabel('Name', { exact: true }).fill('Notizen');
  await ben.page.getByRole('button', { name: 'Create channel' }).click();
  await expect(ben.page.getByRole('heading', { name: 'Notizen' })).toBeVisible();
  await write(anna.page, 'heute eins');
  await write(anna.page, 'heute zwei');
  await entry(ben.page, /^Anna.*2 unread messages/).click();
  await expect(ben.page.getByRole('heading', { name: 'New messages' })).toBeVisible();
  await expect(ben.page.locator('.message.fresh')).toHaveText([/heute eins/, /heute zwei/]);
  await a11y(ben.page, 'new messages');
  // What arrives before one's eyes is not new.
  await write(anna.page, 'gerade eben');
  await expect(ben.page.locator('.body', { hasText: 'gerade eben' })).toBeVisible();
  await expect(ben.page.locator('.message.fresh')).toHaveCount(2);
  // Reading does not take the mark away at once; coming back later does.
  await entry(ben.page, /^Notizen/).click();
  await entry(ben.page, /^Anna/).click();
  await expect(ben.page.locator('.body', { hasText: 'heute zwei' })).toBeVisible();
  await expect(ben.page.getByRole('heading', { name: 'New messages' })).toHaveCount(0);
  await expect(ben.page.locator('.message.fresh')).toHaveCount(0);
  anna.check();
  ben.check();
});
