// Lists everything from others that is in the programs, as CycloneDX: node .github/scripts/parts.mjs VERSION > parts.cdx.json
// Made from the two lock files, so it also says which exact files were used.
import { readFileSync } from 'node:fs';

const components = [];
const lock = readFileSync('Cargo.lock', 'utf8');
for (const block of lock.split('[[package]]').slice(1)) {
  const of = (k) => new RegExp(`^${k} = "(.*)"$`, 'm').exec(block)?.[1];
  const [name, version, source, checksum] = ['name', 'version', 'source', 'checksum'].map(of);
  // Without a source it is part of Relay itself.
  if (!source) continue;
  const purl = `pkg:cargo/${name}@${version}`;
  components.push({ type: 'library', 'bom-ref': purl, name, version, purl, ...(checksum && { hashes: [{ alg: 'SHA-256', content: checksum }] }) });
}
const { packages } = JSON.parse(readFileSync('clients/web/package-lock.json', 'utf8'));
for (const [place, p] of Object.entries(packages)) {
  // Tools for building are not in the result.
  if (!place || p.dev || p.link) continue;
  const name = place.slice(place.lastIndexOf('node_modules/') + 13);
  const purl = `pkg:npm/${name.replace('@', '%40')}@${p.version}`;
  const [alg, sum] = p.integrity?.split('-') ?? [];
  components.push({ type: 'library', 'bom-ref': purl, name, version: p.version, purl,
    ...(alg === 'sha512' && { hashes: [{ alg: 'SHA-512', content: Buffer.from(sum, 'base64').toString('hex') }] }),
    ...(p.license && { licenses: [/ (OR|AND|WITH) /.test(p.license) ? { expression: p.license } : { license: { name: p.license } }] }) });
}
const seen = new Set();
const all = components.filter((c) => !seen.has(c.purl) && seen.add(c.purl)).sort((a, b) => (a.purl < b.purl ? -1 : 1));
if (all.length < 100) throw new Error('the lock files look different from what this program expects');
console.log(JSON.stringify({ bomFormat: 'CycloneDX', specVersion: '1.6', version: 1, metadata: { component: { type: 'application', name: 'relay', version: process.argv[2] ?? 'unknown' } }, components: all }, null, 1));
