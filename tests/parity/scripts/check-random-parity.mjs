// Executes both native build profiles, each against the unchanged JS oracle,
// then directly checks that their exact result transcript identities agree.
import fs from 'node:fs';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../../..');
const profiles = [];
for (const profile of ['debug', 'release']) {
  const args = ['test', '--manifest-path', 'crates/random-v1/Cargo.toml', ...(profile === 'release' ? ['--release'] : []), '--test', 'parity', '--', '--nocapture'];
  const run = spawnSync('cargo', args, { cwd: root, encoding: 'utf8', maxBuffer: 16 * 1024 * 1024 });
  if (run.stdout) process.stdout.write(run.stdout);
  if (run.error) throw run.error;
  if (run.status !== 0) { if (run.stderr) process.stderr.write(run.stderr); throw new Error(`${profile} parity failed`); }
  const match = /Exact JS\/Rust randomness parity: (\d+) scenarios, (\d+) mixed actions, (\d+) rejection draws; transcript SHA-256 ([a-f0-9]{64})/.exec(run.stdout);
  if (!match) throw new Error(`Missing ${profile} parity evidence`);
  profiles.push({ profile, scenarios: Number(match[1]), actions: Number(match[2]), rejectionDraws: Number(match[3]), transcriptSha256: match[4] });
}
const comparable = profiles.map(({ profile, ...result }) => JSON.stringify(result));
if (comparable[0] !== comparable[1]) throw new Error('Debug/release parity evidence differs');
const result = { identical: true, profiles };
const target = path.join(root, 'crates/random-v1/target/parity-last-run.json');
fs.mkdirSync(path.dirname(target), { recursive: true });
fs.writeFileSync(target, JSON.stringify(result, null, 2) + '\n');
console.log(`Debug/release exact transcript confirmed: ${profiles[0].transcriptSha256}`);
