// Builds the encryption core (crates/relay-wasm) and its TypeScript types into src/wasm.
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import path from 'node:path';

const web = path.dirname(path.dirname(fileURLToPath(import.meta.url)));
const root = path.resolve(web, '../..');
const target = path.resolve(root, process.env.CARGO_TARGET_DIR ?? 'target');
const run = (cmd, args) => execFileSync(cmd, args, { cwd: root, stdio: 'inherit' });

run('cargo', ['build', '-p', 'relay-wasm', '--locked', '--target', 'wasm32-unknown-unknown', '--profile', 'wasm-release']);
run('wasm-bindgen', ['--target', 'web', '--out-dir', path.join(web, 'src/wasm'), '--out-name', 'relay', path.join(target, 'wasm32-unknown-unknown/wasm-release/relay_wasm.wasm')]);

// Pages of PDF files, for the worker that both clients use.
run('cargo', ['build', '-p', 'relay-pdf', '--locked', '--target', 'wasm32-unknown-unknown', '--profile', 'wasm-release']);
run('wasm-bindgen', ['--target', 'web', '--no-typescript', '--out-dir', path.join(web, 'public/pdf'), '--out-name', 'relay_pdf', path.join(target, 'wasm32-unknown-unknown/wasm-release/relay_pdf.wasm')]);
