import { expect, type Page } from '@playwright/test';
import { a11y, device, entry, newChannel, person, test, write } from './help';

/* The server lies to Anna. The app must say so in words, next to the text field. */

const note = (page: Page, text: string | RegExp) => page.locator('.note.warning').filter({ hasText: text });
async function add(page: Page, user: string) {
  await page.getByRole('button', { name: 'Add people', exact: true }).click();
  const d = page.getByRole('dialog', { name: 'Add people' });
  await d.getByLabel('Who should join?').fill(user);
  await d.getByRole('listitem').getByRole('button').first().click();
  await d.getByRole('button', { name: 'Add 1 person' }).click();
  await expect(d).toHaveCount(0);
}
type Info = { level: string; version: number; members: { user: string }[] };
/** Changes what the server says about channels on its way to this page. */
const lie = (page: Page, change: (i: Info) => void) => page.context().route(/\/v1\/channels\/[^/?]+$/, async (r) => {
  if (r.request().method() !== 'GET') return r.continue();
  const answer = await r.fetch();
  const info = (await answer.json()) as Info;
  change(info);
  await r.fulfill({ response: answer, json: info });
});

test('somebody reads along whom nobody you know has added', async ({ browser }) => {
  test.setTimeout(120_000);
  const [anna, ben, carl] = await Promise.all([person(browser, 'Anna'), person(browser, 'Ben'), person(browser, 'Carl')]);
  await newChannel(ben.page, 'Vorstand');
  await add(ben.page, anna.user);
  await write(ben.page, 'Hallo Anna');
  await entry(anna.page, /Vorstand/).click();
  await expect(anna.page.getByText('Hallo Anna').last()).toBeVisible();

  // Anna is away while Ben adds Carl and Carl gets one more device. Then the server damages these
  // changes, so that Anna only sees the result, described by somebody she does not know.
  await anna.context.setOffline(true);
  await add(ben.page, carl.user);
  await write(ben.page, 'Hallo Carl');
  const second = await device(browser, carl.user);
  await entry(second.page, /Vorstand/).click();
  await write(second.page, 'Hier ist Carl');
  await anna.context.route(/\/v1\/channels\/[^/]+\/events\?/, async (r) => {
    const answer = await r.fetch();
    const events = (await answer.json()) as { kind: string; payload: { commit?: string } }[];
    for (const e of events) if (e.kind === 'commit') e.payload.commit = 'AAAAAAAA';
    await r.fulfill({ response: answer, json: events });
  });
  await anna.context.setOffline(false);

  const warning = note(anna.page, 'nobody you know has added them');
  await expect(warning).toContainText(`Carl (@${carl.user}:`, { timeout: 40_000 });
  await a11y(anna.page, 'somebody reads along');
  const field = anna.page.getByRole('textbox', { name: /^Message to/ });
  await field.fill('Nur für Ben');
  await anna.page.keyboard.press('Enter');
  await expect(anna.page.getByText('Somebody can read here whom nobody you know has added').first()).toBeVisible();
  await expect(ben.page.getByText('Nur für Ben')).toHaveCount(0);
  await expect(carl.page.getByText('Nur für Ben')).toHaveCount(0);
  // She asked by phone.
  await warning.getByRole('button', { name: 'They belong here' }).click();
  await expect(warning).toHaveCount(0);
  await write(anna.page, 'Willkommen, Carl');
  await expect(ben.page.getByText('Willkommen, Carl').last()).toBeVisible();
  anna.check(); ben.check(); second.check();
});

test('the member list hides somebody, and the level is wrong', async ({ browser }) => {
  test.setTimeout(120_000);
  const [anna, ben] = await Promise.all([person(browser, 'Anna'), person(browser, 'Ben')]);
  await newChannel(anna.page, 'Vorstand');
  await add(anna.page, ben.user);
  await write(anna.page, 'Hallo Ben');
  await entry(ben.page, /Vorstand/).click();
  await expect(ben.page.getByText('Hallo Ben').last()).toBeVisible();

  // Ben may not change the group, so for him the hidden person stays visible.
  await lie(ben.page, (i) => { i.level = 'open'; });
  await write(anna.page, 'Noch etwas');
  await expect(note(ben.page, 'the server tried to weaken the encryption')).toBeVisible();
  await expect(ben.page.getByText('Noch etwas').last()).toBeVisible();
  await a11y(ben.page, 'level changed');
  await ben.page.getByRole('textbox', { name: /^Message to/ }).fill('Im Klartext?');
  await ben.page.keyboard.press('Enter');
  await expect(ben.page.getByRole('listitem').filter({ hasText: 'Im Klartext?' }).getByText('Not sent.')).toBeVisible();
  await expect(anna.page.getByText('Im Klartext?')).toHaveCount(0);
  await ben.context.unroute(/\/v1\/channels\/[^/?]+$/);
  await write(anna.page, 'Alles wieder gut');
  await expect(note(ben.page, 'the server tried to weaken the encryption')).toHaveCount(0);

  await lie(ben.page, (i) => { i.members = i.members.filter((m) => !m.user.startsWith(`@${anna.user}:`)); });
  await write(anna.page, 'Wer liest mit?');
  await expect(ben.page.getByText('Wer liest mit?').last()).toBeVisible();
  // His app would like to remove her. The server refuses, because she is a member, and Ben is told.
  await expect(note(ben.page, 'without being on the member list')).toContainText(`@${anna.user}:`);
  await write(anna.page, 'Ich bin noch da');
  anna.check(); ben.check();
});
