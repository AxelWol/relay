import { expect } from '@playwright/test';
import { a11y, entry, person, PNG, settings, startChat, test, write } from './help';

// The recorder of the tests loads pictures in a way that the page forbids.
test.use({ trace: 'off' });

test('pictures next to names', async ({ browser }) => {
  const [anna, ben] = await Promise.all([person(browser, 'Anna'), person(browser, 'Ben')]);
  await startChat(anna.page, ben.user);
  await write(anna.page, 'Wer bin ich?');
  await entry(ben.page, /Anna/).click();
  const face = ben.page.locator('.message .face').first();
  await expect(face).toHaveText('A');
  let s = await settings(anna.page);
  await s.getByRole('button', { name: 'Choose a drawn face' }).click();
  await expect(s.locator('.faces img')).toHaveCount(12);
  await a11y(anna.page, 'faces');
  await s.getByRole('button', { name: 'Face 3', exact: true }).click();
  await expect(s.getByText('Your picture is changed.')).toBeVisible();
  await expect(s.getByRole('button', { name: 'Face 3', exact: true })).toHaveAttribute('aria-pressed', 'true');
  await s.getByRole('button', { name: 'Close' }).click();
  await write(anna.page, 'Und jetzt?');
  await expect(face.locator('img')).toBeVisible();
  expect(await face.locator('img').evaluate((i: HTMLImageElement) => i.naturalWidth)).toBe(160);
  s = await settings(anna.page);
  await s.locator('input[type=file][accept="image/*"]').setInputFiles({ name: 'ich.png', mimeType: 'image/png', buffer: PNG });
  await expect(s.getByText('Your picture is changed.')).toBeVisible();
  await s.locator('input[type=file][accept="image/*"]').setInputFiles({ name: 'ich.png', mimeType: 'image/png', buffer: Buffer.from('kein Bild') });
  await expect(s.getByRole('alert').getByText(/picture/i)).toBeVisible();
  await s.getByRole('button', { name: 'Close' }).click();
  await write(anna.page, 'Ein Foto');
  await expect.poll(() => face.locator('img').evaluate((i: HTMLImageElement) => i.naturalWidth)).toBe(256);
  anna.check(); ben.check();
});
