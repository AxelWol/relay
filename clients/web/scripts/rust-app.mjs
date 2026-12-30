// Builds the Rust client (crates/relay-app) for browsers and puts it next to the React client,
// under /app-rs/. Run it after `npm run build`.
import { execFileSync } from 'node:child_process';
import { cpSync, rmSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import path from 'node:path';

const web = path.dirname(path.dirname(fileURLToPath(import.meta.url)));
const root = path.resolve(web, '../..');
const target = path.resolve(root, process.env.CARGO_TARGET_DIR ?? 'target');
const out = path.join(target, 'dx/relay-app/release/web/public');
// Old files have other names, so without this they would be shipped as well.
rmSync(out, { recursive: true, force: true });
execFileSync('dx', ['build', '--web', '--release', '-p', 'relay-app', '--debug-symbols', 'false'], { cwd: root, stdio: 'inherit' });
rmSync(path.join(web, 'dist/app-rs'), { recursive: true, force: true });
cpSync(out, path.join(web, 'dist/app-rs'), { recursive: true });
