// Create the new RNG vector file once, or verify identical regeneration. Never
// changes existing scientific fixtures or overwrites a changed expectation.
import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const scripts = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(scripts, '../../..');
const target = path.join(root, 'crates/random-v1/tests/data/reference-vectors.json');
const output = execFileSync(process.execPath, [path.join(scripts, 'random-oracle.mjs'), '--vectors'], { maxBuffer: 4 * 1024 * 1024 });
if (fs.existsSync(target)) {
  if (!fs.readFileSync(target).equals(output)) throw new Error('Random vectors changed. Refusing to overwrite scientific expectations.');
} else {
  fs.mkdirSync(path.dirname(target), { recursive: true });
  fs.writeFileSync(target, output, { flag: 'wx' });
}
console.log(`Verified ${JSON.parse(output).vectors.length} JS-generated vectors; SHA-256 ${crypto.createHash('sha256').update(output).digest('hex')}`);
