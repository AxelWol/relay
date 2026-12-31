import { readFileSync } from 'node:fs';
import { expect } from '@playwright/test';
import { LANGUAGES } from '../src/i18n';
import { a11y, administrator, DEV, entry, person, register, test, unique, write } from './help';

test('phone: no language is wider than the screen', async ({ browser }) => {
  test.slow();
  const { page, check } = await person(browser, 'Zoe');
  const wide = () => page.evaluate(() => Math.max(...[document.documentElement, ...document.querySelectorAll('dialog')].map((e) => e.scrollWidth - e.clientWidth)));
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  const choice = page.getByRole('dialog').locator('select').filter({ has: page.locator('option[value="pl"]') });
  await expect(choice.locator('option')).toHaveText(Object.values(LANGUAGES));
  for (const l of Object.keys(LANGUAGES)) {
    await choice.selectOption(l);
    const texts = JSON.parse(readFileSync(`../../locales/${l}.json`, 'utf8')) as Record<string, string>;
    await expect(page.getByRole('dialog', { name: texts['set.title'] ?? '', exact: true })).toBeVisible();
    for (const width of [390, 320]) {
      await page.setViewportSize({ width, height: 640 });
      expect(await wide(), `settings in ${l} at ${width}`).toBeLessThanOrEqual(0);
    }
    // The list behind it: closed and opened again in this language.
    await page.getByRole('button', { name: texts['common.close'] ?? '', exact: true }).click();
    expect(await wide(), `list in ${l}`).toBeLessThanOrEqual(0);
    await page.getByRole('button', { name: texts['side.new_channel'] ?? '', exact: true }).click();
    expect(await wide(), `new channel in ${l}`).toBeLessThanOrEqual(0);
    await page.getByRole('button', { name: texts['common.close'] ?? '', exact: true }).click();
    await page.getByRole('button', { name: texts['side.settings'] ?? '', exact: true }).click();
  }
  await a11y(page, 'settings in Portuguese');
  check();
});

test('phone: one column, back button, nothing wider than the screen', async ({ page }) => {
  await register(page, unique('kim'), 'Kim');
  await page.getByRole('button', { name: 'New channel' }).click();
  await page.getByLabel('Name', { exact: true }).fill('Unterwegs');
  await page.getByRole('button', { name: 'Create channel' }).click();
  await write(page, 'x'.repeat(300));
  // Lists can be written without Shift+Enter, which a phone does not have.
  const box = page.getByRole('textbox', { name: /^Message to/ });
  await box.fill('- eins');
  await page.keyboard.press('Enter');
  await page.keyboard.type('zwei');
  await expect(box).toHaveValue('- eins\n- zwei');
  await page.getByRole('button', { name: 'Send', exact: true }).click();
  await expect(page.locator('.body li')).toHaveText(['eins', 'zwei']);
  await expect(page.getByRole('navigation')).toBeHidden();
  const fits = async () => expect(await page.evaluate(() => document.documentElement.scrollWidth - innerWidth)).toBeLessThanOrEqual(0);
  await fits();
  await a11y(page, 'phone');
  await page.getByRole('button', { name: /^Letter/ }).click();
  await a11y(page, 'phone details');
  await page.getByRole('button', { name: 'Close' }).click();
  await page.getByRole('button', { name: 'Back' }).click();
  await expect(page.getByRole('navigation')).toBeVisible();
  // For screen readers this page has a main area and a heading too. There are no messages to skip to.
  await expect(page.getByRole('main').getByRole('heading', { level: 1 })).toHaveText('Choose a conversation');
  await expect(page.locator('.skip')).toBeHidden();
  await a11y(page, 'phone list');
  await fits();
  // Without a mouse, the menu of a conversation is always in sight, and fits on the screen.
  const dots = page.getByRole('button', { name: 'Actions for Unterwegs' });
  await expect(dots).toHaveCSS('opacity', '1');
  await dots.click();
  await expect(page.getByRole('menu')).toBeInViewport({ ratio: 1 });
  await a11y(page, 'phone menu');
  await page.getByRole('navigation').getByText('Relay Test').click();
  await expect(page.getByRole('menu')).toHaveCount(0);
  // 320 CSS pixels: a normal window at 400 % zoom (WCAG 1.4.10).
  await page.setViewportSize({ width: 320, height: 256 });
  await fits();
  await entry(page, /Unterwegs/).click();
  await fits();
  await expect(page.getByRole('textbox', { name: /^Message to/ })).toBeVisible();
});

test('phone: every area of the administration fits', async ({ browser }) => {
  test.skip(!DEV, 'needs the throw-away server');
  const { page } = await administrator(browser);
  await page.getByRole('button', { name: 'Administration' }).click();
  const admin = page.getByRole('dialog', { name: 'Administration' });
  for (const width of [390, 320]) {
    await page.setViewportSize({ width, height: 640 });
    for (const area of await admin.getByRole('navigation').getByRole('button').all()) {
      await area.click();
      await page.waitForTimeout(400);
      // Neither the page nor the dialog may need scrolling to the side.
      expect(await admin.evaluate((d) => Math.max(d.scrollWidth - d.clientWidth, document.documentElement.scrollWidth - innerWidth)), `${await area.textContent()} at ${width}`).toBeLessThanOrEqual(0);
    }
  }
  if (process.env['SHOTS']) await page.screenshot({ path: `${process.env['SHOTS']}/phone-admin.png` });
});
