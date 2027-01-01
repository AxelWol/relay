import { administrator, DEV, entry, pdf, person, startChat, test } from './help';

// Makes the pictures of the documentation: PICTURES=../../docs/images npx playwright test pictures
const dir = process.env['PICTURES'];
test.skip(!dir, 'only on request');
test.use({ trace: 'off' });

test('pictures for the documentation', async ({ browser }) => {
  const [kim, lee] = await Promise.all([person(browser, 'Kim'), person(browser, 'Lee')]);
  const { page } = kim;
  const say = async (p: typeof page, text: string) => {
    await p.getByRole('textbox', { name: /^Message to/ }).fill(text);
    await p.keyboard.press('Enter');
    await p.waitForTimeout(400);
  };
  const channel = async (name: string, topic: string, level: string) => {
    await page.getByRole('button', { name: 'New channel' }).click();
    await page.getByLabel('Name', { exact: true }).fill(name);
    await page.getByLabel('Topic').fill(topic);
    await page.getByRole('radio', { name: new RegExp(`^${level}`) }).check();
    if (level === 'Letter' && dir) await page.waitForTimeout(400);
    if (level === 'Letter' && dir) await page.screenshot({ path: `${dir}/levels.png` });
    await page.getByRole('button', { name: 'Create channel' }).click();
    await page.getByRole('heading', { name }).waitFor();
  };
  await channel(`news-${kim.user.slice(-3)}`, 'What everybody should know', 'Postcard');
  await channel('garden project', 'Planning for spring', 'Letter');
  await startChat(page, lee.user);
  await entry(lee.page, /Kim/).click();
  await say(page, 'Good morning! Did you see the new **plan** for the garden?');
  await say(lee.page, 'Not yet. Can you send it to me?');
  const plan = await page.evaluate(() => {
    const c = Object.assign(document.createElement('canvas'), { width: 1200, height: 800 });
    const g = c.getContext('2d');
    if (!g) return '';
    const rect = (f: string, x: number, y: number, w: number, h: number) => { g.fillStyle = f; g.fillRect(x, y, w, h); };
    rect('#cfe3bf', 0, 0, 1200, 800); rect('#e9dfc8', 0, 370, 1200, 70); rect('#e9dfc8', 560, 0, 70, 800);
    rect('#8c5a3c', 760, 90, 300, 200); rect('#a56c4a', 780, 110, 260, 160);
    for (const [x, y] of [[90, 90], [250, 90], [90, 230], [250, 230]] as const) { rect('#7d5a3a', x, y, 130, 100); for (let i = 0; i < 5; i++) { g.fillStyle = '#4f8a3c'; g.beginPath(); g.arc(x + 20 + i * 23, y + 50, 10, 0, 7); g.fill(); } }
    g.fillStyle = '#8fc4de'; g.beginPath(); g.ellipse(860, 610, 190, 100, 0, 0, 7); g.fill();
    for (const [x, y] of [[120, 600], [260, 680], [400, 560], [450, 710]] as const) { g.fillStyle = '#3f7a3a'; g.beginPath(); g.arc(x, y, 55, 0, 7); g.fill(); }
    g.fillStyle = '#22333b'; g.font = '30px sans-serif'; g.fillText('Shed', 875, 200); g.fillText('Pond', 825, 620); g.fillText('Beds', 200, 70);
    return c.toDataURL('image/png').split(',')[1] ?? '';
  });
  await page.locator('input[type=file]').setInputFiles([
    { name: 'plan.png', mimeType: 'image/png', buffer: Buffer.from(plan, 'base64') },
    { name: 'offer.pdf', mimeType: 'application/pdf', buffer: pdf(['Offer: 12 fruit trees', 'Terms of delivery']) },
  ]);
  await page.getByLabel(/Describe “plan.png”/).fill('Plan of the garden with beds, shed, pond and trees');
  await page.getByRole('textbox', { name: /^Message to/ }).fill('Here it is, with the offer.');
  await page.getByRole('button', { name: 'Send', exact: true }).click();
  await lee.page.getByRole('button', { name: /Open PDF/ }).locator('img').waitFor();
  await say(lee.page, 'Great, the pond is in the right place now.');
  await page.locator('.body').last().getByText('Great').waitFor();
  await page.mouse.move(0, 0);
  await page.waitForTimeout(600);
  await page.screenshot({ path: `${dir}/conversation.png` });
  await page.getByRole('button', { name: /Open picture/ }).click();
  await page.waitForTimeout(600);
  await page.screenshot({ path: `${dir}/preview.png` });
});

test('pictures of the administration', async ({ browser }) => {
  test.skip(!DEV, 'needs the throw-away server');
  const { page } = await administrator(browser);
  await page.getByRole('button', { name: 'Administration' }).click();
  const admin = page.getByRole('dialog', { name: 'Administration' });
  const shot = async (name: string) => { await page.mouse.move(0, 0); await page.waitForTimeout(700); await page.screenshot({ path: `${dir}/${name}.png` }); };
  const area = (name: string) => admin.getByRole('navigation').getByRole('button', { name, exact: true }).click();
  await area('Groups');
  const group = `Nursing ${Date.now().toString(36).slice(-3)}`;
  await admin.getByRole('button', { name: 'New group' }).click();
  await admin.getByLabel('Name of the group').fill(group);
  await admin.getByRole('button', { name: 'Create group' }).click();
  await admin.getByLabel('Name of the group').waitFor({ state: 'detached' });
  await area('Accounts');
  await admin.getByLabel('Find by name').fill('Person 12');
  await page.waitForTimeout(800);
  await admin.getByLabel('Select everybody shown').check();
  await admin.getByLabel(/^Select everybody found/).check();
  await admin.getByLabel('What should happen?').selectOption({ index: 1 });
  await admin.getByText(/accounts selected/).scrollIntoViewIfNeeded();
  await shot('accounts');
  await area('Server settings');
  await shot('settings');
});
