import { describe, expect, it } from 'vitest';
import { createInitialPlayer } from '../lib/engine/player';
import { canonicalPlayer, fingerprintStart, fingerprintStep, formatInstruction, pageRange, populationFingerprint, type PopulationSpec } from '../lib/engine/population';
import { populationStatus, markPopulationReady } from '../lib/lab/league-workflow';
import type { LabCtx } from '../lib/lab/workflow';

const spec: PopulationSpec = { shape: { codeLines: 6, constants: 3, variables: 2 }, birth: { constantMin: -5, constantMax: 5, variableMin: -1, variableMax: 1, diversityPasses: 3 }, seed: '0123456789abcdef0123456789abcdef', playerCount: 8 };
describe('original population fingerprint', () => {
  it('is deterministic and reports every Player', async () => {
    const seen: number[] = [];
    const a = await populationFingerprint(spec, (d) => seen.push(d)), b = await populationFingerprint(spec);
    expect(a).toMatch(/^[0-9a-f]{64}$/); expect(a).toBe(b); expect(seen).toEqual([1, 2, 3, 4, 5, 6, 7, 8]);
  });
  it('equals a manual chain (independent of progress chunking)', async () => {
    let h = await fingerprintStart(spec);
    for (let i = 0; i < 8; i++) h = await fingerprintStep(h, i, createInitialPlayer(spec.shape, spec.birth, spec.seed, i));
    expect(h).toBe(await populationFingerprint(spec));
  });
  it('changes when any single value of any Player changes', async () => {
    const base = await populationFingerprint(spec);
    const tweak = (i: number) => { const p = createInitialPlayer(spec.shape, spec.birth, spec.seed, i); if (i === 5) p.mutation.dnaRedistribute[0]! += 0; if (i === 5) { p.dna[0]! += 1; p.dna[1]! -= 1; } return p; };
    expect(await populationFingerprint(spec, undefined, tweak)).not.toBe(base);
    expect(await populationFingerprint({ ...spec, seed: 'f'.repeat(32) })).not.toBe(base);
  });
  it('serializes exact float32 values', () => {
    const p = createInitialPlayer(spec.shape, spec.birth, spec.seed, 0);
    expect(JSON.parse(canonicalPlayer(p))[1]).toEqual(p.racket.constants);
  });
  it('formats Felt instructions and pages ranges', () => {
    expect(formatInstruction(spec.shape, { op: 0, dst: 1, a: 0, b: 99 + 3 + 2 })).toBe('V2 = ADD(B1, Prev)');
    expect(formatInstruction(spec.shape, { op: 7, dst: 0, a: 99, b: 102 })).toBe('V1 = EQ(C1, V1)');
    expect(pageRange(1200, 100, 12)).toEqual([1100, 1200]); expect(pageRange(1200, 100, 99)).toEqual([1100, 1200]); expect(pageRange(5, 100, 1)).toEqual([0, 5]);
  });
});

describe('League population status', () => {
  it('distinguishes legacy, creating and ready', () => {
    expect(populationStatus({ population_required: false })).toBe('legacy-missing');
    expect(populationStatus({ population_required: true })).toBe('creating');
    expect(populationStatus({ population_required: true, population_created_at: 'x' })).toBe('ready');
  });
  const ctxFor = (row: Record<string, unknown>) => {
    row = { engine_version: 'tai-engine-v3', ...row };
    const updates: Record<string, unknown>[] = [];
    const ctx = { ownerId: 'o', now: () => '2026-11-11T00:00:00Z', store: { get: async () => row, update: async (_t: string, _id: string, p: Record<string, unknown>) => { updates.push(p); Object.assign(row, p); }, list: async () => [] } } as unknown as LabCtx;
    return { ctx, updates };
  };
  const id = '11111111-1111-4111-8111-111111111111';
  it('rejects bad versions/fingerprints and recording after start', async () => {
    await expect(markPopulationReady(ctxFor({ id }).ctx, id, 'gen9', 'a'.repeat(64))).rejects.toThrow('Invalid population record');
    await expect(markPopulationReady(ctxFor({ id }).ctx, id, 'gen0-v1', 'nothex')).rejects.toThrow('Invalid population record');
    await expect(markPopulationReady(ctxFor({ id, locked_at: 'x' }).ctx, id, 'gen0-v1', 'a'.repeat(64))).rejects.toThrow('before competition starts');
  });
  it('writes only the population fields, once', async () => {
    const { ctx, updates } = ctxFor({ id, population_required: true });
    await markPopulationReady(ctx, id, 'gen0-v1', 'a'.repeat(64)).catch(() => undefined); // view load may fail on the stub
    expect(updates).toEqual([{ population_created_at: '2026-11-11T00:00:00Z', population_version: 'gen0-v1', population_fingerprint: 'a'.repeat(64) }]);
    await expect(markPopulationReady(ctx, id, 'gen0-v1', 'b'.repeat(64))).rejects.toThrow('different fingerprint');
  });
  it('population version must match the League Engine (v4 -> gen0-v2, v1-v3 -> gen0-v1)', async () => {
    await expect(markPopulationReady(ctxFor({ id, engine_version: 'tai-engine-v4' }).ctx, id, 'gen0-v1', 'a'.repeat(64))).rejects.toThrow('Invalid population record');
    const { ctx, updates } = ctxFor({ id, engine_version: 'tai-engine-v4', population_required: true });
    await markPopulationReady(ctx, id, 'gen0-v2', 'a'.repeat(64)).catch(() => undefined);
    expect(updates[0]?.['population_version']).toBe('gen0-v2');
  });
});
