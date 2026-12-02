// @vitest-environment node
import { it, expect } from 'vitest';
import { readFileSync } from 'node:fs';
import golden from './fixtures/runner-v7-golden.json';
import { goldenJson } from './runner-v7-golden';
it('Engine v7 regenerates its new normative fixture byte-for-byte', async () => {
  expect(await goldenJson()).toBe(readFileSync('src/test/fixtures/runner-v7-golden.json', 'utf8'));
}, 120000);
it('pins v7 versions, two-set victory, 33–33 real-point coin boundary and deterministic replay', () => {
  expect(golden.versions.engine).toBe('tai-engine-v7'); expect(golden.versions.tournament).toBe('tai-tennis-v8');
  expect(golden.scoring).toEqual({ gameDeuceCap: 33, tiebreakCap: 33, setsToWin: 2 });
  expect(golden.tiebreakDeadlock.match.coinAfterPoints).toEqual(golden.tiebreakDeadlock.match.setScores.map((_, i) => (i + 1) * 114));
  expect(Math.max(...golden.tiebreakDeadlock.match.sets)).toBe(2);
  expect(golden.resume.identical).toBe(true); expect(golden.resume.championIdentical).toBe(true);
  expect(golden.resume.resultHash).toBe(golden.resume.resumedHash);
  expect(golden.exhibition.championUnchanged).toBe(true);
});