import { readFileSync } from 'node:fs';
import { expect } from '@playwright/test';
import { LANGUAGES } from '../src/i18n';
import { a11y, administrator, area, DEV, entry, person, register, settings, test, unique, write } from './help';

test('phone: no language is wider than the screen', async ({ browser }) => {
  test.slow();
  const { page, check } = await person(browser, 'Zoe');
  const wide = () => page.evaluate(() => Math.max(...[document.documentElement, ...document.querySelectorAll('dialog, .pane')].map((e) => e.scrollWidth - e.clientWidth)));
  await settings(page, 'Display');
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
    await page.locator('.entry, .more .link').filter({ hasText: 'Community' }).first().click();
    await expect(page.getByLabel(texts['card.search'] ?? '')).toBeVisible();
    expect(await wide(), `cards in ${l}`).toBeLessThanOrEqual(0);
    await page.getByRole('button', { name: texts['common.back'] ?? '', exact: true }).click();
    await page.getByRole('button', { name: texts['side.new_channel'] ?? '', exact: true }).click();
    expect(await wide(), `new channel in ${l}`).toBeLessThanOrEqual(0);
    await page.getByRole('button', { name: texts['common.close'] ?? '', exact: true }).click();
    await page.getByRole('button', { name: texts['side.settings'] ?? '', exact: true }).click();
    const d = page.getByRole('dialog');
    for (const name of ['profile', 'card', 'notices', 'security', 'devices', 'data', 'look']) {
      await d.getByRole('button', { name: texts['admin.areas'] ?? '', exact: true }).click();
      await d.getByRole('navigation').getByRole('button', { name: texts[`set.${name}`] ?? '', exact: true }).click();
      if (name === 'card') await d.getByRole('button', { name: texts['card.add_contact'] ?? '' }).click();
      expect(await wide(), `${name} in ${l}`).toBeLessThanOrEqual(0);
    }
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

test('phone: the areas of the settings are behind one button', async ({ page }) => {
  await register(page, unique('kim'), 'Kim');
  const d = await settings(page);
  const menu = d.getByRole('button', { name: 'Areas', exact: true });
  const areas = d.getByRole('navigation', { name: 'Areas' });
  const title = (name: string) => d.getByRole('heading', { name, exact: true, level: 3 });
  // The dialog uses the whole screen.
  expect(await d.evaluate((e) => [e.getBoundingClientRect().width - innerWidth, e.getBoundingClientRect().height - innerHeight].map(Math.round))).toEqual([0, 0]);
  await expect(areas).toBeHidden();
  await expect(menu).toHaveAttribute('aria-expanded', 'false');
  await menu.click();
  await expect(menu).toHaveAttribute('aria-expanded', 'true');
  await expect(areas.getByRole('button', { name: 'Profile' })).toHaveAttribute('aria-current', 'page');
  await expect(title('Profile')).toBeHidden();
  await a11y(page, 'areas on a phone');
  // Big enough for a thumb.
  for (const b of await areas.getByRole('button').all()) expect((await b.boundingBox())?.height).toBeGreaterThanOrEqual(44);
  // Escape closes the list first, and then the dialog.
  await page.keyboard.press('Escape');
  await expect(areas).toBeHidden();
  await expect(title('Profile')).toBeVisible();
  await menu.click();
  await areas.getByRole('button', { name: 'Your devices' }).click();
  await expect(areas).toBeHidden();
  await expect(title('Your devices')).toBeFocused();
  await a11y(page, 'an area on a phone');
  await page.keyboard.press('Escape');
  await expect(d).toHaveCount(0);
});

test('phone: nothing is under the clock or the bar at the bottom', async ({ browser }) => {
  const { page } = await person(browser, 'Kai');
  const top = 50, bottom = 34;
  // What the installed apps get from the phone.
  await (await page.context().newCDPSession(page)).send('Emulation.setSafeAreaInsetsOverride', { insets: { top, bottom } });
  const free = async (what: string) => {
    const outside = await page.evaluate(([t, b]) => {
      const in_front = [...document.querySelectorAll('dialog[open]'), ...document.querySelectorAll('.details')][0] ?? document.body;
      // Only what somebody sees: lists scroll below the edge of their own area.
      const seen = (e: Element) => { const r = e.getBoundingClientRect(); const x = r.x + r.width / 2, y = r.y + r.height / 2; return r.width > 1 && e.contains(document.elementFromPoint(x, y)); };
      return [...in_front.querySelectorAll('header, button, textarea, h1, h2, h3')].filter(seen).filter((e) => { const r = e.getBoundingClientRect(); return (e.tagName !== 'HEADER' && r.top < (t ?? 0)) || r.bottom > innerHeight - (b ?? 0); }).map((e) => `${e.tagName} ${e.textContent}`);
    }, [top, bottom]);
    expect(outside, what).toEqual([]);
    expect(await page.evaluate(() => document.documentElement.scrollHeight - innerHeight), `${what} scrolls`).toBeLessThanOrEqual(0);
  };
  await expect.poll(() => page.evaluate(() => getComputedStyle(document.body).paddingTop)).toBe('50px');
  await free('list');
  const d = await settings(page);
  await free('settings');
  await d.getByRole('button', { name: 'Areas', exact: true }).click();
  await free('areas');
  await page.keyboard.press('Escape');
  await page.keyboard.press('Escape');
  await page.getByRole('button', { name: 'New channel', exact: true }).click();
  await page.getByLabel('Name', { exact: true }).fill('Edges');
  await free('new channel');
  await page.getByRole('button', { name: 'Create channel' }).click();
  await expect(page.getByRole('textbox', { name: /^Message to/ })).toBeVisible();
  await free('conversation');
  await page.getByRole('button', { name: /, Details$/ }).click();
  await expect(page.locator('.details')).toBeVisible();
  await free('details');
});

test('phone: every area of the administration fits', async ({ browser }) => {
  test.skip(!DEV, 'needs the throw-away server');
  const { page } = await administrator(browser);
  await page.getByRole('button', { name: 'Administration' }).click();
  const admin = page.getByRole('dialog', { name: 'Administration' });
  for (const width of [390, 320]) {
    await page.setViewportSize({ width, height: 640 });
    for (const name of ['Overview', 'Accounts', 'Groups', 'Teams', 'Channels', 'Server settings', 'Log']) {
      await area(admin, name);
      await page.waitForTimeout(400);
      // Neither the page nor the dialog may need scrolling to the side.
      expect(await admin.evaluate((d) => Math.max(...[d, ...d.querySelectorAll('.pane')].map((e) => e.scrollWidth - e.clientWidth), document.documentElement.scrollWidth - innerWidth)), `${name} at ${width}`).toBeLessThanOrEqual(0);
    }
  }
  if (process.env['SHOTS']) await page.screenshot({ path: `${process.env['SHOTS']}/phone-admin.png` });
});
