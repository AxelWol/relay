import { expect, type Page } from '@playwright/test';
import { a11y, administrator, area, DEV, entry, newChannel, PASSWORD, person, START, strict, test, unique, write } from './help';

test.skip(!DEV, 'needs the throw-away server');
test.describe.configure({ mode: 'serial' });

const bodies = (page: Page) => page.locator('li[id^="m-"] .body');
/** Asks the bot, and gives its answer. */
async function asks(page: Page, text: string) {
  const before = await bodies(page).count();
  await page.getByRole('textbox', { name: /^Message to/ }).fill(text);
  await page.getByRole('button', { name: 'Send', exact: true }).click();
  await expect(bodies(page)).toHaveCount(before + 2);
  return bodies(page).last();
}
const log = (page: Page) => page.getByRole('heading', { name: 'Welcome bot', level: 1 });

test('an administrator writes the welcome message, and the bot shows it at the first sign-in', async ({ browser }) => {
  test.setTimeout(150_000);
  const ada = await administrator(browser);
  const { page } = ada;
  // Without the bot, nothing speaks of it.
  await expect(page.getByRole('button', { name: 'Ask the welcome bot' })).toHaveCount(0);
  const open = async () => {
    await page.getByRole('button', { name: 'Administration' }).click();
    return area(page.getByRole('dialog', { name: 'Administration' }), 'Server settings');
  };
  let d = await open();
  await expect(d.getByLabel('Your message')).toHaveCount(0);
  await d.getByLabel('A bot welcomes new people').check();
  await d.getByLabel('Your message').fill('# Hello {name}\n\nGood to have you at **{server}**.\n\n- Lunch is at 12');
  // Only what is stored can be shown.
  await expect(d.getByRole('button', { name: 'Show it to me' })).toHaveCount(0);
  await d.getByRole('button', { name: 'Save' }).click();
  await expect(d.getByText('Saved', { exact: true })).toBeVisible();
  await a11y(page, 'settings with the welcome message');
  await d.getByRole('button', { name: 'Show it to me' }).click();
  await expect(page.getByRole('dialog')).toHaveCount(0);
  await expect(log(page)).toBeVisible();
  await expect(bodies(page).getByRole('heading', { name: 'Hello Ada' })).toBeVisible();
  await expect(bodies(page)).toHaveCount(2);

  // Somebody new sees it at once after registering.
  const ben = await person(browser, 'Ben');
  await expect(log(ben.page)).toBeVisible();
  await expect(bodies(ben.page).getByRole('heading', { name: 'Hello Ben' })).toBeVisible();
  await expect(bodies(ben.page).getByText('Relay Test', { exact: true })).toBeVisible();
  await expect(bodies(ben.page).getByRole('listitem').filter({ hasText: 'Lunch is at 12' })).toBeVisible();
  await expect(bodies(ben.page).last()).toContainText('I am a program, not a person.');
  await expect(ben.page.getByRole('region', { name: 'People' }).getByRole('button', { name: /Welcome bot/ }).first()).toBeVisible();
  await a11y(ben.page, 'the welcome bot');

  // Questions in plain words, and commands.
  await expect((await asks(ben.page, 'I forgot my password')).getByRole('heading').first()).toBeVisible();
  await expect(await asks(ben.page, '/start')).toContainText('Keep your recovery code safe.');
  await expect((await asks(ben.page, '/guide')).getByRole('heading', { name: 'Topics of the manual' })).toBeVisible();
  await expect(await asks(ben.page, 'zebra quartz')).toContainText('I found nothing about this in the manual.');
  await a11y(ben.page, 'answers of the bot');
  const field = ben.page.getByRole('textbox', { name: /^Message to/ });
  await field.fill('/help');
  await ben.page.keyboard.press('Enter');
  const help = ben.page.getByRole('dialog', { name: 'Help for writing' });
  for (const c of ['/start', '/guide', '/ask', '/welcome']) await expect(help.getByText(c, { exact: true })).toBeVisible();
  await expect(help.getByRole('button', { name: 'Ask the welcome bot' })).toHaveCount(0);
  await ben.page.keyboard.press('Escape');
  await field.fill('');

  // Who it is, without an account and without keys.
  await ben.page.locator('button.lvl').click();
  const pane = ben.page.getByRole('complementary', { name: 'About this conversation' });
  await expect(pane.getByRole('button', { name: 'Leave', exact: true })).toHaveCount(0);
  await pane.getByRole('button', { name: /^Welcome bot/ }).click();
  const who = ben.page.getByRole('dialog', { name: 'Welcome bot' });
  await expect(who).toContainText('is a program of this server');
  await expect(who.getByRole('button', { name: 'Write a message' })).toHaveCount(0);
  await a11y(ben.page, 'the bot as a person');
  await ben.page.keyboard.press('Escape');

  // Erased like a private conversation. The list and the help bring it back.
  await pane.getByRole('button', { name: 'Delete forever' }).click();
  await expect(ben.page.getByRole('dialog')).toContainText('You can begin a new one at any time.');
  await ben.page.getByRole('dialog').getByRole('button', { name: 'Delete forever' }).click();
  await expect(entry(ben.page, /Welcome bot/)).toHaveCount(0);
  await ben.page.getByRole('button', { name: 'Ask the welcome bot' }).click();
  await expect(bodies(ben.page)).toHaveCount(2);
  await expect(ben.page.getByRole('button', { name: 'Ask the welcome bot' })).toHaveCount(0);
  await newChannel(ben.page, unique('Notes '));
  await write(ben.page, 'Just me');
  await ben.page.getByRole('textbox', { name: /^Message to/ }).fill('/help');
  await ben.page.keyboard.press('Enter');
  await help.getByRole('button', { name: 'Ask the welcome bot' }).click();
  await expect(help).toHaveCount(0);
  await expect(log(ben.page)).toBeVisible();

  // The phone shows the same.
  await ben.page.setViewportSize({ width: 390, height: 800 });
  expect(await ben.page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await a11y(ben.page, 'the bot on a phone');

  // In another language, the bot speaks it from the first word.
  const context = await browser.newContext({ locale: 'de-DE' });
  const neu = await context.newPage();
  const check = strict(neu);
  await neu.goto(START);
  await neu.getByRole('button', { name: 'Konto anlegen' }).click();
  await neu.getByLabel('Ihr Name').fill('Carla');
  await neu.getByLabel('Benutzername').fill(unique('carla'));
  await neu.getByLabel('Passwort', { exact: true }).fill(PASSWORD);
  await neu.getByRole('button', { name: 'Konto anlegen' }).click();
  await neu.getByTestId('recovery-code').waitFor();
  await neu.getByRole('checkbox').check();
  await neu.getByRole('main').getByRole('button').last().click();
  await expect(neu.getByRole('heading', { name: 'Willkommens-Bot', level: 1 })).toBeVisible();
  await expect(bodies(neu).last()).toContainText('Ich bin ein Programm, kein Mensch.');
  check();
  await context.close();

  d = await open();
  await d.getByLabel('Your message').fill('');
  await d.getByLabel('A bot welcomes new people').uncheck();
  await d.getByRole('button', { name: 'Save' }).click();
  await expect(d.getByText('Saved', { exact: true })).toBeVisible();
  const late = await person(browser, 'Late');
  await expect(entry(late.page, /Welcome bot/)).toHaveCount(0);
  await expect(late.page.getByRole('button', { name: 'Ask the welcome bot' })).toHaveCount(0);
  for (const x of [ada, ben, late]) x.check();
});

test('an administrator takes a card out of Community, and switches cards off', async ({ browser }) => {
  test.setTimeout(120_000);
  const ada = await administrator(browser);
  const kim = await person(browser, 'Kim');
  const { page } = ada;
  await kim.page.getByRole('button', { name: 'Settings', exact: true }).click();
  const mine = await area(kim.page.getByRole('dialog', { name: 'Settings' }), 'My card');
  await mine.getByLabel('Headline').fill('Not suitable');
  await mine.getByRole('button', { name: 'Publish' }).click();
  await expect(mine.getByText('Your card is published in Community.')).toBeVisible();
  await kim.page.keyboard.press('Escape');

  await page.getByRole('button', { name: 'Community', exact: true }).click();
  const card = page.locator('ul.cards > li').filter({ hasText: 'Not suitable' });
  await card.locator('.face').click();
  const who = page.getByRole('dialog', { name: 'Kim' });
  await who.getByRole('button', { name: 'Take out of Community' }).click();
  const ask = page.getByRole('dialog').last();
  await expect(ask).toContainText('Kim keeps it as a draft.');
  await ask.getByRole('button', { name: 'Take out of Community' }).click();
  await expect(who.getByText('Not suitable')).toHaveCount(0);
  await page.keyboard.press('Escape');
  await expect(card).toHaveCount(0);

  const open = async () => {
    await page.getByRole('button', { name: 'Administration' }).click();
    return area(page.getByRole('dialog', { name: 'Administration' }), 'Server settings');
  };
  const change = async (on: boolean) => {
    const d = await open();
    const box = d.getByLabel('People can publish a card about themselves');
    await expect(box).toBeChecked({ checked: !on });
    await box.setChecked(on);
    await d.getByRole('button', { name: 'Save' }).click();
    await expect(d.getByText('Saved', { exact: true })).toBeVisible();
    await page.keyboard.press('Escape');
  };
  await change(false);
  await expect(entry(page, 'Community')).toHaveCount(0);
  const late = await person(browser, 'Late');
  await expect(late.page.getByRole('button', { name: 'Community', exact: true })).toHaveCount(0);
  await late.page.getByRole('button', { name: 'Settings', exact: true }).click();
  await expect(late.page.getByRole('dialog', { name: 'Settings' }).getByRole('button', { name: 'My card' })).toHaveCount(0);
  await change(true);
  await late.page.reload();
  await expect(late.page.getByRole('button', { name: 'Community', exact: true })).toBeVisible();
  for (const x of [ada, kim, late]) x.check();
});
