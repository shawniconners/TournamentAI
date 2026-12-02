import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { fileURLToPath } from 'node:url';
import { spawnSync } from 'node:child_process';

const here = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const workspace = path.resolve(here, '../..');
const reference = path.join(workspace, 'reference/lovable-v7');
const manifest = JSON.parse(fs.readFileSync(path.join(workspace, 'reference/lovable-v7-import-manifest.json'), 'utf8'));
function verify() {
  for (const file of manifest.included) {
    const hash = crypto.createHash('sha256').update(fs.readFileSync(path.join(reference, file.path))).digest('hex');
    if (hash !== file.sha256) throw new Error(`Reference changed: ${file.path}`);
  }
}
verify();
const mode = process.argv[2];
if (!['test', 'generate'].includes(mode)) throw new Error('Expected test or generate');
fs.mkdirSync(path.join(here, 'reports'), { recursive: true });
const env = Object.fromEntries(Object.entries(process.env).filter(([key]) => !/SUPABASE|BALLHOPPER|LAB_OWNER|DATABASE_URL|API_KEY|API_TOKEN|SERVICE_ROLE|CAPABILITY_URL|STAGE_URL/i.test(key)));
env.TAI_GENERATE_SYNTHETIC = mode === 'generate' ? '1' : '0';
const result = spawnSync(process.execPath, [path.join(here, 'node_modules/vitest/vitest.mjs'), 'run', '--config', path.join(here, 'vitest.config.ts')], { cwd: reference, env, stdio: 'inherit' });
verify();
if (result.error) throw result.error;
process.exitCode = result.status ?? 1;
