import { expect } from '@playwright/test';
import { a11y, PASSWORD, person, START, settings, startChat, strict, test, write } from './help';

test('a language chosen before signing in or in the settings, on all devices of the person', async ({ browser }) => {
  const [ola, ben] = await Promise.all([person(browser, 'Ola'), person(browser, 'Ben')]);
  await startChat(ola.page, ben.user);
  await write(ola.page, 'Witaj');
  const s = await settings(ola.page);
  await s.getByLabel('Language').selectOption('pl');
  await expect(ola.page.getByRole('dialog', { name: 'Ustawienia' })).toBeVisible();
  await expect(ola.page.locator('html')).toHaveAttribute('lang', 'pl');
  await a11y(ola.page, 'settings in Polish');
  await ola.page.getByRole('button', { name: 'Zamknij' }).click();

  // The second device starts in French, until it learns what the person wants.
  const context = await browser.newContext({ locale: 'fr-CA' });
  const page = await context.newPage();
  const check = strict(page);
  await page.goto(START);
  await expect(page.getByRole('combobox', { name: 'Langue' })).toHaveValue('fr');
  await a11y(page, 'start page in French');
  await page.getByRole('combobox', { name: 'Langue' }).selectOption('it');
  await page.getByLabel('Nome utente', { exact: true }).fill(ola.user);
  await page.getByLabel('Password', { exact: true }).fill(PASSWORD);
  await page.getByRole('button', { name: 'Accedi', exact: true }).click();
  await expect(page.getByRole('navigation', { name: 'Rozmowy' })).toBeVisible();
  await expect(page.locator('html')).toHaveAttribute('lang', 'pl');

  // Emojis have names in the language, too.
  await page.getByRole('navigation', { name: 'Rozmowy' }).getByRole('button', { name: /Ben/ }).click();
  await page.getByRole('button', { name: 'Wstaw emoji' }).click();
  await page.getByLabel('Szukaj emoji').fill('słońce');
  await expect(page.getByRole('dialog').getByRole('button', { name: 'słońce', exact: true })).toBeVisible();
  await context.close();
  ola.check(); ben.check(); check();
});
