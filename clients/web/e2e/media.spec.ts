import { expect } from '@playwright/test';
import { a11y, entry, pdf, person, PNG, startChat, test, video, write } from './help';

// The trace recorder reads blob URLs itself, which the policy of the page rightly blocks.
test.use({ trace: 'off' });

test('pictures, videos and PDF pages: thumbnails and a preview window', async ({ browser }) => {
  test.setTimeout(90_000);

  const ben = await person(browser, 'Ben');
  const anna = await person(browser, 'Anna');
  const { page } = anna;
  await startChat(page, ben.user);
  await page.locator('input[type=file]').setInputFiles([
    { name: 'plan.png', mimeType: 'image/png', buffer: PNG },
    { name: 'film.webm', mimeType: 'video/webm', buffer: await video(page) },
    { name: 'vertrag.pdf', mimeType: 'application/pdf', buffer: pdf(['Erste Seite', 'Zweite Seite', 'Dritte Seite']) },
    { name: 'kaputt.pdf', mimeType: 'application/pdf', buffer: Buffer.from('no pdf at all') },
    { name: 'kaputt.png', mimeType: 'image/png', buffer: Buffer.from('no picture at all') },
  ]);
  await page.getByLabel(/Describe “plan.png”/).fill('Plan des Hauses');
  await page.getByRole('button', { name: 'Send', exact: true }).click();

  // Everything is a small picture in the message.
  const thumb = (name: string) => page.getByRole('button', { name });
  const natural = (name: string) => thumb(name).locator('img').evaluate((i) => (i as HTMLImageElement).naturalWidth);
  await expect(thumb('Open picture: Plan des Hauses')).toBeVisible();
  await expect.poll(() => natural('Open picture: Plan des Hauses')).toBe(10);
  await expect.poll(() => natural('Open PDF: vertrag.pdf')).toBe(400);
  await expect(thumb('Open PDF: vertrag.pdf')).toContainText('PDF, 3 pages');
  await expect(thumb('Open PDF: kaputt.pdf')).toContainText('cannot be shown');
  await expect(thumb('Open picture: kaputt.png')).toContainText('cannot be shown');
  await expect.poll(() => thumb('Open Video: film.webm').locator('video').evaluate((v) => (v as HTMLVideoElement).videoWidth)).toBe(160);
  await a11y(page, 'thumbnails');

  // The window does not block the conversation.
  await thumb('Open picture: Plan des Hauses').click();
  const viewer = page.getByRole('dialog', { name: 'Preview' });
  await expect(viewer).toBeVisible();
  await expect(viewer).toContainText('1 of 5');
  expect(await viewer.evaluate((d) => d.matches(':modal'))).toBe(false);
  await write(page, 'Schreiben geht weiter');
  await a11y(page, 'viewer');

  // Pictures fill the window and keep their shape; pulling a corner resizes it.
  const picture = viewer.getByRole('img', { name: 'Plan des Hauses' });
  const fits = async () => {
    const [i, s] = await Promise.all([picture.boundingBox(), viewer.locator('.slides').boundingBox()]);
    expect(await picture.evaluate((e) => getComputedStyle(e).objectFit)).toBe('contain');
    expect(Math.abs((i?.height ?? 0) - (s?.height ?? 0))).toBeLessThan(20);
    expect(Math.abs((i?.width ?? 0) - (s?.width ?? 0))).toBeLessThan(40);
  };
  await fits();
  const pull = async (from: 'nw' | 'se' | 'head', dx: number, dy: number) => {
    const b = await viewer.boundingBox();
    if (!b) throw new Error('no window');
    const [x, y] = from === 'nw' ? [b.x + 3, b.y + 3] : from === 'se' ? [b.x + b.width - 3, b.y + b.height - 3] : [b.x + 150, b.y + 14];
    await page.mouse.move(x, y);
    await page.mouse.down();
    await page.mouse.move(x + dx, y + dy, { steps: 4 });
    await page.mouse.up();
    const a = await viewer.boundingBox();
    return { before: b, after: a ?? b };
  };
  let r = await pull('nw', 120, 90);
  expect(Math.round(r.before.width - r.after.width)).toBe(120);
  expect(Math.round(r.before.height - r.after.height)).toBe(90);
  expect(Math.round(r.after.x + r.after.width)).toBe(Math.round(r.before.x + r.before.width));
  await fits();
  r = await pull('head', -200, 20);
  expect(Math.round(r.before.x - r.after.x)).toBe(200);
  expect(Math.round(r.after.width)).toBe(Math.round(r.before.width));
  r = await pull('se', -2000, -2000);
  expect(r.after.width).toBeGreaterThan(250);
  await a11y(page, 'viewer at its smallest');
  const width = async () => (await viewer.boundingBox())?.width ?? 0;
  const least = await width();
  // The same without dragging.
  await viewer.getByRole('button', { name: 'Make the window larger' }).click();
  expect(await width()).toBeGreaterThan(least);
  await viewer.getByRole('button', { name: 'Use the whole screen' }).click();
  expect(await width()).toBe(page.viewportSize()?.width);
  await fits();
  await viewer.getByRole('button', { name: 'Use the whole screen' }).click();
  for (let i = 0; i < 4; i++) await viewer.getByRole('button', { name: 'Make the window larger' }).click();

  // On to the next: a video, then page by page through the PDF.
  await viewer.getByRole('button', { name: 'Next' }).click();
  await expect(viewer).toContainText('2 of 5');
  await expect.poll(() => viewer.locator('video').evaluate((v) => (v as HTMLVideoElement).videoWidth)).toBe(160);
  await viewer.locator('.slides').hover();
  await page.mouse.wheel(0, 600);
  await expect(viewer).toContainText('page 1 of 3');
  await expect(viewer.getByRole('region', { name: /page 1 of 3/ })).toContainText('Erste Seite');
  await expect.poll(() => viewer.getByRole('img', { name: /page 1 of 3/ }).evaluate((i) => (i as HTMLImageElement).naturalWidth)).toBeGreaterThanOrEqual(800);
  await page.keyboard.press('ArrowRight');
  await expect(viewer).toContainText('page 2 of 3');
  await expect(viewer.getByRole('region', { name: /page 2 of 3/ })).toContainText('Zweite Seite');
  if (process.env['SHOTS']) await page.screenshot({ path: `${process.env['SHOTS']}/viewer.png` });
  await page.keyboard.press('ArrowRight');
  await page.keyboard.press('ArrowRight');
  await expect(viewer).toContainText('4 of 5');
  await expect(viewer.getByRole('region', { name: 'kaputt.pdf' }).getByRole('alert')).toContainText('cannot be shown');

  // A click on another thumbnail shows that one, Escape closes.
  await viewer.getByRole('button', { name: 'Move to the other side' }).click();
  await page.keyboard.press('Escape');
  await expect(viewer).toHaveCount(0);
  await thumb('Open PDF: vertrag.pdf').click();
  await expect(viewer).toContainText('page 1 of 3');
  await page.keyboard.press('Escape');
  await expect(viewer).toHaveCount(0);
  await expect(thumb('Open PDF: vertrag.pdf')).toBeFocused();

  // The other side gets the same. But files of somebody new wait until the person wants them.
  await entry(ben.page, /Anna/).click();
  const waiting = ben.page.getByRole('button', { name: /^Open PDF: vertrag.pdf.*tap to load/ });
  await expect(waiting).toBeVisible();
  await expect(ben.page.locator('.thumb img')).toHaveCount(0);
  await waiting.click();
  await ben.page.keyboard.press('Escape');
  await expect.poll(() => ben.page.getByRole('button', { name: 'Open PDF: vertrag.pdf' }).locator('img').evaluate((i) => (i as HTMLImageElement).naturalWidth)).toBe(400);
  anna.check();
  ben.check();
});
