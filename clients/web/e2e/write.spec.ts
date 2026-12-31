import { expect, type Page } from '@playwright/test';
import { a11y, person, startChat, test } from './help';

const field = (p: Page) => p.getByRole('textbox', { name: /^Message to/ });
const last = (p: Page) => p.locator('li[id^="m-"] .body').last();
const tool = (p: Page, name: string) => p.getByRole('toolbar', { name: 'Format' }).getByRole('button', { name, exact: true }).click();

test('format with buttons and keys, and see it formatted', async ({ browser }) => {
  const [anna, ben] = await Promise.all([person(browser, 'Anna'), person(browser, 'Ben')]);
  const { page } = anna;
  await startChat(page, ben.user);
  const box = field(page);
  await box.click();
  // Press, write, press again: like in any other program.
  await tool(page, 'Heading');
  await page.keyboard.type('Plan');
  await page.keyboard.press('Shift+Enter');
  await tool(page, 'Bold');
  await page.keyboard.type('zwei Worte');
  await tool(page, 'Bold');
  await page.keyboard.type(' und ');
  await page.keyboard.press('Control+i');
  await page.keyboard.type('schräg');
  await page.keyboard.press('Control+i');
  await page.keyboard.press('Shift+Enter');
  await tool(page, 'Bulleted list');
  await page.keyboard.type('Beete');
  await page.keyboard.press('Shift+Enter');
  await page.keyboard.type('Teich');
  await expect(box).toHaveValue('# Plan\n**zwei Worte** und *schräg*\n- Beete\n- Teich');
  await expect(box).toBeFocused();
  await page.keyboard.press('Shift+Enter');
  await page.keyboard.press('Shift+Enter');
  await tool(page, 'Numbered list');
  await page.keyboard.type('eins');
  await page.keyboard.press('Shift+Enter');
  await page.keyboard.type('zwei');
  // The browser can still take everything back.
  await page.keyboard.type('!');
  await page.keyboard.press('Control+z');
  await expect(box).not.toHaveValue(/!/);
  await box.fill('# Plan\n**zwei Worte** und *schräg*\n- Beete\n- Teich\n\n1. eins\n2. zwei');
  await page.keyboard.press('Enter');
  for (const p of [page, ben.page]) {
    if (p !== page) await p.getByRole('button', { name: /^Anna/ }).click();
    await expect(last(p).getByRole('heading', { name: 'Plan', level: 3 })).toBeVisible();
    await expect(last(p).locator('strong')).toHaveText('zwei Worte');
    await expect(last(p).locator('em')).toHaveText('schräg');
    await expect(last(p).locator('ul li')).toHaveText(['Beete', 'Teich']);
    await expect(last(p).locator('ol li')).toHaveText(['eins', 'zwei']);
  }
  await a11y(page, 'formatted');
  if (process.env['SHOTS']) await page.screenshot({ path: `${process.env['SHOTS']}/write-${process.env['RELAY_CLIENT'] ?? 'react'}.png` });

  // The buttons are one stop for the Tab key, the arrows lead from one to the next.
  await box.focus();
  await page.keyboard.press('Tab');
  await expect(page.getByRole('button', { name: 'Bold', exact: true })).toBeFocused();
  await page.keyboard.press('ArrowRight');
  await expect(page.getByRole('button', { name: 'Italic', exact: true })).toBeFocused();
  await page.keyboard.press('End');
  await expect(page.getByRole('button', { name: 'Help for writing' })).toBeFocused();
  await page.keyboard.press('Tab');
  await expect(page.locator('.composer input[type=file]')).toBeFocused();
  anna.check();
  ben.check();
});

test('emojis: choose, search, suggest and react', async ({ browser }) => {
  const [anna, ben] = await Promise.all([person(browser, 'Anna'), person(browser, 'Ben')]);
  const { page } = anna;
  await startChat(page, ben.user);
  const box = field(page);
  await box.fill('Gut gemacht');
  await box.evaluate((e: HTMLTextAreaElement) => e.setSelectionRange(3, 3));
  await tool(page, 'Insert emoji');
  const picker = page.getByRole('dialog', { name: 'Emojis' });
  await expect(picker.getByLabel('Search emojis')).toBeFocused();
  // Closing it changes nothing, not even the place of the cursor.
  await page.keyboard.press('Escape');
  await expect(box).toBeFocused();
  expect(await box.evaluate((e: HTMLTextAreaElement) => e.selectionStart)).toBe(3);
  await tool(page, 'Insert emoji');
  await expect(picker.getByRole('button', { name: 'grinning face', exact: true })).toBeVisible();
  await a11y(page, 'emojis');
  if (process.env['SHOTS']) await page.screenshot({ path: `${process.env['SHOTS']}/emoji-${process.env['RELAY_CLIENT'] ?? 'react'}.png` });
  await picker.getByRole('button', { name: 'Food & drink' }).click();
  const first = picker.getByRole('group').getByRole('button').first();
  await first.focus();
  await page.keyboard.press('ArrowRight');
  await expect(picker.getByRole('group').getByRole('button').nth(1)).toBeFocused();
  await page.keyboard.press('ArrowDown');
  await expect(picker.getByRole('group').getByRole('button').nth(1)).not.toBeFocused();
  await picker.getByLabel('Search emojis').fill('party popper');
  await expect(picker.getByText('1 emoji found')).toBeVisible();
  await page.keyboard.press('Enter');
  // It stands where the cursor was, and writing goes on behind it.
  await expect(box).toHaveValue('Gut🎉 gemacht');
  await expect(box).toBeFocused();
  await page.keyboard.type('!');
  await expect(box).toHaveValue('Gut🎉! gemacht');

  await box.fill('Danke ');
  await box.press('End');
  await page.keyboard.type(':thumbs');
  await page.locator('.suggest').getByRole('button', { name: /thumbs up/ }).click();
  await expect(box).toHaveValue(/^Danke 👍\S* $/u);
  await page.keyboard.press('Enter');
  await expect(last(page)).toContainText('Danke 👍');

  await ben.page.getByRole('button', { name: /^Anna/ }).click();
  await ben.page.locator('.message').first().hover();
  await ben.page.getByRole('button', { name: 'Actions for the message from Anna' }).click();
  await ben.page.getByRole('button', { name: 'React with another emoji' }).click();
  await ben.page.getByLabel('Search emojis').fill('avocado');
  await ben.page.getByRole('dialog').getByRole('button', { name: 'avocado' }).click();
  await expect(page.getByRole('button', { name: '🥑, 1 person: Ben' })).toBeVisible();
  anna.check();
  ben.check();
});

test('mention somebody in the middle of a text, and ask for help', async ({ browser }) => {
  const [anna, ben] = await Promise.all([person(browser, 'Anna'), person(browser, 'Ben')]);
  const { page } = anna;
  await startChat(page, ben.user);
  const box = field(page);
  await box.fill('Hallo , kommst du?');
  await box.evaluate((e: HTMLTextAreaElement) => e.setSelectionRange(6, 6));
  await tool(page, 'Mention somebody');
  await page.keyboard.type('be');
  await expect(page.locator('.suggest').getByRole('button', { name: /Ben$/ })).toBeVisible();
  await page.keyboard.press('Tab');
  await expect(box).toHaveValue(`Hallo @${ben.user} , kommst du?`);
  await page.keyboard.press('Enter');
  await expect(last(page).locator('.mention')).toHaveText(`@${ben.user}`);
  await expect(ben.page.getByRole('button', { name: /Anna.*you were mentioned/ })).toBeVisible();

  // The help stays on this device.
  await box.fill('/he');
  await expect(page.locator('.suggest').getByRole('button', { name: /^\/help/ })).toBeVisible();
  await box.fill('/help');
  await page.keyboard.press('Enter');
  const help = page.getByRole('dialog', { name: 'Help for writing' });
  await expect(help.getByText('The commands of the server work only in postcards.', { exact: false })).toBeVisible();
  await a11y(page, 'help');
  await page.keyboard.press('Escape');
  await expect(help).toHaveCount(0);
  await expect(box).toHaveValue('');
  await expect(page.locator('li[id^="m-"] .body')).toHaveCount(1);
  anna.check();
  ben.check();
});
