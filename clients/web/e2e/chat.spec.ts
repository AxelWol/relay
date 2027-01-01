import { expect } from '@playwright/test';
import { a11y, contrast, entry, person, PNG, startChat, strict, test, write } from './help';


test('two people write, answer, react, edit, delete, send a picture and search', async ({ browser }) => {
  const [anna, ben] = await Promise.all([person(browser, 'Anna'), person(browser, 'Ben')]);
  await startChat(anna.page, ben.user);
  await write(anna.page, 'Hallo **Ben**, siehe https://example.org/plan', 'Hallo Ben, siehe');
  await expect(entry(ben.page, /Anna.*1 unread message/)).toBeVisible();
  await expect(ben.page).toHaveTitle(/^\(1\) Relay/);
  await entry(ben.page, /^Anna/).click();
  await expect(ben.page.locator('.body strong')).toHaveText('Ben');
  await expect(ben.page.getByRole('link', { name: 'https://example.org/plan' })).toHaveAttribute('rel', /noopener/);
  await expect(ben.page).toHaveTitle(/^Relay/);

  await ben.page.locator('.message').first().hover();
  await ben.page.getByRole('button', { name: 'Actions for the message from Anna' }).click();
  await ben.page.getByRole('button', { name: 'React with 👍' }).click();
  await expect(anna.page.getByRole('button', { name: '👍, 1 person: Ben' })).toBeVisible();
  await ben.page.getByRole('button', { name: 'Actions for the message from Anna' }).click();
  await ben.page.getByRole('button', { name: 'Reply' }).click();
  await write(ben.page, 'Schau ich mir an');
  await expect(anna.page.locator('.quote')).toContainText('Anna');

  await anna.page.locator('.message', { hasText: 'example.org/plan' }).first().hover();
  await anna.page.getByRole('button', { name: 'Actions for the message from Anna' }).first().click();
  await anna.page.getByRole('button', { name: 'Edit' }).click();
  await anna.page.getByRole('textbox', { name: /^Message to/ }).fill('Der Plan ist fertig');
  await anna.page.getByRole('button', { name: 'Save' }).click();
  await expect(ben.page.locator('.body', { hasText: 'Der Plan ist fertig' })).toBeVisible();
  await expect(ben.page.getByText('(edited)')).toBeVisible();

  await anna.page.locator('input[type=file]').setInputFiles([{ name: 'skizze.png', mimeType: 'image/png', buffer: PNG }, { name: 'seite.html', mimeType: 'text/html', buffer: Buffer.from('<script>alert(1)</script>') }]);
  await anna.page.getByLabel(/Describe “skizze.png”/).fill('Skizze des Plans');
  await anna.page.getByRole('button', { name: 'Send', exact: true }).click();
  const img = ben.page.getByRole('button', { name: 'Open picture: Skizze des Plans' }).locator('img');
  await expect(img).toBeVisible();
  await expect.poll(() => img.evaluate((i) => (i as HTMLImageElement).naturalWidth)).toBe(10);
  // Pages with scripts can be saved but never opened inside Relay.
  await expect(ben.page.getByRole('button', { name: /^Open seite.html/ })).toHaveCount(0);
  const download = ben.page.waitForEvent('download');
  await ben.page.getByRole('button', { name: /^Save seite.html/ }).click();
  expect((await download).suggestedFilename()).toBe('seite.html');

  await ben.page.getByRole('button', { name: 'Search' }).click();
  await ben.page.getByLabel('Search in all your conversations').fill('plan fertig');
  await ben.page.keyboard.press('Enter');
  await expect(ben.page.getByText('1 message found')).toBeVisible();
  await ben.page.getByRole('dialog').getByRole('listitem').getByRole('button').click();
  await expect(ben.page.locator('.message:focus')).toContainText('Der Plan ist fertig');

  await anna.page.locator('.message', { hasText: 'Der Plan ist fertig' }).first().hover();
  await anna.page.getByRole('button', { name: 'Actions for the message from Anna' }).first().click();
  await anna.page.getByRole('button', { name: 'Delete' }).click();
  await anna.page.getByRole('dialog').getByRole('button', { name: 'Delete' }).click();
  await expect(ben.page.getByText('This message was deleted')).toBeVisible();
  await expect(ben.page.locator('.body', { hasText: 'Der Plan ist fertig' })).toHaveCount(0);

  // Both compare the safety number.
  const numbers = [];
  for (const [p, other] of [[anna, 'Ben'], [ben, 'Anna']] as const) {
    await p.page.getByRole('button', { name: /^Letter/ }).click();
    await p.page.getByRole('complementary').getByRole('button', { name: other }).click();
    numbers.push(await p.page.getByRole('group', { name: 'Safety number' }).textContent());
  }
  expect(numbers[0]).toBe(numbers[1]);
  await anna.page.getByRole('button', { name: 'The numbers are the same' }).click();
  await expect(anna.page.getByText('You checked this person')).toBeVisible();
  anna.check();
  ben.check();
});

test('sealed letters are purple, and only problems are red', async ({ browser }) => {
  const { page, check } = await person(browser, 'Anna');
  await page.getByRole('button', { name: 'New channel' }).click();
  await page.getByLabel('Name', { exact: true }).fill('Vorstand');
  await page.getByLabel(/Sealed letter/).check();
  await page.getByRole('button', { name: 'Create channel' }).click();
  const field = page.getByRole('textbox', { name: /^Message to Vorstand/ });
  await expect(field).toBeVisible();
  for (const colorScheme of ['light', 'dark'] as const) {
    await page.emulateMedia({ colorScheme });
    await field.focus();
    const tint = await page.evaluate(() => {
      const of = (s: string) => { const e = document.querySelector(s); if (!e) throw new Error(s); return getComputedStyle(e); };
      const red = document.body.appendChild(Object.assign(document.createElement('p'), { className: 'problem' }));
      const r = { seal: of('.level.confidential circle').fill, letter: of('.level.confidential rect').fill, frame: of('form.composer').borderTopColor, field: of('form.composer textarea').outlineColor, problem: getComputedStyle(red).color, paper: of('main').backgroundColor, list: getComputedStyle(document.documentElement).backgroundColor };
      red.remove();
      return r;
    });
    expect([tint.frame, tint.field], colorScheme).toEqual([tint.seal, tint.seal]);
    // Purple: more blue than red, and least green. A problem has more red than blue.
    const [r = 0, g = 0, b = 0] = (tint.seal.match(/\d+/g) ?? []).map(Number);
    expect(b > r && r > g, `${colorScheme}: ${tint.seal}`).toBe(true);
    const [pr = 0, , pb = 0] = (tint.problem.match(/\d+/g) ?? []).map(Number);
    expect(pr, `${colorScheme}: ${tint.problem}`).toBeGreaterThan(pb);
    for (const behind of [tint.letter, tint.paper, tint.list]) expect(contrast(tint.seal, behind), `${colorScheme}: ${tint.seal} on ${behind}`).toBeGreaterThan(4.5);
    await a11y(page, `sealed letter, ${colorScheme}`);
  }
  check();
});

test('channels with levels, members, a public channel and a reload', async ({ browser }) => {
  const [anna, ben] = await Promise.all([person(browser, 'Anna'), person(browser, 'Ben')]);
  await anna.page.getByRole('button', { name: 'New channel' }).click();
  await anna.page.getByLabel('Name', { exact: true }).fill('Vorstand');
  await anna.page.getByLabel(/Sealed letter/).check();
  await expect(anna.page.getByLabel(/connected servers/)).toHaveCount(0);
  await anna.page.getByRole('button', { name: 'Create channel' }).click();
  await write(anna.page, 'Vor Bens Zeit');
  await anna.page.getByRole('button', { name: /^Sealed letter/ }).click();
  await anna.page.getByLabel('Add person').fill(ben.user);
  await anna.page.getByRole('complementary').getByRole('button', { name: new RegExp(`Ben @${ben.user}`) }).click();
  await expect(anna.page.getByText('People (2)')).toBeVisible();
  await write(anna.page, 'Willkommen Ben');
  await entry(ben.page, /Vorstand/).click();
  await expect(ben.page.locator('.body', { hasText: 'Willkommen Ben' })).toBeVisible();
  await expect(ben.page.locator('.body', { hasText: 'Vor Bens Zeit' })).toHaveCount(0);
  await expect(ben.page.getByText(/Written before you joined/)).toBeVisible();
  // Everything is still there after a restart, without a password.
  await ben.page.reload();
  await entry(ben.page, /Vorstand/).click();
  await expect(ben.page.locator('.body', { hasText: 'Willkommen Ben' })).toBeVisible();
  await write(ben.page, 'Wieder da');
  await expect(anna.page.locator('.body', { hasText: 'Wieder da' })).toBeVisible();

  const name = `Kantine ${anna.user}`;
  await anna.page.getByRole('button', { name: 'New channel' }).click();
  await anna.page.getByRole('dialog').getByLabel('Name', { exact: true }).fill(name);
  await anna.page.getByLabel(/Postcard/).check();
  await anna.page.getByLabel(/Everybody on this server/).check();
  await anna.page.getByRole('button', { name: 'Create channel' }).click();
  await expect(anna.page.getByRole('heading', { name })).toBeVisible();
  await expect(anna.page.locator('.level-note')).toContainText('The operator of the server can read it');
  await write(anna.page, 'Heute gibt es Suppe');
  await ben.page.getByRole('button', { name: 'Find channels' }).click();
  await ben.page.getByLabel('Name or topic').fill(name);
  await ben.page.getByRole('button', { name: `Join ${name}` }).click();
  await expect(ben.page.getByRole('heading', { name })).toBeVisible();
  // Somebody who is already in the channel finds it, too. Others are told why they may miss one.
  await ben.page.getByRole('button', { name: 'Find channels' }).click();
  await ben.page.getByLabel('Name or topic').fill('gibt es nicht');
  await expect(ben.page.getByText('Private channels appear here only for their members')).toBeVisible();
  await ben.page.getByLabel('Name or topic').fill(name);
  await ben.page.getByRole('button', { name: `Open ${name}` }).click();
  await expect(ben.page.getByRole('dialog')).toBeHidden();
  await expect(ben.page.locator('.body', { hasText: 'Heute gibt es Suppe' })).toBeVisible();

  // What was not sent yet is still there after looking at another conversation.
  const box = anna.page.getByRole('textbox', { name: /^Message to/ });
  const title = anna.page.getByRole('complementary').getByLabel('Name', { exact: true });
  await anna.page.getByText('Name and storage').click();
  await expect(title).toHaveValue(name);
  await box.fill('Noch nicht fertig');
  await anna.page.locator('input[type=file]').setInputFiles([{ name: 'geheim.txt', mimeType: 'text/plain', buffer: Buffer.from('x') }]);
  await expect(anna.page.getByRole('button', { name: 'Remove geheim.txt' })).toBeVisible();
  await entry(anna.page, /Vorstand/).click();
  await expect(box).toHaveValue('');
  await expect(anna.page.getByRole('button', { name: 'Remove geheim.txt' })).toHaveCount(0);
  await anna.page.getByText('Name and storage').click();
  await expect(title).toHaveValue('Vorstand');
  await entry(anna.page, new RegExp(`^${name}`)).click();
  await expect(box).toHaveValue('Noch nicht fertig');
  await box.fill('');

  // A web service gets a secret address, and loses it again.
  await anna.page.getByText('Connect a web service').first().click();
  await anna.page.getByLabel('Name of the service').fill('Kasse');
  await anna.page.getByRole('button', { name: 'Connect a web service' }).click();
  const path = new URL((await anna.page.locator('.code').textContent()) ?? '').pathname;
  const post = () => anna.page.evaluate(async (p) => (await fetch(p, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ text: 'Kasse offen' }) })).status, path);
  expect(await post()).toBe(204);
  await expect(ben.page.locator('.body', { hasText: 'Kasse offen' })).toBeVisible();
  await anna.page.getByRole('button', { name: 'Remove Kasse' }).click();
  await anna.page.getByRole('dialog').getByRole('button', { name: 'Remove' }).click();
  await expect(anna.page.getByRole('button', { name: 'Remove Kasse' })).toHaveCount(0);
  expect(await post()).toBe(404);
  anna.check();
  ben.check();
});

test('messages written while offline are not lost', async ({ browser }) => {
  const anna = await person(browser, 'Anna');
  await anna.page.getByRole('button', { name: 'New channel' }).click();
  await anna.page.getByLabel('Name', { exact: true }).fill('Notizen');
  await anna.page.getByRole('button', { name: 'Create channel' }).click();
  await write(anna.page, 'online');
  await anna.context.setOffline(true);
  const box = anna.page.getByRole('textbox', { name: /^Message to/ });
  for (const text of ['im Tunnel', 'noch im Tunnel']) {
    await box.fill(text);
    await anna.page.keyboard.press('Enter');
  }
  await expect(anna.page.getByRole('alert').filter({ hasText: 'Not sent. No connection to the server' })).toHaveCount(2);
  await anna.context.setOffline(false);
  await anna.page.getByRole('button', { name: 'Send again' }).first().click();
  await expect(anna.page.locator('li[id^="m-"] .body')).toHaveText(['online', 'im Tunnel']);
  await anna.page.getByRole('button', { name: 'Send again' }).click();
  await expect(anna.page.locator('li[id^="m-"] .body')).toHaveText(['online', 'im Tunnel', 'noch im Tunnel']);
  await expect(anna.page.getByRole('button', { name: 'Send again' })).toHaveCount(0);
});

test('a script in a message or a name does nothing', async ({ browser }) => {
  const anna = await person(browser, 'Anna');
  const check = strict(anna.page);
  const evil = '<img src=x onerror="document.title=1"><script>document.title=1</script>';
  await anna.page.getByRole('button', { name: 'New channel' }).click();
  await anna.page.getByLabel('Name', { exact: true }).fill(evil);
  await anna.page.getByRole('button', { name: 'Create channel' }).click();
  await anna.page.getByRole('textbox', { name: /^Message to/ }).fill(evil);
  await anna.page.keyboard.press('Enter');
  await expect(anna.page.locator('.body')).toHaveText(evil);
  await expect(anna.page).toHaveTitle(/^Relay/);
  check();
});
