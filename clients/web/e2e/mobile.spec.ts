import { expect, test } from '@playwright/test';
import { a11y, register, unique, write } from './help';

test('phone: one column, back button, nothing wider than the screen', async ({ page }) => {
  await register(page, unique('kim'), 'Kim');
  await page.getByRole('button', { name: 'New channel' }).click();
  await page.getByLabel('Name', { exact: true }).fill('Unterwegs');
  await page.getByRole('button', { name: 'Create channel' }).click();
  await write(page, 'x'.repeat(300));
  await expect(page.getByRole('navigation')).toBeHidden();
  const fits = async () => expect(await page.evaluate(() => document.documentElement.scrollWidth - innerWidth)).toBeLessThanOrEqual(0);
  await fits();
  await a11y(page, 'phone');
  await page.getByRole('button', { name: /^Letter/ }).click();
  await a11y(page, 'phone details');
  await page.getByRole('button', { name: 'Close' }).click();
  await page.getByRole('button', { name: 'Back' }).click();
  await expect(page.getByRole('navigation')).toBeVisible();
  // 320 CSS pixels: a normal window at 400 % zoom (WCAG 1.4.10).
  await page.setViewportSize({ width: 320, height: 256 });
  await fits();
  await page.getByRole('button', { name: /Unterwegs/ }).click();
  await fits();
  await expect(page.getByRole('textbox', { name: /^Message to/ })).toBeVisible();
});