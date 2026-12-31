import { expect } from '@playwright/test';
import { a11y, administrator, DEV, register, unique, write, test } from './help';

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
  // 320 CSS pixels: a normal window at 400 % zoom (WCAG 1.4.10).
  await page.setViewportSize({ width: 320, height: 256 });
  await fits();
  await page.getByRole('button', { name: /Unterwegs/ }).click();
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
