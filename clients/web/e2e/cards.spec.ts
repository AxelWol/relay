import { readFile } from 'node:fs/promises';
import { expect, type Page } from '@playwright/test';
import { a11y, area, entry, newChannel, person, test, unique, write } from './help';

const settings = async (page: Page) => {
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  return area(page.getByRole('dialog', { name: 'Settings' }), 'My card');
};
const cards = (page: Page) => page.locator('ul.cards > li');

test('people write a card, publish it, and find each other in Community', async ({ browser }) => {
  test.setTimeout(150_000);
  const anna = await person(browser, 'Anna');
  const { page } = anna;
  const city = unique('Bonn');
  let d = await settings(page);
  await expect(d.getByText('You have no card yet.')).toBeVisible();
  await a11y(page, 'the empty form of a card');
  // Nothing to publish, and the wrong entry has a name.
  await d.getByRole('button', { name: 'Publish' }).click();
  await expect(d.getByText('A card needs at least one entry before you can publish it.')).toBeVisible();
  await d.getByLabel('Headline').fill('Ask me about bridges');
  await d.getByRole('textbox', { name: 'About me' }).fill('First line\nSecond line');
  await d.getByLabel('Position').fill('Engineer');
  await d.getByLabel('Organisation').fill('City works');
  await d.getByLabel('City').fill(city);
  await d.getByLabel('Skills').fill('Statics, Rust , statics');
  await d.getByLabel('Interests').fill('Chess');
  await d.getByLabel('Languages').selectOption('German');
  await d.getByRole('button', { name: 'Add a language' }).click();
  await d.getByLabel('Languages').first().selectOption('Sign language');
  await d.getByRole('button', { name: 'Add a language' }).click();
  await d.getByRole('button', { name: 'Remove German' }).click();
  await expect(d.getByRole('button', { name: 'Remove German' })).toHaveCount(0);
  await d.getByLabel('Mentoring').check();
  await d.getByRole('button', { name: 'Add a contact' }).click();
  const first = d.getByRole('group', { name: 'Contact 1' });
  await first.getByLabel('Number or address').fill('not an address');
  await d.getByRole('button', { name: 'Save as a draft' }).click();
  await expect(d.getByText('This is not an e-mail address: not an address')).toBeVisible();
  await first.getByLabel('Number or address').fill('anna@example.org');
  await d.getByRole('button', { name: 'Add a contact' }).click();
  const second = d.getByRole('group', { name: 'Contact 2' });
  await second.getByLabel('Type').selectOption('Phone');
  await second.getByLabel('Number or address').fill('+49 30 23125000');
  await second.getByLabel('private').check();
  await d.getByRole('button', { name: 'Save as a draft' }).click();
  await expect(d.getByText('Your card is a draft. Only you see it.')).toBeVisible();
  await expect(d.getByLabel('Skills')).toHaveValue('Statics, Rust');
  await a11y(page, 'the form of a card');

  // A draft is for Anna only. In Community there is nothing of hers.
  const ben = await person(browser, 'Ben');
  await ben.page.getByRole('button', { name: 'Community', exact: true }).click();
  await expect(ben.page.getByRole('heading', { name: 'Community', level: 1 })).toBeVisible();
  await ben.page.getByLabel('Search cards').fill(city);
  await expect(ben.page.getByText('No card fits. Try other words or fewer filters.')).toBeVisible();
  // No field to write in: only the server writes here.
  await expect(ben.page.getByRole('textbox', { name: /^Message to/ })).toHaveCount(0);

  // It appears without reloading, and the search and the filters find it.
  await d.getByRole('button', { name: 'Publish' }).click();
  await expect(d.getByText('Your card is published in Community.')).toBeVisible();
  await expect(cards(ben.page)).toHaveCount(1);
  await expect(cards(ben.page)).toContainText('Ask me about bridges');
  await expect(cards(ben.page)).toContainText('Engineer, City works');
  await ben.page.getByRole('button', { name: 'Show all' }).click();
  await ben.page.getByLabel('Place').selectOption(city);
  await ben.page.getByLabel('Language', { exact: true }).selectOption('sgn');
  await ben.page.getByLabel('Open to').selectOption('mentoring');
  await expect(ben.page.getByText('1 card', { exact: true })).toBeVisible();
  await expect(cards(ben.page)).toHaveCount(1);
  await a11y(ben.page, 'the cards in Community');

  // The whole card, and the file for the address book.
  await cards(ben.page).getByRole('button', { name: 'Anna' }).click();
  const who = ben.page.getByRole('dialog', { name: 'Anna' });
  await expect(who.getByText('Statics', { exact: true })).toBeVisible();
  await expect(who.getByText('Sign language')).toBeVisible();
  await expect(who.getByRole('link', { name: 'anna@example.org' })).toHaveAttribute('href', 'mailto:anna@example.org');
  await expect(who.getByRole('link', { name: '+49 30 23125000' })).toHaveAttribute('href', 'tel:+493023125000');
  await expect(who.getByText('(private)')).toBeVisible();
  await expect(who.getByRole('button', { name: 'Take out of Community' })).toHaveCount(0);
  await a11y(ben.page, 'a person with a card');
  const saving = ben.page.waitForEvent('download');
  await who.getByRole('button', { name: 'Save as vCard' }).click();
  const file = await saving;
  expect(file.suggestedFilename()).toMatch(/\.vcf$/);
  const text = await readFile(await file.path(), 'utf8');
  for (const line of ['BEGIN:VCARD\r\nVERSION:4.0', 'FN:Anna', 'TITLE:Engineer', 'ORG:City works', 'anna@example.org']) expect(text).toContain(line);
  await ben.page.keyboard.press('Escape');

  // Changes arrive, and taking it back removes it.
  await d.getByLabel('Headline').fill('Ask me about tunnels');
  await d.getByRole('button', { name: 'Save', exact: true }).click();
  await expect(cards(ben.page)).toContainText('tunnels');
  await d.getByRole('button', { name: 'Take back' }).click();
  await expect(cards(ben.page)).toHaveCount(0);
  await d.getByRole('button', { name: 'Publish' }).click();
  await expect(cards(ben.page)).toHaveCount(1);
  await page.keyboard.press('Escape');

  // The picture at a message and in the details leads to the card.
  await newChannel(page, unique('Cards '));
  await write(page, 'Hello');
  await page.locator('li[id^="m-"] .face').first().click();
  const me = page.getByRole('dialog', { name: 'Anna' });
  await expect(me.getByText('Ask me about tunnels')).toBeVisible();
  await me.getByRole('button', { name: 'My card' }).click();
  d = page.getByRole('dialog', { name: 'Settings' });
  await d.getByRole('button', { name: 'Delete card' }).click();
  await page.getByRole('dialog').last().getByRole('button', { name: 'Delete card' }).click();
  await expect(d.getByText('You have no card yet.')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(me.getByText('Ask me about tunnels')).toHaveCount(0);
  await page.keyboard.press('Escape');
  await expect(cards(ben.page)).toHaveCount(0);

  // On a phone, the same.
  await ben.page.setViewportSize({ width: 390, height: 800 });
  expect(await ben.page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await a11y(ben.page, 'Community on a phone');
  const form = await (async () => { await ben.page.getByRole('button', { name: 'My card' }).click(); return ben.page.getByRole('dialog', { name: 'Settings' }); })();
  await form.getByRole('button', { name: 'Add a contact' }).click();
  expect(await ben.page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await a11y(ben.page, 'the form of a card on a phone');
  await ben.page.keyboard.press('Escape');
  await ben.page.getByRole('button', { name: 'Back', exact: true }).click();
  await expect(entry(ben.page, /Community/)).toHaveCount(1);
  for (const x of [anna, ben]) x.check();
});
