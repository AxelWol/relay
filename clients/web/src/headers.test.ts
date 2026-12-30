import { readFileSync } from 'node:fs';
import { expect, test } from 'vitest';
import headers from '../security-headers.json';

test('the container sends the same security headers as the preview that is tested', () => {
  const caddy = readFileSync('../../deploy/Caddyfile', 'utf8');
  for (const [name, value] of Object.entries(headers)) expect(caddy).toContain(`${name} "${value}"\n`);
});
