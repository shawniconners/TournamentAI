// @vitest-environment node
import { describe, expect, it } from 'vitest';
import { allocate, bandAt, buildInitializationProfile, assertInitializationProfile, ceilingExponent, profileFromSources, CONSTANT_WEIGHTS, VARIABLE_WEIGHTS, MIN_EXPONENT, type InitializationProfile } from '../lib/engine/initialization';
import { createInitialPlayer, type BirthSpec } from '../lib/engine/player';
import { reproducePlayer, REPRODUCTION_VERSION, REPRODUCTION_VERSION_V1 } from '../lib/engine/reproduction';
import { populationFingerprint, populationVersionFor } from '../lib/engine/population';
import { FLOAT32_MAX, feltNum } from '../lib/racket/felt';
import { birthFor, G4_SEED, G4_SHAPE } from './runner-v4-golden';
import type { PracticeProfileV1 } from '../lib/ballhopper/practice-profile';

const range = (bs: InitializationProfile['variables']) => bs.map((b) => [b.start + 1, b.end, b.min, b.max]);
const prof = (p95: number) => ({ profileVersion: 1, scope: 'practice', scale: { valueP95Absolute: p95 } }) as unknown as PracticeProfileV1;

describe('multi-scale-v1 profile', () => {
  const p = profileFromSources([{ hopperId: 'h', valueP95Absolute: 5_700_000 }], { constants: 100, variables: 100 });
  it('5.7M Practice p95 -> ceiling 10M and the exact default Variable groups', () => {
    expect([p.combinedPracticeP95Absolute, p.ceilingExponent, p.workingCeiling]).toEqual([5_700_000, 7, 10_000_000]);
    expect(range(p.variables)).toEqual([[1, 20, -10, 10], [21, 40, -100, 100], [41, 55, -1e3, 1e3], [56, 70, -1e4, 1e4], [71, 85, -1e5, 1e5], [86, 95, -1e6, 1e6], [96, 100, -1e7, 1e7]]);
  });
  it('exact default Constant groups', () => {
    expect(range(p.constants)).toEqual([[1, 15, -0.01, 0.01], [16, 30, -0.1, 0.1], [31, 45, -1, 1], [46, 60, -10, 10], [61, 70, -100, 100], [71, 80, -1e3, 1e3], [81, 88, -1e4, 1e4], [89, 93, -1e5, 1e5], [94, 97, -1e6, 1e6], [98, 100, -1e7, 1e7]]);
  });
  it('multiple Hoppers combine by max; selection order is irrelevant', () => {
    const a = { id: 'a', practiceProfile: prof(12) }, b = { id: 'b', practiceProfile: prof(5_700_000) }, shape = { constants: 100, variables: 100 };
    expect(buildInitializationProfile([a, b], shape)).toEqual(buildInitializationProfile([b, a], shape));
    expect(buildInitializationProfile([a, b], shape).workingCeiling).toBe(1e7);
  });
  it('missing Practice profile blocks creation (no fallback)', () => {
    expect(() => buildInitializationProfile([{ id: 'a', name: 'Old', practiceProfile: null }], { constants: 2, variables: 2 })).toThrow(/“Old” has no Practice profile/);
  });
  it('zero Practice values -> exponent 0, ceiling 1', () => {
    const z = profileFromSources([{ hopperId: 'h', valueP95Absolute: 0 }], { constants: 10, variables: 7 });
    expect([z.ceilingExponent, z.workingCeiling, z.variables[0]!.max, z.constants[0]!.max]).toEqual([0, 1, 1e-6, 1e-9]);
  });
  it('exact decimal boundaries and float32 edges', () => {
    expect([ceilingExponent(1000), ceilingExponent(1000.0001), ceilingExponent(1e-3), ceilingExponent(1e-40)]).toEqual([3, 4, -3, MIN_EXPONENT]);
    const top = profileFromSources([{ hopperId: 'h', valueP95Absolute: FLOAT32_MAX }], { constants: 100, variables: 100 });
    expect([top.ceilingExponent, top.workingCeiling, top.variables.at(-1)!.max, top.variables.at(-2)!.max]).toEqual([39, FLOAT32_MAX, FLOAT32_MAX, 1e38]);
    const low = profileFromSources([{ hopperId: 'h', valueP95Absolute: 1e-37 }], { constants: 100, variables: 100 });
    expect(low.variables).toEqual([{ start: 0, end: 100, count: 100, exponent: -37, min: -1e-37, max: 1e-37 }]);
    for (const b of [...top.variables, ...top.constants, ...low.variables, ...low.constants]) expect([feltNum(b.min), feltNum(b.max)].every((x) => Number.isFinite(x) && x !== 0)).toBe(true);
  });
  it('arbitrary counts: contiguous exact coverage, every band >=1 slot when count >= bands, even subset below', () => {
    for (const w of [VARIABLE_WEIGHTS, CONSTANT_WEIGHTS]) for (let n = 1; n <= 300; n++) {
      const c = allocate(n, w);
      expect(c.reduce((a, b) => a + b, 0)).toBe(n);
      if (n >= w.length) expect(c.every((x) => x >= 1)).toBe(true); else expect(c.filter((x) => x === 1)).toHaveLength(n);
      const s = profileFromSources([{ hopperId: 'h', valueP95Absolute: 37 }], { constants: n, variables: n });
      for (const bs of [s.constants, s.variables]) { let at = 0; for (const b of bs) { expect(b.start).toBe(at); expect(b.end - b.start).toBe(b.count); at = b.end; } expect(at).toBe(n); }
    }
    expect(allocate(1, VARIABLE_WEIGHTS)).toEqual([0, 0, 0, 0, 0, 0, 1]);
    expect(allocate(3, VARIABLE_WEIGHTS)).toEqual([1, 0, 0, 1, 0, 0, 1]);
  });
  it('stored profile must equal an exact rebuild (tampering rejected)', () => {
    const s = profileFromSources([{ hopperId: 'h', valueP95Absolute: 37 }], { constants: 5, variables: 5 });
    expect(assertInitializationProfile(structuredClone(s), { constants: 5, variables: 5 })).toEqual(s);
    const bad = structuredClone(s); bad.variables[0]!.max = 99;
    expect(() => assertInitializationProfile(bad, { constants: 5, variables: 5 })).toThrow();
    expect(() => assertInitializationProfile(s, { constants: 6, variables: 5 })).toThrow();
  });
});

describe('gen0-v2 / tai-reproduction-v2 position bands', () => {
  const birth = birthFor(), init = birth.initialization!;
  const within = (bs: InitializationProfile['variables'], xs: number[]) => xs.every((x, i) => { const b = bandAt(bs, i); return x >= feltNum(b.min) && x <= feltNum(b.max); });
  it('every Generation 0 value lies in its position band; same seed/profile -> same Players', () => {
    for (let i = 0; i < 20; i++) {
      const p = createInitialPlayer(G4_SHAPE, birth, G4_SEED, i);
      expect(within(init.constants, p.racket.constants) && within(init.variables, p.racket.variables)).toBe(true);
      expect(createInitialPlayer(G4_SHAPE, birth, G4_SEED, i)).toEqual(p);
    }
    expect(populationVersionFor(birth)).toBe('gen0-v2');
  });
  it('REPLACE samples the DESTINATION position band, not a global range', () => {
    const L = G4_SHAPE.codeLines, C = G4_SHAPE.constants, N = L + C + G4_SHAPE.variables, BIG = Math.fround(1e30);
    const one = (at: number) => Array.from({ length: N }, (_, i) => (i === at ? N : 0));
    for (const target of [L + C + 0, L + C + 8, L + 0, L + C - 1]) {
      const force = (p: ReturnType<typeof createInitialPlayer>) => ({ ...p, racket: { ...p.racket, constants: p.racket.constants.map(() => BIG), variables: p.racket.variables.map(() => BIG) }, mutation: { racketSwap: one(0), racketReplace: one(target), dnaRedistribute: one(0) } });
      const a = force(createInitialPlayer(G4_SHAPE, birth, G4_SEED, 0)), b = force(createInitialPlayer(G4_SHAPE, birth, G4_SEED, 1));
      const isVar = target >= L + C, off = isVar ? target - L - C : target - L, band = bandAt(isVar ? init.variables : init.constants, off);
      const c = reproducePlayer(a, b, G4_SHAPE, birth, `replace/${target}`, REPRODUCTION_VERSION);
      const xs = isVar ? c.racket.variables : c.racket.constants, x = xs[off]!;
      expect(x).not.toBe(BIG); expect(x >= feltNum(band.min) && x <= feltNum(band.max)).toBe(true);
      // Inherited out-of-band values elsewhere stay: bands are generators, never clamps.
      expect(xs.filter((v, i) => i !== off && v !== BIG)).toEqual([]);
    }
  });
  it('versions cannot be mixed: v2 requires a profile, v1 refuses one', () => {
    const legacy: BirthSpec = { constantMin: -1, constantMax: 1, variableMin: -1, variableMax: 1, diversityPasses: 0 };
    const p = createInitialPlayer(G4_SHAPE, legacy, G4_SEED, 0);
    expect(() => reproducePlayer(p, p, G4_SHAPE, legacy, 'k', REPRODUCTION_VERSION)).toThrow(/requires a multi-scale/);
    expect(() => reproducePlayer(p, p, G4_SHAPE, birth, 'k', REPRODUCTION_VERSION_V1)).toThrow(/requires tai-reproduction-v2/);
    expect(populationVersionFor(legacy)).toBe('gen0-v1');
  });
  it('legacy (v1-v3) global-range birth is unchanged by the v4 code path', async () => {
    const legacy: BirthSpec = { constantMin: -50, constantMax: 50, variableMin: -50, variableMax: 50, diversityPasses: 3 };
    const p = createInitialPlayer(G4_SHAPE, legacy, G4_SEED, 0);
    expect([...p.racket.constants, ...p.racket.variables].every((x) => x >= -50 && x <= 50)).toBe(true);
    expect(await populationFingerprint({ shape: G4_SHAPE, birth: legacy, seed: G4_SEED, playerCount: 2 })).not.toBe(await populationFingerprint({ shape: G4_SHAPE, birth, seed: G4_SEED, playerCount: 2 }));
  });
});
