import { execFile } from 'node:child_process';
import { promisify } from 'node:util';
import { expect, test } from '@playwright/test';

test.skip(!process.env['RELAY_DEV_DIR'] || process.env['RELAY_CLIENT'] === 'rust', 'needs the throw-away server, and no browser');

test('the small client in the API documentation works', async () => {
  const { stdout } = await promisify(execFile)(process.execPath, ['../../docs/examples/first-client.mjs', process.env['RELAY_API'] ?? 'http://127.0.0.1:8080']);
  expect(stdout).toContain('Everything arrived.');
});
