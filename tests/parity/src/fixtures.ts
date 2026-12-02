import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { fileURLToPath } from 'node:url';
import { MicroEngine } from '../../../reference/lovable-v7/src/lib/micro-league/engine';
import { MICRO_VERSION, type MicroInput } from '../../../reference/lovable-v7/src/lib/micro-league/config';
import { profileFromSources } from '../../../reference/lovable-v7/src/lib/engine/initialization';
import { assertPlayer, type Player } from '../../../reference/lovable-v7/src/lib/engine/player';
import { inherit, mutate, reproducePlayer, REPRODUCTION_VERSION } from '../../../reference/lovable-v7/src/lib/engine/reproduction';
import { canonicalPlayer } from '../../../reference/lovable-v7/src/lib/engine/population';
import { canonical } from '../../../reference/lovable-v7/src/lib/tournament/validation';
import { selectPointBall } from '../../../reference/lovable-v7/src/lib/tournament/placement';
import { playTennis, playPoint, coinToss, gameDeadlockCoin, tiebreakDeadlockCoin } from '../../../reference/lovable-v7/src/lib/tournament/tennis';
import { V8_TENNIS_RULES, type TournamentHopper, type TournamentStage, type Side } from '../../../reference/lovable-v7/src/lib/tournament/types';
import { applyOp, executeFeltShot, feltNum, finalShot, FLOAT32_MAX, FLOAT32_MIN_NORMAL, OPS, type FeltRacket } from '../../../reference/lovable-v7/src/lib/racket/felt';
import { stream } from '../../../reference/lovable-v7/src/lib/engine/random';

export const workspace = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../../..');
export const fixtureDirectory = path.join(workspace, 'tests/reference-fixtures');
const imported = JSON.parse(fs.readFileSync(path.join(workspace, 'reference/lovable-v7-import-manifest.json'), 'utf8'));
export const sha256 = (text: string) => crypto.createHash('sha256').update(text).digest('hex');
export const sourceIdentity = {
  kind: 'user-supplied-lovable-zip',
  archiveSha256: imported.archiveSha256 as string,
  expectedSourceCommit: imported.expectedSourceCommit as string,
  verifiedSourceCommit: null,
  provenance: 'Exact Lovable commit is unverified; these vectors pin the imported ZIP bytes, not an authenticated Git revision.',
};
const SEED = '0123456789abcdef0123456789abcdef';
const hopperId = '11111111-1111-4111-8111-111111111111';
const shape = { codeLines: 8, constants: 4, variables: 4 };
const clone = <T>(value: T): T => structuredClone(value);
export function bits32(value: number): string {
  const view = new DataView(new ArrayBuffer(4)); view.setFloat32(0, value, false);
  return view.getUint32(0, false).toString(16).padStart(8, '0');
}
function encoded(value: number) {
  const view = new DataView(new ArrayBuffer(8)); view.setFloat64(0, value, false);
  return { value: Number.isNaN(value) ? 'NaN' : value === Infinity ? '+Infinity' : value === -Infinity ? '-Infinity' : Object.is(value, -0) ? '-0' : value,
    bits64: view.getBigUint64(0, false).toString(16).padStart(16, '0') };
}

export function makeInput(cycles: number, diversityPasses = 0): MicroInput {
  const balls = (stage: TournamentStage) => [0, 1].map(index => ({
    id: `${stage}-${index}`, stage,
    values: Array.from({ length: 100 }, (_, column) => column === 99
      ? stage === 'practice' ? [2.5, -1.25][index] : [17, -3.5][index]
      : (((column * 7 + index * 3 + (stage === 'practice' ? 1 : 5)) % 19) - 9) / 4),
  }));
  const practice = { id: hopperId, balls: balls('practice') };
  const championship = { id: hopperId, balls: balls('championship') };
  return {
    version: MICRO_VERSION,
    config: { hopperId, shape: clone(shape), cycles, seed: SEED, diversityPasses },
    birth: { constantMin: -10, constantMax: 10, variableMin: -10, variableMax: 10, diversityPasses,
      initialization: profileFromSources([{ hopperId, valueP95Absolute: 10 }], shape) },
    source: { hopperId, name: 'Synthetic parity fixture; no real BallHopper',
      sourceSha256: sha256(JSON.stringify({ kind: 'synthetic-v1', practice: practice.balls, championship: championship.balls })),
      practiceSha256: sha256(JSON.stringify(practice.balls)), championshipSha256: sha256(JSON.stringify(championship.balls)) },
    practice, championship,
  };
}

type Slot = { identity: string; player: Player };
function saved(slot: Slot) {
  assertPlayer(slot.player, shape);
  const player = clone(slot.player), bytes = canonicalPlayer(player);
  return { identity: slot.identity, player, canonicalPlayer: bytes, fingerprint: sha256(bytes),
    constantsBits32: player.racket.constants.map(bits32), variablesBits32: player.racket.variables.map(bits32),
    dnaMass: player.dna.reduce((a, b) => a + b, 0),
    mutationMass: Object.fromEntries(Object.entries(player.mutation).map(([name, weights]) => [name, weights.reduce((a, b) => a + b, 0)])) };
}
type SavedSlot = ReturnType<typeof saved>;
type Outcome = ReturnType<typeof playTennis>;
type PointTrace = { pointIndex: number; server: Side; hopperIndex: number; ballIndex: number; ballId: string; shots: unknown[]; result: ReturnType<typeof playPoint> };
type MatchTrace = { id: string; stage: TournamentStage; entry: SavedSlot[]; after: SavedSlot[]; outcome: Outcome; outcomeFingerprint: string; sampledPoints: PointTrace[] };
type EngineView = { field: [Slot, Slot]; match(a: Slot, b: Slot, id: string, hopper: TournamentHopper, stage: TournamentStage): Outcome };

function replayMatch(input: MicroInput, record: Omit<MatchTrace, 'sampledPoints' | 'outcomeFingerprint'>, hopper: TournamentHopper): PointTrace[] {
  const participants = record.entry.map(value => clone(value.player));
  const rackets: [FeltRacket, FeltRacket] = [participants[0].racket, participants[1].racket];
  const sampled: PointTrace[] = [];
  const toss = coinToss(input.config.seed, record.id);
  const result = playTennis(toss.firstServer, (server, pointIndex) => {
    const ball = selectPointBall(input.config.seed, record.id, pointIndex, [hopper], record.stage);
    const shots: unknown[] = [];
    const outcome = playPoint(rackets, shape, ball.values, server, (racket, currentShape, visible, previous, variables) => {
      const output = executeFeltShot(racket, currentShape, visible, previous, variables);
      if (pointIndex < 2) shots.push({ side: racket === rackets[0] ? 0 : 1, previousShot: previous,
        previousShotBits32: bits32(previous), variablesBefore: [...variables], variablesBeforeBits32: variables.map(bits32),
        variablesAfter: [...output.variables], variablesAfterBits32: output.variables.map(bits32), shot: output.shot, shotBits32: bits32(output.shot) });
      return output;
    }, undefined, true);
    if (pointIndex < 2) sampled.push({ pointIndex, server, hopperIndex: ball.hopperIndex, ballIndex: ball.ballIndex, ballId: ball.ballId, shots, result: outcome });
    return outcome;
  }, undefined, set => tiebreakDeadlockCoin(input.config.seed, record.id, set, V8_TENNIS_RULES.tiebreakCap),
  (set, game) => gameDeadlockCoin(input.config.seed, record.id, set, game), undefined, V8_TENNIS_RULES);
  assert.deepEqual(result, record.outcome, `Instrumented point replay differs: ${record.id}`);
  assert.deepEqual(participants, record.after.map(slot => slot.player), `Persistent state replay differs: ${record.id}`);
  return sampled;
}

export async function generateMicro(cycleCount: number, diversity = 0) {
  const input = makeInput(cycleCount, diversity);
  const originalInput = clone(input);
  const engine = new MicroEngine(input);
  // Observation-only adapter on this TEST INSTANCE. Imported source files are never modified.
  const view = engine as unknown as EngineView;
  const initialPlayers = view.field.map(saved);
  const matches: MatchTrace[] = [];
  const runMatch = view.match.bind(engine);
  view.match = (a, b, id, hopper, stage) => {
    const entry = [a, b].map(saved);
    const outcome = runMatch(a, b, id, hopper, stage);
    const record = { id, stage, entry, after: [a, b].map(saved), outcome: clone(outcome) };
    matches.push({ ...record, outcomeFingerprint: sha256(canonical(outcome)), sampledPoints: replayMatch(input, record, hopper) });
    return outcome;
  };
  const cycles = [];
  while (engine.completed < cycleCount) {
    engine.cycle();
    const k = engine.completed;
    const practice = matches[matches.length - 2], qualifier = matches[matches.length - 1];
    const winner = practice.after[practice.outcome.winner], loser = practice.after[practice.outcome.winner === 0 ? 1 : 0];
    const key = `${input.config.seed}|${MICRO_VERSION}|parents/${winner.identity}-${loser.identity}|practice-main/${k}/reproduction/pair/0/child/0`;
    const inherited = inherit(winner.player, loser.player, shape, key, REPRODUCTION_VERSION);
    const child = reproducePlayer(winner.player, loser.player, shape, input.birth, key, REPRODUCTION_VERSION);
    assert.deepEqual(child, qualifier.entry[1].player, 'Observed child differs from winner-first reference reproduction');
    assert.deepEqual(mutate(clone(inherited), shape, input.birth, key, REPRODUCTION_VERSION), child);
    cycles.push({ cycle: k, practice, practiceWinner: winner.identity, practiceLoser: loser.identity,
      reproduction: { key, winnerParent: winner, loserParent: loser, inherited: saved({ identity: `child/${k}/0`, player: inherited }), child: qualifier.entry[1] },
      qualifier, qualifierWinner: qualifier.entry[qualifier.outcome.winner].identity,
      nextField: view.field.map(saved), boundedState: engine.boundedState() });
  }
  const result = await engine.finish(() => 0);
  const baseline = new MicroEngine(clone(originalInput));
  while (baseline.completed < cycleCount) baseline.cycle();
  assert.deepEqual(result, await baseline.finish(() => 0), 'Observation changed reference scientific result');
  assert.deepEqual(input, originalInput, 'Reference input mutated');
  const championship = matches[matches.length - 1];
  return { schema: 'tournamentai-synthetic-micro-parity-v1', sourceIdentity,
    versions: { micro: MICRO_VERSION, engine: 'tai-engine-v7', tennis: 'tai-tennis-v8', reproduction: REPRODUCTION_VERSION },
    notes: { timing: 'elapsedMs is deliberately zero; no wall-clock values affect vectors', sampledPointsPerMatch: 2,
      traceScope: 'Complete match outcomes and boundary Players; first two complete point/shot traces per match. Full growing traces exist only in this bounded test fixture.' },
    input: originalInput, initialPlayers, cycles, championship,
    champion: saved({ identity: result.championIdentity, player: result.champion }), result,
    canonicalResult: canonical(result), resultFingerprint: sha256(canonical(result)),
    canonicalProvenance: canonical({ version: MICRO_VERSION, engine: 'tai-engine-v7', tennis: 'tai-tennis-v8', config: input.config, birth: input.birth, source: input.source, championFingerprint: result.championFingerprint }),
  };
}

export function generateNumeric() {
  const inputs = [0, -0, NaN, Infinity, -Infinity, 1e39, -1e39, 1e-40, -1e-40, FLOAT32_MIN_NORMAL,
    FLOAT32_MIN_NORMAL / 2, FLOAT32_MAX, 0.1, -0.1, 1 + 2 ** -24, 1 + 3 * 2 ** -24, 1 / 3];
  const operations = OPS.flatMap((name, op) => [[0.1, -0.2], [FLOAT32_MAX, FLOAT32_MAX], [0, -0], [3, 2]].map(([a, b]) => {
    const x = feltNum(a), y = feltNum(b), value = applyOp(op, x, y);
    return { name, op, rawA: encoded(a), rawB: encoded(b), a: x, b: y, value, outputBits32: bits32(value) };
  }));
  const rng = stream(SEED, 'parity/raw-v1');
  const random = { seed: SEED, path: 'parity/raw-v1', words: Array.from({ length: 8 }, () => rng.next()),
    bounded: [1, 2, 3, 7, 65537, 4294967296].map(bound => ({ bound, result: rng.uniformInt(bound) })), unit53: Array.from({ length: 4 }, () => encoded(rng.unit53())) };
  const small = { codeLines: 1, constants: 1, variables: 1 };
  const racket = (): FeltRacket => ({ instructions: [{ op: 0, dst: 0, a: 100, b: 99 }], constants: [1], variables: [0] });
  const players: [FeltRacket, FeltRacket] = [racket(), racket()];
  const ball = [...Array(99).fill(0), 10];
  const points = [0, 1].map(() => {
    const before = clone(players);
    const result = playPoint(players, small, ball, 0, undefined, undefined, true);
    return { before, result, after: clone(players) };
  });
  const invalid: [FeltRacket, FeltRacket] = [racket(), racket()];
  invalid[0].instructions[0].dst = 99;
  const invalidBefore = clone(invalid);
  const invalidResult = playPoint(invalid, small, ball, 0, undefined, undefined, true);
  assert.deepEqual(invalid, invalidBefore);
  return { schema: 'tournamentai-numeric-parity-v1', sourceIdentity,
    felt: inputs.map(input => ({ input: encoded(input), output: feltNum(input), outputBits32: bits32(feltNum(input)) })),
    operations, random, persistentPoints: { shape: small, ball, points },
    failedPoint: { shape: small, ball, before: invalidBefore, result: invalidResult, after: clone(invalid) } };
}

export const cases = [
  { name: 'micro-v2-1-cycle.json', cycles: 1, diversity: 0 },
  { name: 'micro-v2-3-cycles.json', cycles: 3, diversity: 0 },
  { name: 'micro-v2-diverse-3-cycles.json', cycles: 3, diversity: 7 },
];
export function generateFeltShots() {
  const shotShape = { codeLines: 3, constants: 2, variables: 2 };
  const racket = { constants: [10, 0.5], variables: [1, 2], instructions: [
    { op: 0, dst: 0, a: 5, b: 99 },
    { op: 2, dst: 1, a: 101, b: 100 },
    { op: 0, dst: 0, a: 101, b: 103 },
  ] };
  const visible = Array.from({ length: 99 }, (_, index) => index);
  const output = executeFeltShot(racket, shotShape, visible, 4, racket.variables);
  const averages = [[FLOAT32_MAX, FLOAT32_MAX], [FLOAT32_MAX, 1, -FLOAT32_MAX], [1e20, -1e20, 3], [0.1, 0.2], [-0, 0], [FLOAT32_MIN_NORMAL, FLOAT32_MIN_NORMAL]]
    .map(raw => {
      const variables = raw.map(feltNum), shot = finalShot(variables, variables.length);
      return { variables, variablesBits32: variables.map(bits32), shot, shotBits32: bits32(shot) };
    });
  return { schema: 'tournamentai-felt-shot-parity-v1', sourceIdentity,
    orderedInstructionShot: { shape: shotShape, racket, visible, previousShot: 4, output,
      variablesBits32: output.variables.map(bits32), shotBits32: bits32(output.shot) },
    orderedDoubleAccumulatorAverages: averages };
}
export const serialize = (value: unknown) => JSON.stringify(value, null, 2) + '\n';
