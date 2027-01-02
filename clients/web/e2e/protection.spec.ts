// Data protection, and protection against people who mean no good.
import { expect, type Page } from '@playwright/test';
import { a11y, administrator, area, PASSWORD, person, settings, startChat, test, write } from './help';

/** What applies to everybody who has changed nothing. The test server is more open than that. */
async function careful(page: Page) {
  const d = await settings(page, 'Data protection');
  await d.getByLabel('Who can write to you first').selectOption('People from my teams and channels');
  await d.getByLabel('Who can add you to channels').selectOption('Nobody without asking me');
  await page.keyboard.press('Escape');
  await expect(d).toHaveCount(0);
}
async function knock(page: Page, user: string, intro: string) {
  await page.getByRole('button', { name: 'New message' }).click();
  const d = page.getByRole('dialog', { name: 'New message' });
  await d.getByLabel('Who do you want to write to?').fill(user);
  await d.getByRole('listitem').getByRole('button').first().click();
  await d.getByLabel('Short introduction').fill(intro);
  await d.getByRole('button', { name: 'Start conversation' }).click();
  await expect(d).toHaveCount(0);
  await expect(page.getByRole('textbox', { name: /^Message to/ })).toBeVisible();
}
const requests = (page: Page) => page.getByRole('button', { name: /^Requests/ });

test('strangers send a request first', async ({ browser }) => {
  const [ann, bea] = [await person(browser, 'Ann'), await person(browser, 'Bea')];
  await careful(bea.page);
  await knock(ann.page, bea.user, 'Hello from the choir. See https://evil.example');
  await expect(ann.page.getByText('Not answered yet: Bea.')).toBeVisible();
  await write(ann.page, 'Are you coming on Friday?');

  await requests(bea.page).click();
  const d = bea.page.getByRole('dialog', { name: 'Requests' });
  await expect(d.getByText('wants to write to you')).toBeVisible();
  await expect(d.getByText('First contact')).toBeVisible();
  await expect(d.getByText('The account was created today')).toBeVisible();
  // The text is there, but nothing in it can be opened.
  await expect(d.getByText('Hello from the choir.')).toBeVisible();
  await expect(d.getByRole('link')).toHaveCount(0);
  await expect(bea.page.getByText('Are you coming on Friday?')).toHaveCount(0);
  await a11y(bea.page, 'requests');
  await d.getByRole('button', { name: 'Recognise scams' }).click();
  await expect(bea.page.getByRole('dialog', { name: 'Recognise scams' })).toBeVisible();
  await a11y(bea.page, 'scams');
  await bea.page.keyboard.press('Escape');
  await d.getByRole('button', { name: 'Accept: Ann' }).click();
  await expect(d).toHaveCount(0);
  await expect(requests(bea.page)).toHaveCount(0);
  await expect(bea.page.getByText('Are you coming on Friday?')).toBeVisible();
  await write(bea.page, 'Gladly!');
  await expect(ann.page.locator('li[id^="m-"] .body').last()).toContainText('Gladly!');
  await expect(ann.page.getByText('Not answered yet')).toHaveCount(0);
  ann.check();
  bea.check();
});

test('declining, blocking and reporting', async ({ browser }) => {
  const [ada, mal, bea] = [await administrator(browser), await person(browser, 'Mal'), await person(browser, 'Bea')];
  await careful(bea.page);
  await knock(mal.page, bea.user, 'Win now');
  await requests(bea.page).click();
  const d = bea.page.getByRole('dialog', { name: 'Requests' });
  await d.getByRole('button', { name: 'Report: Mal' }).click();
  const r = bea.page.getByRole('dialog', { name: 'Report Mal' });
  await r.getByLabel('What is wrong').fill('Wants money');
  await a11y(bea.page, 'report');
  await r.getByRole('button', { name: 'Report', exact: true }).click();
  // Reporting also blocked them, so the request is gone, and the sender sees no difference.
  await expect(d.getByText('There are no requests.')).toBeVisible();
  // The confirmation stays all the same.
  await expect(r.getByRole('status')).toBeVisible();
  await bea.page.keyboard.press('Escape');
  await expect(r).toHaveCount(0);
  await bea.page.keyboard.press('Escape');
  await expect(mal.page.getByText('Not answered yet: Bea.')).toBeVisible();

  const s = await settings(bea.page, 'Data protection');
  await s.getByRole('button', { name: 'Show (1)' }).click();
  await expect(s.getByText(`@${mal.user}:relay.test`)).toBeVisible();
  await s.getByRole('button', { name: /^Unblock: @mal/ }).click();
  await expect(s.getByText('Nobody is blocked.')).toBeVisible();

  await ada.page.getByRole('button', { name: 'Administration' }).click();
  const a = await area(ada.page.getByRole('dialog', { name: 'Administration' }), 'Reports');
  const row = a.getByRole('listitem').filter({ hasText: mal.user });
  await expect(row).toContainText('Wants money');
  await a11y(ada.page, 'reports');
  await row.getByRole('button', { name: /^Close/ }).click();
  await ada.page.getByRole('dialog', { name: 'Close' }).getByRole('button', { name: 'Close', exact: true }).last().click();
  await expect(row).toHaveCount(0);
});

test('warnings, and hidden messages of blocked people', async ({ browser }) => {
  const [mal, bea] = [await person(browser, 'Mal'), await person(browser, 'Bea')];
  await startChat(mal.page, bea.user);
  await write(mal.page, 'Please send me 500 euros in gift cards today');
  await bea.page.getByRole('navigation', { name: 'Conversations' }).getByRole('button', { name: /^Mal/ }).first().click();
  await expect(bea.page.getByText('This is about money.')).toBeVisible();
  await a11y(bea.page, 'warning');
  await bea.page.locator('li[id^="m-"] .name').first().click();
  const p = bea.page.getByRole('dialog', { name: 'Mal' });
  await p.getByRole('button', { name: 'Block', exact: true }).click();
  await bea.page.getByRole('dialog', { name: 'Block' }).getByRole('button', { name: 'Block' }).click();
  await expect(p.getByRole('button', { name: 'Unblock' })).toBeVisible();
  await bea.page.keyboard.press('Escape');
  await expect(bea.page.getByText('You have blocked Mal.')).toBeVisible();
  await expect(bea.page.getByText('500 euros')).toHaveCount(0);
  await bea.page.getByRole('button', { name: 'Show', exact: true }).click();
  await expect(bea.page.getByText('500 euros')).toBeVisible();
  await bea.page.getByRole('button', { name: 'Unblock' }).click();
  await expect(bea.page.getByText('You have blocked Mal.')).toHaveCount(0);
});

test('the area "Data protection"', async ({ browser }) => {
  const { page, check } = await person(browser, 'Kim');
  const d = await settings(page, 'Data protection');
  for (const title of ['Who can reach you', 'What others see', 'Files', 'What the server learns', 'On this device', 'What is stored', 'Your rights']) await expect(d.getByRole('heading', { name: title, exact: true })).toBeVisible();
  await expect(d.getByText('Only the members can read them, not even the operator.')).toBeVisible();
  await a11y(page, 'data protection');
  await d.getByLabel('Show when I am typing').uncheck();
  await d.getByLabel('Load pictures and films by themselves').selectOption('Never, only when I tap them');
  await d.getByLabel('Also search postcards on the server').uncheck();
  await expect(d.getByText('It is called “Computer”')).toBeVisible();
  await d.getByRole('button', { name: 'Rename' }).click();
  await d.getByRole('textbox', { name: 'Name of this device' }).fill('Kitchen');
  await d.getByRole('button', { name: 'Save' }).click();
  await expect(d.getByText('It is called “Kitchen”')).toBeVisible();
  await page.waitForTimeout(500);
  await page.reload();
  await settings(page, 'Data protection');
  await expect(d.getByLabel('Show when I am typing')).not.toBeChecked();
  await expect(d.getByLabel('Load pictures and films by themselves').locator('option:checked')).toHaveText('Never, only when I tap them');
  await expect(d.getByLabel('Also search postcards on the server')).not.toBeChecked();
  check();
});

test('app lock and hidden content', async ({ browser }) => {
  const { page, check } = await person(browser, 'Kim');
  const d = await settings(page, 'Data protection');
  await d.getByRole('button', { name: 'Set a code' }).click();
  await d.getByLabel('Code for this device').fill('12');
  await d.getByRole('button', { name: 'Save' }).click();
  await expect(d.getByText('The code needs at least 4 characters.')).toBeVisible();
  await d.getByLabel('Code for this device').fill('4711');
  await d.getByRole('button', { name: 'Save' }).click();
  await expect(d.getByText('Relay asks for the code after a break.')).toBeVisible();
  await page.reload();
  await expect(page.getByRole('heading', { name: 'Relay is locked' })).toBeVisible();
  await expect(page.getByRole('navigation', { name: 'Conversations' })).toHaveCount(0);
  await a11y(page, 'lock');
  await page.getByLabel('Code for this device').fill('0000');
  await page.getByRole('button', { name: 'Unlock' }).click();
  await expect(page.getByText('This is not the code.')).toBeVisible();
  await page.getByLabel('Code for this device').fill('4711');
  await page.getByRole('button', { name: 'Unlock' }).click();
  await expect(page.getByRole('navigation', { name: 'Conversations' })).toBeVisible();

  await settings(page, 'Data protection');
  await d.getByLabel('Hide the content in the background').check();
  await page.evaluate(() => { document.hasFocus = () => false; dispatchEvent(new Event('blur')); });
  await expect(d).toBeHidden();
  await page.evaluate(() => { document.hasFocus = () => true; dispatchEvent(new Event('focus')); });
  await expect(d).toBeVisible();
  check();
});

test('changes to the sign-in need proof, and other devices hear about them', async ({ browser }) => {
  const kim = await person(browser, 'Kim');
  const second = await (await browser.newContext()).newPage();
  await second.goto(process.env['RELAY_CLIENT'] === 'rust' ? '/app-rs/' : '/');
  await second.getByLabel('User name').fill(kim.user);
  await second.getByLabel('Password', { exact: true }).fill(PASSWORD);
  await second.getByRole('button', { name: 'Sign in', exact: true }).click();
  await expect(second.getByRole('navigation', { name: 'Conversations' })).toBeVisible();
  // The first device hears of the second one.
  const note = kim.page.getByRole('region', { name: 'Change to your account' });
  await expect(note).toBeVisible();
  await a11y(kim.page, 'note');
  await note.getByRole('button', { name: 'That was me' }).first().click();
  await expect(note).toHaveCount(0);

  // Right after signing in, the server asks for nothing. Here it does as it would five minutes later.
  let asked = 0;
  await kim.page.route('**/v1/devices/*', (route) => (route.request().method() === 'DELETE' && !asked++ ? route.fulfill({ status: 403, json: { code: 'confirm_needed', message: '' } }) : route.continue()));
  const d = await settings(kim.page, 'Your devices');
  await d.getByRole('button', { name: 'Sign out Computer', exact: true }).click();
  await kim.page.getByRole('dialog', { name: 'Sign out' }).getByRole('button', { name: 'Sign out' }).click();
  const proof = kim.page.getByRole('dialog', { name: 'Confirm that it is you' });
  await expect(proof).toBeVisible();
  await a11y(kim.page, 'proof');
  await proof.getByLabel('Password', { exact: true }).fill('wrong password');
  await proof.getByRole('button', { name: 'Confirm' }).click();
  await expect(proof.getByRole('alert')).not.toBeEmpty();
  await proof.getByLabel('Password', { exact: true }).fill(PASSWORD);
  await proof.getByRole('button', { name: 'Confirm' }).click();
  await expect(proof).toHaveCount(0);
  await expect(second.getByRole('heading', { name: /^Sign in to / })).toBeVisible();
  await second.context().close();
});

/** A very small picture with a place and a device in it. */
function photo(): Buffer {
  const jpeg = Buffer.from('/9j/4AAQSkZJRgABAQEASABIAAD/2wBDAP//////////////////////////////////////////////////////////////////////////////////////wAALCAABAAEBAREA/8QAFAABAAAAAAAAAAAAAAAAAAAACP/EABQQAQAAAAAAAAAAAAAAAAAAAAD/2gAIAQEAAD8AVN//2Q==', 'base64');
  const exif = Buffer.concat([Buffer.from('Exif\0\0II*\0\x08\0\0\0\x01\0\x0f\x01\x02\0\x0c\0\0\0\x1a\0\0\0\0\0\0\0', 'latin1'), Buffer.from('SecretCamera', 'latin1')]);
  const size = Buffer.alloc(2);
  size.writeUInt16BE(exif.length + 2);
  return Buffer.concat([jpeg.subarray(0, 2), Buffer.from([0xff, 0xe1]), size, exif, jpeg.subarray(2)]);
}

test('photos lose place and device, unless the person sends the original', async ({ browser }) => {
  const [ann, bea] = [await person(browser, 'Ann'), await person(browser, 'Bea')];
  await startChat(ann.page, bea.user);
  const add = async (name: string, original: boolean) => {
    await ann.page.locator('input[type=file]').last().setInputFiles({ name, mimeType: 'image/jpeg', buffer: photo() });
    await expect(ann.page.getByText('Place, time and device are removed before sending.')).toBeVisible();
    if (original) await ann.page.getByLabel(/^Send the original of/).check();
    else await a11y(ann.page, 'attachment');
    await ann.page.getByRole('button', { name: 'Send', exact: true }).click();
  };
  await add('clean.jpg', false);
  await expect(ann.page.getByRole('button', { name: /clean\.jpg/ }).first()).toBeVisible();
  await add('full.jpg', true);
  await bea.page.getByRole('navigation', { name: 'Conversations' }).getByRole('button', { name: /^Ann/ }).first().click();
  const saved = async (name: string) => {
    const wait = bea.page.waitForEvent('download');
    await bea.page.getByRole('button', { name: new RegExp(`^Save.*${name}`) }).first().click();
    const stream = await (await wait).createReadStream();
    const parts: Buffer[] = [];
    for await (const p of stream) parts.push(p as Buffer);
    return Buffer.concat(parts).includes('SecretCamera');
  };
  expect(await saved('clean.jpg')).toBe(false);
  expect(await saved('full.jpg')).toBe(true);
});
