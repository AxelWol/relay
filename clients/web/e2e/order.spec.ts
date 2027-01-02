import { readFileSync } from 'node:fs';
import { expect, type Locator, type Page } from '@playwright/test';
import { a11y, contrast, device, entries, entry, newChannel, person, settings, startChat, test, write } from './help';

const part = (page: Page, name: string) => page.getByRole('navigation', { name: 'Conversations' }).getByRole('region', { name, exact: true });

test('groups fold and stay so, on all devices', async ({ browser }) => {
  const [anna, ben] = await Promise.all([person(browser, 'Anna'), person(browser, 'Ben')]);
  const { page } = anna;
  await startChat(page, ben.user);
  await write(page, 'Hallo Ben');
  await newChannel(page, 'Garten');
  await newChannel(page, 'Keller');
  const other = await device(browser, anna.user);
  const head = (p: Page, name: string) => part(p, name).getByRole('heading').getByRole('button');
  await expect(head(page, 'Channels')).toHaveAttribute('aria-expanded', 'true');
  const arrow = head(page, 'Channels').locator('path'), down = 'm5 9 7 7 7-7', up = 'm5 15 7-7 7 7';
  await expect(arrow).toHaveAttribute('d', down);

  // The open conversation stays, the others hide. By mouse here, by keyboard below.
  await head(page, 'Channels').click();
  await expect(head(page, 'Channels')).toHaveAttribute('aria-expanded', 'false');
  await expect(arrow).toHaveAttribute('d', up);
  await expect(entry(page, /Garten/)).toHaveCount(0);
  await expect(entry(page, /Keller/)).toBeVisible();
  await expect(head(other.page, 'Channels')).toHaveAttribute('aria-expanded', 'false');
  await expect(part(other.page, 'Channels').getByRole('listitem')).toHaveCount(0);

  await head(page, 'People').focus();
  await page.keyboard.press('Enter');
  await expect(entry(page, /Ben/)).toHaveCount(0);
  await expect(head(page, 'People')).toBeFocused();
  await expect(head(page, 'People')).toHaveAccessibleName('People');

  // What is hidden still counts.
  await entry(ben.page, /Anna/).click();
  await write(ben.page, 'Hallo Anna');
  await write(ben.page, 'Bist du da?');
  await expect(head(page, 'People')).toHaveAccessibleName(/People.*2 unread messages/);
  await a11y(page, 'folded groups');

  await page.reload();
  await expect(head(page, 'People')).toHaveAttribute('aria-expanded', 'false');
  await expect(head(page, 'Channels')).toHaveAttribute('aria-expanded', 'false');
  // Several times in a row: the last click counts.
  await head(page, 'Channels').click();
  await head(page, 'Channels').click();
  await head(page, 'Channels').click();
  await expect(head(other.page, 'Channels')).toHaveAttribute('aria-expanded', 'true');
  await expect(head(page, 'Channels')).toHaveAttribute('aria-expanded', 'true');
  await expect(entry(page, /Garten/)).toBeVisible();
  await expect(head(other.page, 'People')).toHaveAttribute('aria-expanded', 'false');
});

test('the number of unread messages, at each conversation and at folded groups', async ({ browser }) => {
  test.slow();
  const [anna, ben, cem] = await Promise.all([person(browser, 'Anna'), person(browser, 'Ben'), person(browser, 'Cem')]);
  const { page } = anna;
  await startChat(page, ben.user);
  await write(page, 'Hallo Ben');
  await startChat(page, cem.user);
  await write(page, 'Hallo Cem');
  await newChannel(page, 'Garten');
  const tag = (within: Locator) => within.locator('.badge > [aria-hidden]');
  const people = part(page, 'People').getByRole('heading').getByRole('button');
  const at = (name: RegExp) => entries(part(page, 'People'), name);
  await expect(tag(page.getByRole('navigation', { name: 'Conversations' }))).toHaveCount(0);

  // It counts on, and only where something is new.
  await entry(ben.page, /Anna/).click();
  await write(ben.page, 'Eins');
  await expect(tag(at(/^Ben/))).toHaveText('1');
  await write(ben.page, 'Zwei');
  await expect(tag(at(/^Ben/))).toHaveText('2');
  await expect(at(/^Ben/)).toHaveAccessibleName(/2 unread messages$/);
  await expect(at(/^Ben/)).toHaveCSS('font-weight', '600');
  await expect(tag(at(/^Cem/))).toHaveCount(0);
  await expect(at(/^Cem/)).toHaveCSS('font-weight', '400');
  await entry(cem.page, /Anna/).click();
  await write(cem.page, `@${anna.user}, kommst du?`);
  await expect(tag(at(/^Cem/))).toHaveText('@1');
  await expect(at(/^Cem/)).toHaveAccessibleName(/1 unread message, .+/);

  // The sum is at the heading only while the group is folded.
  await expect(tag(people)).toHaveCount(0);
  await people.click();
  await expect(tag(people)).toHaveText('@3');
  await expect(people).toHaveAccessibleName(/^People.*3 unread messages/);
  await write(ben.page, 'Drei');
  await expect(tag(people)).toHaveText('@4');

  // Easy to read and to see in both colour schemes.
  for (const colorScheme of ['light', 'dark'] as const) {
    await page.emulateMedia({ colorScheme });
    await expect(page.locator('html')).toHaveCSS('color-scheme', 'light dark');
    const tint = await people.locator('.badge').evaluate((b) => { const s = getComputedStyle(b); return { text: s.color, paper: s.backgroundColor, edge: s.borderTopColor, around: getComputedStyle(document.documentElement).backgroundColor }; });
    expect(contrast(tint.text, tint.paper), `${colorScheme}: number`).toBeGreaterThan(7);
    expect(contrast(tint.edge, tint.around), `${colorScheme}: edge`).toBeGreaterThan(3);
    await a11y(page, `unread, ${colorScheme}`);
  }

  // Reading takes it away, here and from the sum.
  await people.click();
  await expect(tag(people)).toHaveCount(0);
  await at(/^Ben/).click();
  await expect(tag(at(/^Ben/))).toHaveCount(0);
  await people.click();
  await expect(tag(people)).toHaveText('@1');
});

test('the menu at a conversation in the list', async ({ browser }) => {
  test.slow();
  const [anna, ben] = await Promise.all([person(browser, 'Anna'), person(browser, 'Ben')]);
  const { page } = anna;
  await startChat(page, ben.user);
  await write(page, 'Hallo Ben');
  await newChannel(page, 'Garten');
  await newChannel(page, 'Keller');
  const dots = (name: string, group?: string) => (group ? part(page, group) : page.getByRole('navigation', { name: 'Conversations' })).getByRole('button', { name: `Actions for ${name}` }).last();
  const menu = page.getByRole('menu');
  const pick = (name: string | RegExp) => menu.getByRole('menuitem', { name }).click();

  // Out of the way until the mouse or the keyboard comes near. One menu at a time.
  await page.getByRole('textbox', { name: /^Message to/ }).hover();
  await expect(dots('Garten')).toHaveCSS('opacity', '0');
  await entry(page, /Garten/).hover();
  await expect(dots('Garten')).toHaveCSS('opacity', '1');
  await dots('Garten').click();
  await expect(menu).toHaveAccessibleName('Actions for Garten');
  await expect(dots('Garten')).toHaveAttribute('aria-expanded', 'true');
  await a11y(page, 'menu of a channel');
  await dots('Keller').click();
  await expect(menu).toHaveAccessibleName('Actions for Keller');
  await dots('Keller').click();
  await expect(menu).toHaveCount(0);
  await dots('Garten').click();
  await page.getByRole('heading', { name: 'Keller', level: 1 }).click();
  await expect(menu).toHaveCount(0);
  await expect(page.getByRole('heading', { name: 'Keller', level: 1 })).toBeVisible();

  // With the keyboard, into a second page and back.
  await dots('Garten').focus();
  await page.keyboard.press('Enter');
  await expect(menu.getByRole('menuitem', { name: 'Quick info' })).toBeFocused();
  await page.keyboard.press('ArrowUp');
  await expect(menu.getByRole('menuitem', { name: 'Leave …' })).toBeFocused();
  await page.keyboard.press('Home');
  await page.keyboard.press('ArrowDown');
  await page.keyboard.press('ArrowDown');
  await expect(menu.getByRole('menuitem', { name: 'Category' })).toBeFocused();
  await page.keyboard.press('ArrowRight');
  await expect(menu.getByRole('menuitem', { name: 'Back' })).toBeFocused();
  await page.keyboard.press('ArrowLeft');
  await expect(menu.getByRole('menuitem', { name: 'Quick info' })).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(menu).toHaveCount(0);
  await expect(dots('Garten')).toBeFocused();

  // The entry moves to another group, and the focus goes with it.
  await page.keyboard.press('Enter');
  await pick('Add to favourites');
  await expect(entries(part(page, 'Favourites'), /Garten/)).toBeVisible();
  await expect(dots('Garten', 'Favourites')).toBeFocused();
  await dots('Garten').click();
  await pick('Remove from favourites');
  await expect(part(page, 'Favourites')).toHaveCount(0);

  await dots('Garten').click();
  await pick('Category');
  await pick('New category …');
  await page.getByRole('dialog').getByLabel('Name of the category').fill('Verein');
  await page.getByRole('dialog').getByRole('button', { name: 'Create' }).click();
  await expect(entries(part(page, 'Verein'), /Garten/)).toBeVisible();
  await dots('Keller').click();
  await pick('Category');
  await menu.getByRole('menuitemradio', { name: 'Verein' }).click();
  await expect(entries(part(page, 'Verein'), /Keller/)).toBeVisible();
  await dots('Garten').click();
  await pick(/Category.*Verein/);
  await expect(menu.getByRole('menuitemradio', { name: 'Verein' })).toHaveAttribute('aria-checked', 'true');
  await a11y(page, 'menu of categories');
  await pick('Take out of the category');
  await expect(entries(part(page, 'Channels'), /Garten/)).toBeVisible();

  await dots('Garten').click();
  await pick('Notifications');
  await menu.getByRole('menuitemradio', { name: 'Never' }).click();
  await dots('Garten').click();
  await pick('Notifications');
  await expect(menu.getByRole('menuitemradio', { name: 'Never' })).toHaveAttribute('aria-checked', 'true');
  await page.keyboard.press('Escape');

  // Read without opening it.
  await entry(ben.page, /Anna/).click();
  await write(ben.page, 'Hallo Anna');
  await expect(entry(page, /Ben.*1 unread/)).toBeVisible();
  await dots('Ben').click();
  await expect(menu.getByRole('menuitem', { name: 'Leave …' })).toHaveCount(0);
  await pick('Mark as read');
  await expect(entry(page, /Ben.*unread/)).toHaveCount(0);
  await expect(page.getByRole('heading', { name: 'Keller', level: 1 })).toBeVisible();

  await dots('Garten').click();
  await pick('Quick info');
  const info = page.getByRole('dialog', { name: 'Garten' });
  await expect(info).toContainText('People (1)');
  await a11y(page, 'quick info');
  await info.getByRole('button', { name: 'Close' }).click();
  await expect(dots('Garten')).toBeFocused();
  await dots('Garten').click();
  await pick('Add people …');
  await page.getByRole('dialog', { name: 'Add people' }).getByRole('button', { name: 'Close' }).click();

  await dots('Ben').click();
  await pick('Move to my archive');
  await expect(entry(page, /Ben/)).toHaveCount(0);
  await dots('Garten').click();
  await pick('Leave …');
  await page.getByRole('dialog').getByRole('button', { name: 'Leave' }).click();
  await expect(entry(page, /Garten/)).toHaveCount(0);
  // The other conversation stays open.
  await expect(page.getByRole('heading', { name: 'Keller', level: 1 })).toBeVisible();
  anna.check();
});

test('favourites, categories and the newest at the top, the same on all devices', async ({ browser }) => {
  const [anna, ben] = await Promise.all([person(browser, 'Anna'), person(browser, 'Ben')]);
  const { page } = anna;
  await startChat(page, ben.user);
  await write(page, 'Hallo Ben');
  await newChannel(page, 'Garten');
  const other = await device(browser, anna.user);
  await expect(entry(other.page, /Garten/)).toBeVisible();

  await page.getByRole('button', { name: 'Make Garten a favourite' }).click();
  await expect(entries(part(page, 'Favourites'), /Garten/)).toBeVisible();
  await expect(part(page, 'Channels')).toHaveCount(0);
  await expect(entries(part(other.page, 'Favourites'), /Garten/)).toBeVisible();
  await expect(page.getByRole('button', { name: 'Garten is a favourite. Remove it' })).toHaveAttribute('aria-pressed', 'true');

  // A category of one's own, made on the other device.
  await entry(other.page, /Ben/).click();
  await other.page.getByRole('button', { name: /details/i }).click();
  const place = other.page.getByRole('complementary');
  await place.getByLabel('Category').selectOption({ label: 'New category …' });
  await place.getByLabel('Name of the category').fill('Nachbarn');
  await place.getByRole('button', { name: 'Create' }).click();
  await expect(entries(part(page, 'Nachbarn'), /Ben/)).toBeVisible();
  // A favourite in a category stands in both places.
  const both = (n: number) => expect(entries(page.getByRole('navigation', { name: 'Conversations' }), /Ben/)).toHaveCount(n);
  await both(1);
  await place.getByLabel('Favourite').click();
  await both(2);
  await place.getByLabel('Favourite').click();
  await both(1);
  // Two quick clicks on a slow connection: both count.
  await other.page.route('**/v1/me/preferences', async (r) => { await new Promise((ok) => setTimeout(ok, 700)); await r.continue(); });
  await place.getByLabel('Favourite').click();
  await expect(place.getByLabel('Favourite')).toBeChecked({ timeout: 500 });
  await place.getByLabel('Favourite').click();
  await expect(place.getByLabel('Favourite')).not.toBeChecked({ timeout: 500 });
  await page.waitForTimeout(3000);
  await both(1);
  await expect(place.getByLabel('Favourite')).not.toBeChecked();
  await other.page.unroute('**/v1/me/preferences');
  await a11y(other.page, 'details with my list');

  // Whoever signs in on a second device hears about it on the first one.
  await page.getByRole('button', { name: 'That was me' }).click();
  await expect(page.getByRole('region', { name: 'Change to your account' })).toHaveCount(0);
  // News come first, and leave again once they are read on any device.
  await entry(other.page, /Garten/).click();
  await entry(ben.page, /Anna/).click();
  await write(ben.page, 'Hallo Anna');
  const news = entries(part(page, 'Latest unread'), /Ben.*1 unread/);
  await expect(news).toBeVisible();
  expect(await page.getByRole('navigation', { name: 'Conversations' }).getByRole('region').first().getAttribute('aria-label')).toBe('Latest unread');
  await news.click();
  await expect(page.locator('.body', { hasText: 'Hallo Anna' })).toBeVisible();
  await expect(part(page, 'Latest unread')).toHaveCount(0);

  await page.getByRole('button', { name: 'Arrange this list' }).click();
  const d = page.getByRole('dialog');
  await d.getByLabel('Name of the category').fill('Verein');
  await d.getByRole('button', { name: 'Create' }).click();
  await d.getByRole('button', { name: 'Move Verein up' }).click();
  await expect(d.getByRole('button', { name: 'Move Verein up' })).toHaveCount(0);
  await a11y(page, 'arrange');
  await d.getByRole('button', { name: 'Rename Nachbarn' }).click();
  await d.getByLabel('Name of the category').first().fill('Nachbarschaft');
  await d.getByRole('button', { name: 'Save' }).click();
  await expect(part(other.page, 'Nachbarschaft')).toBeVisible();
  await d.getByLabel('Latest unread at the top').selectOption('Do not show');
  await d.getByRole('button', { name: 'Close' }).click();
  await newChannel(page, 'Ablage');
  await write(ben.page, 'Noch etwas');
  await expect(entry(page, /Ben.*1 unread/)).toBeVisible();
  await expect(part(page, 'Latest unread')).toHaveCount(0);

  // Colours and language go along, too.
  const s = await settings(page, 'Display');
  await s.getByLabel('Colours').selectOption('dark');
  await expect(other.page.locator('html')).toHaveAttribute('data-theme', 'dark');
  await s.getByLabel('Language').selectOption('de');
  await expect(other.page.getByRole('button', { name: 'Neue Nachricht' })).toBeVisible();
  anna.check(); ben.check(); other.check();
});

test('threads, and more people for a conversation', async ({ browser }) => {
  const [anna, ben, kim] = await Promise.all([person(browser, 'Anna'), person(browser, 'Ben'), person(browser, 'Kim')]);
  await startChat(anna.page, ben.user);
  await write(anna.page, 'Wann fahren wir?');
  await entry(ben.page, /Anna/).click();
  const actions = ben.page.locator('.message', { hasText: 'Wann fahren wir?' });
  await actions.getByRole('button', { name: /^Actions/ }).click();
  await actions.getByRole('button', { name: 'Reply', exact: true }).click();
  await write(ben.page, 'Am Freitag');
  await write(anna.page, 'Etwas ganz anderes');
  await anna.page.getByRole('button', { name: /^1 answer, last/ }).click();
  const thread = anna.page.getByRole('complementary', { name: 'Thread' });
  await expect(thread.locator('.body')).toHaveText(['Wann fahren wir?', 'Am Freitag']);
  await a11y(anna.page, 'thread');
  await thread.getByRole('textbox', { name: 'Answer in this thread' }).fill('Um 8 **Uhr**');
  await anna.page.keyboard.press('Enter');
  await expect(thread.locator('.body')).toHaveText(['Wann fahren wir?', 'Am Freitag', 'Um 8 Uhr']);
  await expect(thread.getByRole('textbox', { name: 'Answer in this thread' })).toHaveValue('');
  // Suggestions and the toolbar belong to the field they stand at.
  await thread.getByRole('textbox', { name: 'Answer in this thread' }).pressSequentially('@be');
  await expect(thread.getByRole('list', { name: 'Suggestions' }).getByRole('button')).toHaveCount(1);
  await anna.page.keyboard.press('Tab');
  await expect(thread.getByRole('textbox', { name: 'Answer in this thread' })).toHaveValue(new RegExp(`^@${ben.user} $`));
  await expect(anna.page.getByRole('textbox', { name: /^Message to/ })).toHaveValue('');
  await thread.getByRole('textbox', { name: 'Answer in this thread' }).fill('');
  await anna.page.keyboard.press('Escape');
  await expect(thread).toHaveCount(0);
  await expect(ben.page.getByRole('button', { name: /^2 answers, last/ })).toBeVisible();

  // The same people and one more in a conversation of their own.
  const add = async (how?: string) => {
    await anna.page.getByRole('button', { name: 'Add people', exact: true }).click();
    const d = anna.page.getByRole('dialog', { name: 'Add people' });
    await d.getByLabel('Who should join?').fill(kim.user);
    await d.getByRole('listitem').getByRole('button').first().click();
    if (how) await d.getByLabel(how).check();
    await a11y(anna.page, 'add people');
    await d.getByRole('button', { name: how || !(await d.getByRole('radio').count()) ? 'Add 1 person' : 'Start conversation' }).click();
    await expect(d).toHaveCount(0);
  };
  await add();
  await expect(anna.page.getByRole('heading', { level: 1 })).toContainText('Kim');
  await write(anna.page, 'Zu dritt');
  await entry(kim.page, /Anna, Ben|Ben, Anna/).click();
  await expect(kim.page.locator('.body')).toHaveText(['Zu dritt']);
  // Or here, where they can read what was written before.
  await entry(anna.page, /^Ben$/).click();
  await expect(anna.page.locator('.body', { hasText: 'Etwas ganz anderes' })).toBeVisible();
  await add('Add them to this conversation');
  const people = entries(part(kim.page, 'People'));
  await expect(people).toHaveCount(2);
  await people.nth(0).click();
  // Both have the same name. The page needs a moment to change.
  const before = kim.page.locator('.body', { hasText: 'Etwas ganz anderes' });
  if (!(await before.waitFor({ timeout: 5000 }).then(() => true, () => false))) await people.nth(1).click();
  await expect(before).toBeVisible();
  await newChannel(anna.page, 'Fahrt');
  await add();
  await expect(entry(kim.page, /Fahrt/)).toBeVisible();
  anna.check(); ben.check(); kim.check();
});

test('the archive: put away, search, save, restore, delete', async ({ browser }) => {
  const [anna, ben] = await Promise.all([person(browser, 'Anna'), person(browser, 'Ben')]);
  const { page } = anna;
  await newChannel(page, 'Umzug 2019', 'Postcard');
  await write(page, 'Der Schlüssel liegt beim Hausmeister');
  await startChat(page, ben.user);
  await write(page, 'Der Schlüssel ist weg');
  const details = async () => { await page.getByRole('button', { name: /details/i }).click(); return page.getByRole('complementary'); };
  await (await details()).getByRole('button', { name: 'Move to my archive' }).click();
  await expect(part(page, 'People')).toHaveCount(0);
  await entry(page, /Umzug/).click();
  await (page.getByRole('complementary')).getByRole('button', { name: 'Move to my archive' }).click();
  await expect(part(page, 'Channels')).toHaveCount(0);

  const search = async (archive: boolean, found: string) => {
    await page.getByRole('navigation').getByRole('button', { name: 'Search', exact: true }).click();
    const d = page.getByRole('dialog', { name: 'Search' });
    await d.getByLabel('Search in all your conversations').fill('schlüssel');
    if (archive) await d.getByLabel('Search the archive too').check();
    await d.getByRole('button', { name: 'Search', exact: true }).click();
    await expect(d.getByRole('status').filter({ hasText: 'found' })).toHaveText(found);
    if (archive) await expect(d.getByText('in the archive')).toHaveCount(2);
    await d.getByRole('button', { name: 'Close' }).click();
  };
  await search(false, '0 messages found');
  await search(true, '2 messages found');

  await page.getByRole('button', { name: 'Archive', exact: true }).click();
  const d = page.getByRole('dialog', { name: 'Archive' });
  await a11y(page, 'archive');
  await d.getByRole('button', { name: 'Save a backup: Umzug 2019' }).click();
  const b = page.getByRole('dialog', { name: 'Save a backup' });
  await a11y(page, 'backup');
  const file = page.waitForEvent('download');
  await b.getByRole('button', { name: 'Save', exact: true }).click();
  const saved = await file;
  expect(saved.suggestedFilename()).toMatch(/^Umzug 2019.*\.zip$/);
  const zip = readFileSync(await saved.path());
  expect(zip.subarray(0, 2).toString()).toBe('PK');
  expect(zip.includes('Der Schlüssel liegt beim Hausmeister')).toBe(true);
  await expect(b.getByText('Saved: 1 message, 0 files.')).toBeVisible();
  await b.getByRole('button', { name: 'Close' }).click();

  await d.getByRole('button', { name: /^Restore Ben/ }).click();
  await expect(entries(part(page, 'People'), /Ben/)).toBeVisible();
  await d.getByRole('button', { name: 'Delete forever: Umzug 2019' }).click();
  await page.getByRole('dialog', { name: 'Delete forever' }).getByRole('button', { name: 'Delete forever' }).click();
  await expect(d.getByText('The archive is empty.')).toBeVisible();
  await d.getByRole('button', { name: 'Close' }).click();
  await expect(page.getByRole('button', { name: 'Archive', exact: true })).toHaveCount(0);
  anna.check(); ben.check();
});

test('the page itself never scrolls, however long the lists are', async ({ browser }) => {
  const { page, check } = await person(browser, 'Anna');
  await newChannel(page, 'Lang', 'Postcard');
  for (let i = 0; i < 40; i++) await write(page, `Zeile ${i}`);
  for (const [width, height] of [[1280, 800], [900, 500], [1180, 400]] as const) {
    await page.setViewportSize({ width, height });
    await page.locator('.body').last().scrollIntoViewIfNeeded();
    // Even a script, or a screen reader that jumps to a hidden text, cannot push the window away.
    const top = await page.evaluate(() => { document.querySelector('.sr')?.scrollIntoView(); scrollTo(0, 9999); document.querySelector('#root')?.scrollTo(0, 9999); return [document.documentElement, document.body, ...document.querySelectorAll('.app')].map((e) => [e.scrollTop, e.scrollHeight - e.clientHeight]); });
    expect(top.slice(0, 1), `${width}x${height}`).toEqual([[0, 0]]);
    expect(top.map((t) => t[0])).toEqual(top.map(() => 0));
    await expect(page.getByRole('textbox', { name: /^Message to/ })).toBeInViewport();
    // Further up, a button leads back. It must not cover the field for writing.
    await page.locator('.body').first().scrollIntoViewIfNeeded();
    const back = page.getByRole('button', { name: 'Go to newest' });
    await expect(back).toBeVisible();
    const [b, field] = await Promise.all([back.boundingBox(), page.locator('form.composer').boundingBox()]);
    expect((b?.y ?? 9999) + (b?.height ?? 0)).toBeLessThanOrEqual(field?.y ?? 0);
    await back.click();
    await expect(back).toHaveCount(0);
  }
  check();
});
