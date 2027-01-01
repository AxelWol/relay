import { expect } from '@playwright/test';
import { a11y, entry, PASSWORD, person, settings, START, startChat, strict, test, unique, write } from './help';

for (const scheme of ['light', 'dark'] as const) {
  test(`every screen follows WCAG 2.2 AA (${scheme})`, async ({ browser, page: start }) => {
    test.setTimeout(120_000);
    await start.emulateMedia({ colorScheme: scheme });
    await start.goto(START);
    await expect(start.getByLabel('User name')).toBeVisible();
    await a11y(start, 'sign in');
    await start.getByRole('button', { name: 'Forgot your password?' }).click();
    await a11y(start, 'ways back');
    await start.getByRole('button', { name: 'Use key file' }).click();
    await a11y(start, 'key file');
    // The browser's own button in the file field looks like all the others.
    const [file, usual] = await start.evaluate(() => {
      const button = document.body.appendChild(document.createElement('button'));
      const look = (x: Element | null, part?: string) => { const c = getComputedStyle(x ?? document.body, part); return [c.borderRadius, c.borderColor, c.backgroundColor, c.color, c.fontFamily, c.fontSize, c.minHeight, c.paddingInline]; };
      const both = [look(document.querySelector('input[type=file]'), '::file-selector-button'), look(button)];
      button.remove();
      return both;
    });
    expect(file).toEqual(usual);
    await start.getByRole('button', { name: 'Forgot your password?' }).click();
    await start.getByRole('button', { name: 'Use recovery code' }).click();
    await a11y(start, 'recovery');
    await start.getByRole('button', { name: 'Create account' }).click();
    await a11y(start, 'register');

    const [anna, ben] = await Promise.all([person(browser, 'Anna'), person(browser, 'Ben')]);
    const { page } = anna;
    await page.emulateMedia({ colorScheme: scheme });
    await a11y(page, 'empty');
    await startChat(page, ben.user);
    await write(page, 'Hallo `code` und **fett** @' + ben.user, 'Hallo code und fett');
    await write(page, '```\nlange zeile\n```', 'lange zeile');
    await a11y(page, 'conversation');
    await page.locator('.message').first().hover();
    await page.getByRole('button', { name: /^Actions for the message/ }).first().click();
    await page.getByRole('button', { name: 'React with 🎉' }).click();
    await expect(page.getByRole('button', { name: /🎉, 1 person/ })).toBeVisible();
    await page.getByRole('button', { name: /^Actions for the message/ }).first().click();
    await page.getByRole('button', { name: /^Letter/ }).click();
    await a11y(page, 'details');
    await page.getByRole('complementary').getByRole('button', { name: 'Ben' }).click();
    await expect(page.getByRole('group', { name: 'Safety number' })).toBeVisible();
    await a11y(page, 'person');
    await page.keyboard.press('Escape');
    for (const [button, dialog] of [['New message', 'New message'], ['New channel', 'New channel'], ['Find channels', 'Find channels'], ['Teams', 'Teams'], ['Search', 'Search'], ['Settings', 'Settings']] as const) {
      await page.getByRole('button', { name: button, exact: true }).click();
      await expect(page.getByRole('dialog', { name: dialog })).toBeVisible();
      await a11y(page, dialog);
      if (dialog === 'Settings') for (const name of ['Display', 'Notifications', 'Sign-in and security', 'Your devices', 'Your data']) { await settings(page, name); await a11y(page, `settings: ${name}`); }
      await page.keyboard.press('Escape');
      await expect(page.getByRole('dialog')).toHaveCount(0);
      await expect(page.getByRole('button', { name: button, exact: true })).toBeFocused();
    }
    anna.check();
  });
}

test('everything works with the keyboard alone', async ({ page }) => {
  const check = strict(page);
  await page.goto(START);
  await expect(page.getByLabel('User name')).toBeFocused();
  const go = async (name: RegExp) => {
    for (let i = 0; i < 60; i++) {
      const text = await page.evaluate(() => { const e = document.activeElement as HTMLElement | null; return e?.matches('button, input, textarea, select, a, summary') ? `${e.getAttribute('aria-label') ?? ''} ${(e as HTMLInputElement).labels?.[0]?.textContent ?? ''} ${e.textContent}` : ''; });
      if (name.test(text)) return;
      await page.keyboard.press('Tab');
    }
    throw new Error(`not reachable: ${name}`);
  };
  await go(/Create account/);
  await page.keyboard.press('Enter');
  await page.keyboard.type('Kim');
  await go(/User name/);
  await page.keyboard.type(unique('kim'));
  await go(/^ Password/);
  await page.keyboard.type(PASSWORD);
  await page.keyboard.press('Enter');
  await expect(page.getByTestId('recovery-code')).toBeVisible();
  await go(/I wrote the code/);
  await page.keyboard.press('Space');
  await go(/Start chatting/);
  await page.keyboard.press('Enter');
  await expect(page.getByRole('navigation')).toBeVisible();
  await go(/New channel/);
  await page.keyboard.press('Enter');
  await page.keyboard.type('Tastatur');
  await page.keyboard.press('Enter');
  await expect(page.getByRole('heading', { name: 'Tastatur' })).toBeFocused();
  await go(/Message to Tastatur/);
  await page.keyboard.type('Ohne Maus');
  await page.keyboard.press('Enter');
  await expect(page.locator('.body')).toHaveText('Ohne Maus');
  await page.keyboard.press('Control+k');
  await expect(page.getByLabel('Search in all your conversations')).toBeFocused();
  check();
});

test('new messages are read out', async ({ browser }) => {
  const [anna, ben] = await Promise.all([person(browser, 'Anna'), person(browser, 'Ben')]);
  await startChat(anna.page, ben.user);
  await write(anna.page, 'eins');
  await entry(ben.page, /^Anna/).click();
  await expect(ben.page.locator('.body')).toBeVisible();
  await write(anna.page, 'zwei');
  await expect(ben.page.locator('#live')).toContainText('Anna: zwei');
});
