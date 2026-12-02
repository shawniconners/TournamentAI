import { it, expect } from 'vitest';
import fs from 'node:fs';
import path from 'node:path';
import { cases, fixtureDirectory, generateMicro, generateNumeric, generateFeltShots, serialize, sha256, sourceIdentity, workspace } from '../src/fixtures';

it('creates new synthetic fixtures or verifies existing bytes; never overwrites changed expectations', async () => {
  fs.mkdirSync(fixtureDirectory, { recursive: true });
  const fixtures = await Promise.all(cases.map(async item => ({ name: item.name, body: serialize(await generateMicro(item.cycles, item.diversity)) })));
  fixtures.push({ name: 'numeric-v1.json', body: serialize(generateNumeric()) });
  fixtures.push({ name: 'felt-shot-v1.json', body: serialize(generateFeltShots()) });
  const manifest = {
    schema: 'tournamentai-synthetic-fixture-manifest-v1', sourceIdentity,
    generator: 'tests/parity/src/fixtures.ts',
    generatorSha256: sha256(fs.readFileSync(path.join(workspace, 'tests/parity/src/fixtures.ts'), 'utf8')),
    harnessLockSha256: sha256(fs.readFileSync(path.join(workspace, 'tests/parity/package-lock.json'), 'utf8')),
    files: fixtures.map(file => ({ name: file.name, bytes: Buffer.byteLength(file.body), sha256: sha256(file.body) })),
  };
  fixtures.push({ name: 'manifest.json', body: serialize(manifest) });
  for (const file of fixtures) {
    const target = path.join(fixtureDirectory, file.name);
    if (fs.existsSync(target)) expect(file.body, file.name).toBe(fs.readFileSync(target, 'utf8'));
    else fs.writeFileSync(target, file.body, { flag: 'wx' });
  }
});
