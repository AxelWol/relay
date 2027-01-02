import { expect } from '@playwright/test';
import { a11y, person, settings, test } from './help';

test('the settings: areas at the left, the chosen one beside them', async ({ browser }) => {
  const { page, check } = await person(browser, 'Anna');
  const d = await settings(page);
  const areas = d.getByRole('navigation', { name: 'Areas' });
  await expect(areas.getByRole('button')).toHaveText(['Profile', 'My card', 'Display', 'Notifications', 'Data protection', 'Sign-in and security', 'Your devices', 'Your data']);
  await expect(d.getByRole('button', { name: 'Areas', exact: true })).toBeHidden();
  const where = () => d.evaluate((e) => {
    const [nav, pane] = ['nav', '.pane'].map((s) => e.querySelector(s)?.getBoundingClientRect());
    return nav && pane ? { beside: nav.right <= pane.left + 1 && Math.abs(nav.top - pane.top) < 2, wider: pane.width > 2 * nav.width, height: Math.round(e.getBoundingClientRect().height) } : undefined;
  });
  const first = await where();
  expect(first).toMatchObject({ beside: true, wider: true });

  // One after the other with the keyboard. The dialog keeps its size, so that nothing jumps.
  await areas.getByRole('button', { name: 'Profile' }).focus();
  for (const name of ['My card', 'Display', 'Notifications', 'Data protection', 'Sign-in and security', 'Your devices', 'Your data']) {
    await page.keyboard.press('Tab');
    await page.keyboard.press('Enter');
    await expect(d.getByRole('heading', { name, exact: true, level: 3 })).toBeVisible();
    await expect(areas.getByRole('button', { name })).toHaveAttribute('aria-current', 'page');
    await expect(areas.locator('[aria-current]')).toHaveCount(1);
    await expect(areas.getByRole('button', { name })).toBeFocused();
    expect(await where()).toEqual(first);
  }

  // What belongs together is one group, and says at once how it stands.
  await settings(page, 'Profile');
  await d.getByLabel('Your name').fill('Anna Blum');
  await d.getByRole('button', { name: 'Save' }).click();
  await expect(d.getByRole('status').filter({ hasText: 'Saved' })).toBeVisible();
  await expect(page.locator('footer')).toContainText('Anna Blum');
  await settings(page, 'Sign-in and security');
  for (const name of ['Sign in', 'If you cannot sign in any more']) await expect(d.getByRole('heading', { name, exact: true, level: 4 })).toBeVisible();
  const change = d.getByRole('button', { name: 'Change password' }).first();
  await change.click();
  await expect(change).toHaveAttribute('aria-expanded', 'true');
  await a11y(page, 'an open line');
  await change.click();
  await expect(d.getByLabel('Current password')).toHaveCount(0);
  await settings(page, 'Your data');
  await d.getByRole('button', { name: 'Erase account' }).click();
  await expect(d.getByLabel('Current password')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(d).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Settings', exact: true })).toBeFocused();
  check();
});
