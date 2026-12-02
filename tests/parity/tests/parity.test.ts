import { it, expect } from 'vitest';
import fs from 'node:fs';
import path from 'node:path';
import { cases, fixtureDirectory, generateMicro, generateNumeric, generateFeltShots, serialize, sha256, sourceIdentity, workspace } from '../src/fixtures';

for (const item of cases) {
  it(`${item.name}: regenerates all cycles byte-for-byte with unchanged reference code`, async () => {
    const actual = await generateMicro(item.cycles, item.diversity);
    expect(serialize(actual)).toBe(fs.readFileSync(path.join(fixtureDirectory, item.name), 'utf8'));
    expect(actual.result.matches).toBe(2 * item.cycles + 1);
    expect(actual.result.championFingerprint).toBe(actual.champion.fingerprint);
    expect(actual.result.provenanceFingerprint).toBe(sha256(actual.canonicalProvenance));
    for (const cycle of actual.cycles) {
      expect(cycle.nextField).toHaveLength(2);
      expect(cycle.nextField[0].identity).toBe(cycle.practiceWinner);
      expect(cycle.nextField[1].identity).toBe(cycle.qualifierWinner);
      for (const player of [...cycle.nextField, cycle.reproduction.inherited, cycle.reproduction.child]) {
        expect(player.dnaMass).toBe(16);
        expect(Object.values(player.mutationMass)).toEqual([16, 16, 16]);
      }
    }
  });
}
it('numeric, RNG, persistent-state and failed-execution vectors regenerate exactly', () => {
  const vectors = generateNumeric();
  expect(serialize(vectors)).toBe(fs.readFileSync(path.join(fixtureDirectory, 'numeric-v1.json'), 'utf8'));
  expect(vectors.failedPoint.after).toEqual(vectors.failedPoint.before);
  expect(vectors.failedPoint.result.reason).toBe('runtime-error');
  expect(vectors.persistentPoints.points[0].after.map(r => r.variables)).toEqual([[1], [1]]);
  expect(vectors.persistentPoints.points[1].after.map(r => r.variables)).toEqual([[2], [2]]);
});
it('network access is denied instead of silently using a live service', async () => {
  await expect(async () => fetch('https://example.invalid/never-contacted')).rejects.toThrow('forbids network access');
});
it('Felt shots freeze ordered writes, address resolution, PreviousShot and f64 accumulation', () => {
  const vectors = generateFeltShots();
  expect(serialize(vectors)).toBe(fs.readFileSync(path.join(fixtureDirectory, 'felt-shot-v1.json'), 'utf8'));
  expect(vectors.orderedInstructionShot.output.variables).toEqual([19, 7.5]);
  expect(vectors.orderedInstructionShot.output.shot).toBe(13.25);
  expect(vectors.orderedDoubleAccumulatorAverages[0].shotBits32).toBe('7f7fffff');
});
it('fixture manifest pins source identity, generator, npm lockfile and every fixture hash', () => {
  const manifest = JSON.parse(fs.readFileSync(path.join(fixtureDirectory, 'manifest.json'), 'utf8'));
  expect(manifest.sourceIdentity).toEqual(sourceIdentity);
  expect(manifest.sourceIdentity.verifiedSourceCommit).toBeNull();
  expect(manifest.generatorSha256).toBe(sha256(fs.readFileSync(path.join(workspace, manifest.generator), 'utf8')));
  expect(manifest.harnessLockSha256).toBe(sha256(fs.readFileSync(path.join(workspace, 'tests/parity/package-lock.json'), 'utf8')));
  expect(manifest.files).toHaveLength(5);
  for (const file of manifest.files) {
    const body = fs.readFileSync(path.join(fixtureDirectory, file.name), 'utf8');
    expect(Buffer.byteLength(body)).toBe(file.bytes);
    expect(sha256(body)).toBe(file.sha256);
  }
});
