import { AxeBuilder } from '@axe-core/playwright';
import { type Browser, expect, type Page } from '@playwright/test';

/** The same tests check both clients: `RELAY_CLIENT=rust` for the one written in Rust. */
export const START = process.env['RELAY_CLIENT'] === 'rust' ? '/app-rs/' : '/';
export const PASSWORD = 'korrekt pferd batterie';
let n = 0;
export const unique = (name: string) => `${name}${Date.now().toString(36)}${process.pid.toString(36)}${n++}`;

/** Every error on the page counts, also anything the security headers block. */
export function strict(page: Page) {
  const problems: string[] = [];
  page.on('console', (m) => { if (m.type() === 'error' && !/status of (4\d\d|5\d\d)|ERR_INTERNET_DISCONNECTED|Failed to fetch/.test(m.text())) problems.push(m.text()); });
  page.on('pageerror', (e) => problems.push(String(e)));
  return () => expect(problems).toEqual([]);
}
export async function register(page: Page, user: string, name: string): Promise<string> {
  await page.goto(START);
  await page.getByRole('button', { name: 'Create account' }).click();
  await page.getByLabel('Your name').fill(name);
  await page.getByLabel('User name').fill(user);
  await page.getByLabel('Password', { exact: true }).fill(PASSWORD);
  await page.getByRole('button', { name: 'Create account' }).click();
  const code = (await page.getByTestId('recovery-code').textContent()) ?? '';
  await page.getByLabel('I wrote the code down').check();
  await page.getByRole('button', { name: 'Start chatting' }).click();
  await expect(page.getByRole('navigation', { name: 'Conversations' })).toBeVisible();
  return code;
}
export async function person(browser: Browser, name: string) {
  const context = await browser.newContext();
  const page = await context.newPage();
  const check = strict(page);
  const user = unique(name.toLowerCase());
  const code = await register(page, user, name);
  return { page, context, user, code, check };
}
export async function write(page: Page, text: string, shown = text) {
  await page.getByRole('textbox', { name: /^Message to/ }).fill(text);
  await page.keyboard.press('Enter');
  await expect(page.locator('li[id^="m-"] .body').last()).toContainText(shown);
}
export async function startChat(page: Page, user: string) {
  await page.getByRole('button', { name: 'New message' }).click();
  await page.getByLabel('Who do you want to write to?').fill(user);
  await page.getByRole('dialog').getByRole('listitem').getByRole('button').first().click();
  await page.getByRole('button', { name: 'Start conversation' }).click();
  await expect(page.getByRole('textbox', { name: /^Message to/ })).toBeVisible();
}
export async function a11y(page: Page, what: string) {
  await page.waitForTimeout(250); // opening animation of dialogs
  const r = await new AxeBuilder({ page }).withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa', 'best-practice']).analyze();
  expect(r.violations.map((v) => `${what}: ${v.id} ${v.nodes.map((x) => x.target.join(' ')).join(' | ')}`)).toEqual([]);
}
