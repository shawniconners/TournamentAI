// @vitest-environment node
import { describe, it, expect, vi } from 'vitest';
import { MicroEngine } from '../lib/micro-league/engine';
import { MICRO_VERSION, microConfigSchema, type MicroInput } from '../lib/micro-league/config';
import { profileFromSources } from '../lib/engine/initialization';
import { createInitialPlayer } from '../lib/engine/player';
import { reproducePlayer, REPRODUCTION_VERSION } from '../lib/engine/reproduction';
import { realMatchRunner } from '../lib/tournament/placement';
import { canonicalPlayer } from '../lib/engine/population';
import { prepareStageFiles, fileSha256 } from '../lib/lab/stage-files';
import { prepareMicro } from '../lib/lab/micro-preparation';
import { playPoint } from '../lib/tournament/tennis';
import { createMicroDiagnostics } from '../lib/micro-league/diagnostics';

const hopperId = '11111111-1111-4111-8111-111111111111';
function fixture(cycles = 3): MicroInput {
  const shape = { codeLines: 8, constants: 4, variables: 4 }, profile = profileFromSources([{ hopperId, valueP95Absolute: 10 }], shape);
  return { version: MICRO_VERSION, config: { hopperId, shape, cycles, seed: '0123456789abcdef0123456789abcdef', diversityPasses: 0 },
    birth: { constantMin: -10, constantMax: 10, variableMin: -10, variableMax: 10, diversityPasses: 0, initialization: profile },
    source: { hopperId, name: 'Fixture only', sourceSha256: 'a'.repeat(64), practiceSha256: 'b'.repeat(64), championshipSha256: 'c'.repeat(64) },
    practice: { id: hopperId, balls: [{ id: 'p', stage: 'practice', values: Array(100).fill(2) }] },
    championship: { id: hopperId, balls: [{ id: 'c', stage: 'championship', values: Array(100).fill(17) }] } };
}
async function run(input = fixture()) { const e = new MicroEngine(input); while (e.completed < input.config.cycles) e.cycle(); return e.finish(() => 0); }
describe('micro-league-v2 science and bounded state', () => {
  it('explicit historical Micro v1 retains old best-of-five rules, key and provenance', async () => {
    const input = { ...fixture(1), version: 'micro-league-v1' as const };
    const { config, birth } = input;
    const players = [0, 1].map(i => createInitialPlayer(config.shape, birth, config.seed, i));
    const base = { seed: config.seed, shape: config.shape, birth, playerCount: 2, hoppers: [input.practice], stage: 'practice' as const };
    const m = realMatchRunner(base, players, 'tai-tennis-v7')('practice-main/1/round/1/bucket/1-2/pair/0', [0, 1]);
    const winner = players[m.winner], loser = players[m.loser];
    if (!winner || !loser) throw new Error('Missing historical parents');
    const key = `${config.seed}|micro-league-v1|parents/original/${m.winner}-original/${m.loser}|practice-main/1/reproduction/pair/0/child/0`;
    const child = reproducePlayer(winner, loser, config.shape, birth, key, REPRODUCTION_VERSION);
    const q = realMatchRunner(base, [loser, child], 'tai-tennis-v7')('practice-qualifier/1/round/1/bucket/1-2/pair/0', [0, 1]);
    const field = [winner, q.winner === 0 ? loser : child];
    const c = realMatchRunner({ ...base, stage: 'championship', hoppers: [input.championship] }, field, 'tai-tennis-v7')('championship/1/round/1/bucket/1-2/pair/0', [0, 1]);
    const result = await run(input);
    expect(result.version).toBe('micro-league-v1'); expect(result.champion).toEqual(field[c.winner]);
    expect(result.championship.sets).toEqual(c.sets); expect(Math.max(...c.sets)).toBe(3);
    expect(result).toEqual(await run(structuredClone(input)));
    expect(result.provenanceFingerprint).not.toBe((await run(fixture(1))).provenanceFingerprint);
  });
  it('diagnostics enabled/disabled produce identical Champion, provenance and all scientific results', async () => {
    async function measured(enabled: boolean) {
      let now = 0;
      const input = fixture(5), d = createMicroDiagnostics(enabled, () => ++now);
      const engine = new MicroEngine(input, () => {}, d); d?.beginPractice();
      while (engine.completed < input.config.cycles) engine.cycle();
      const result = await engine.finish(() => 0); d?.finish();
      return { result, diagnostics: d?.snapshot() };
    }
    const enabled = await measured(true), disabled = await measured(false);
    expect(enabled.result).toEqual(disabled.result);
    expect(enabled.diagnostics?.partial?.lastCycle).toBe(5);
    expect(enabled.diagnostics?.partial?.matches).toBe(10); // excludes final Championship
    expect(enabled.diagnostics?.partial?.avgSetsPerMatch).toBeGreaterThanOrEqual(2);
    expect(disabled.diagnostics).toBeUndefined();
    expect(enabled.result).not.toHaveProperty('diagnostics');
  });
  it('accepts exactly 1..1,000,000 integer cycles, never fractional/unsafe counts', () => {
    const c = fixture().config;
    expect(microConfigSchema.parse({ ...c, cycles: 1000000 }).cycles).toBe(1000000);
    for (const cycles of [0, 1000001, 1.1, Infinity, Number.MAX_SAFE_INTEGER]) expect(() => microConfigSchema.parse({ ...c, cycles })).toThrow();
  });
  it('matches the existing v7/v8 match outputs and post-shot state; protects winner, qualifies loser+child', async () => {
    const input = fixture(1), { config, birth } = input;
    const players = [0, 1].map(i => createInitialPlayer(config.shape, birth, config.seed, i));
    const base = { seed: config.seed, shape: config.shape, birth, playerCount: 2, hoppers: [input.practice], stage: 'practice' as const };
    const m = realMatchRunner(base, players, 'tai-tennis-v8')('practice-main/1/round/1/bucket/1-2/pair/0', [0, 1]);
    const winner = players[m.winner], loser = players[m.loser]; if (!winner || !loser) throw new Error('Missing reference Player');
    const key = `${config.seed}|micro-league-v2|parents/original/${m.winner}-original/${m.loser}|practice-main/1/reproduction/pair/0/child/0`;
    const child = reproducePlayer(winner, loser, config.shape, birth, key, REPRODUCTION_VERSION);
    const q = realMatchRunner(base, [loser, child], 'tai-tennis-v8')('practice-qualifier/1/round/1/bucket/1-2/pair/0', [0, 1]);
    const next = [winner, q.winner === 0 ? loser : child];
    const c = realMatchRunner({ ...base, stage: 'championship', hoppers: [input.championship] }, next, 'tai-tennis-v8')('championship/1/round/1/bucket/1-2/pair/0', [0, 1]);
    const result = await run(input), champion = next[c.winner]; if (!champion) throw new Error('Missing Champion');
    expect(result.championship).toEqual({ sets: c.sets, setScores: c.setScores });
    expect(result.champion).toEqual(champion);
    expect(result.championFingerprint).toBe(await fileSha256(canonicalPlayer(champion)));
    expect(result.points).toBe(m.stats.totalPoints + q.stats.totalPoints + c.stats.totalPoints);
    expect(result.matches).toBe(3);
    expect(Math.max(...result.championship.sets)).toBe(2);
  });
  it('reproduces the same seed Champion and provenance without changing source snapshots', async () => {
    const input = fixture(), before = structuredClone(input);
    expect(await run(input)).toEqual(await run(structuredClone(input)));
    expect(input).toEqual(before);
    const r = await run(input); expect(r.matches).toBe(2 * input.config.cycles + 1);
  });
  it('commits full rally Variables immediately across points, without changing Constants', () => {
    const racket = () => ({ instructions: [{ op: 0, dst: 0, a: 100, b: 99 }], constants: [1], variables: [0] });
    const a = racket(), b = racket(), balls = Array(100).fill(0); balls[99] = 10;
    const first = playPoint([a,b], { codeLines: 1, constants: 1, variables: 1 }, balls, 0, undefined, undefined, true);
    expect(first.shots).toBe(2); expect(a.variables).toEqual([1]); expect(b.variables).toEqual([1]);
    playPoint([a,b], { codeLines: 1, constants: 1, variables: 1 }, balls, 0, undefined, undefined, true);
    expect(a.variables).toEqual([2]); expect(b.variables).toEqual([2]); expect(a.constants).toEqual([1]);
  });
  it('never lets Championship affect Practice, and rejects wrong stages', () => {
    const input = fixture(2), other = structuredClone(input); other.championship.balls[0]?.values.fill(99999);
    const a = new MicroEngine(input), b = new MicroEngine(other); a.cycle(); b.cycle(); a.cycle(); b.cycle();
    const field = (e: MicroEngine) => (e as unknown as { field: unknown }).field;
    expect(field(a)).toEqual(field(b));
    const bad = fixture(); const ball = bad.practice.balls[0]; if (ball) ball.stage = 'championship';
    expect(() => new MicroEngine(bad)).toThrow(/practice/);
  });
  it('actual retained object/array cardinality including diagnostics is constant after 10 and 100 cycles', () => {
    const diagnostics = createMicroDiagnostics(true, () => 0);
    const engine = new MicroEngine(fixture(100), () => {}, diagnostics);
    diagnostics?.beginPractice();
    function footprint(e: MicroEngine) {
      const root = { ...e } as Record<string, unknown>; delete root['input']; delete root['pulse'];
      const sizes: number[] = []; let objects = 0;
      const walk = (x: unknown) => { if (!x || typeof x !== 'object') return; expect(x instanceof Set || x instanceof Map).toBe(false); objects++; if (Array.isArray(x)) sizes.push(x.length); for (const v of Object.values(x)) walk(v); };
      walk(root); return { objects, sizes };
    }
    while (engine.completed < 10) engine.cycle(); const before = footprint(engine);
    while (engine.completed < 100) engine.cycle();
    expect(footprint(engine)).toEqual(before);
    expect(engine.boundedState()).toMatchObject({ activePlayers: 2, retainedMatches: 0, retainedCycles: 0, ballCount: 2 });
    expect(engine.boundedState().identities.every(id => id.length < 32)).toBe(true);
  });
  it('reports a practical three-cycle benchmark, not a long stress test', async () => {
    const start = performance.now(); const result = await run();
    console.info(`Micro benchmark: 3 cycles, 8/4/4 shape, ${result.points} points, ${(performance.now() - start).toFixed(1)} ms`);
    expect(result.completed).toBe(3);
  });
});

async function prepFixture() {
  const input = fixture(1);
  const balls = [...input.practice.balls, ...input.championship.balls, { id: 'sealed', stage: 'exhibition', values: Array(100).fill(123456) }];
  const validation = { reportVersion: 1, ok: true, totalBalls: 3, practiceBalls: 1, championshipBalls: 1, exhibitionBalls: 1 };
  const { files, bodies } = await prepareStageFiles(JSON.stringify(balls), validation);
  const row: Record<string, unknown> = { owner_id: 'owner', name: 'Fixture', stage_files: files, validation, practice_profile: { profileVersion: 1, scope: 'practice', scale: { valueP95Absolute: 10 } } };
  const store = { get: vi.fn(async () => row), getBlob: vi.fn(async (path: string) => path === files.practice.path ? bodies.practice : path === files.championship.path ? bodies.championship : bodies.exhibition) };
  return { input, store, row, files };
}
describe('micro owner preparation', () => {
  it('reads exactly Practice and Championship once, allowlists output and recomputes Practice-only initialization', async () => {
    const { input, store, files } = await prepFixture();
    const output = await prepareMicro(store, 'owner', input.config);
    expect(store.getBlob.mock.calls.map(args => args[0])).toEqual([files.practice.path, files.championship.path]);
    expect(output.birth.initialization?.combinedPracticeP95Absolute).toBe(10);
    expect(Object.keys(output.practice.balls[0] ?? {}).sort()).toEqual(['id','stage','values']);
    const text = JSON.stringify(output); expect(text).not.toContain('sealed'); expect(text).not.toContain(files.exhibition.path);
    expect([...output.practice.balls, ...output.championship.balls].some(b => b.values.includes(123456))).toBe(false);
  });
  it('fails closed before storage reads for another owner, absent profile or invalid stage counts', async () => {
    const f = await prepFixture();
    await expect(prepareMicro(f.store, 'other', f.input.config)).rejects.toThrow(); expect(f.store.getBlob).not.toHaveBeenCalled();
    f.row['practice_profile'] = null; await expect(prepareMicro(f.store, 'owner', f.input.config)).rejects.toThrow(); expect(f.store.getBlob).not.toHaveBeenCalled();
    f.row['validation'] = { ok: true }; await expect(prepareMicro(f.store, 'owner', f.input.config)).rejects.toThrow();
  });
  it('rejects corrupt stage bytes/hashes and never falls back to combined originals', async () => {
    const f = await prepFixture(); f.store.getBlob.mockResolvedValue('[]');
    await expect(prepareMicro(f.store, 'owner', f.input.config)).rejects.toThrow(/integrity/); expect(f.store.getBlob).toHaveBeenCalledTimes(1);
  });
});