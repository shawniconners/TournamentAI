// @vitest-environment node
// Engine v2 persistent lifetime Variables: focused semantics beyond the golden contract fixture.
import { expect, it } from 'vitest';
import { deadlockShootout, playPoint, type ShotRunner } from '../lib/tournament/tennis';
import { initialCheckpoint, placementRounds, realMatchRunner, runPlacementRound } from '../lib/tournament/placement';
import { createInitialPlayer } from '../lib/engine/player';
import type { FeltRacket } from '../lib/racket/felt';
import { SMALL_BASE } from './v2-history';

const shape = { codeLines: 1, constants: 1, variables: 2 };
const racket = (v: number[]): FeltRacket => ({ instructions: [{ op: 0, dst: 0, a: 0, b: 0 }], constants: [7], variables: v });
const ball = (target: number) => [...Array(99).fill(1), target];
// Each shot adds 1 to both Variables and shoots the first one; scripted failures by global shot number.
const runner = (fail: Record<number, 'throw' | 'nan'>): ShotRunner => { let n = 0; return (_r, _s, _v, _p, vars) => { n++; if (fail[n] === 'throw') throw Error('boom'); const out = vars.map(x => x + 1); return { variables: fail[n] === 'nan' ? [NaN, 0] : out, shot: out[0]! * 100 }; }; };

it('successful shots persist; a runtime error never writes its partial state', () => {
  const a = racket([0, 0]), b = racket([10, 10]);
  const r = playPoint([a, b], shape, ball(-1e9), 0, runner({ 2: 'throw' }), undefined, true);
  expect(r).toEqual({ winner: 0, reason: 'runtime-error', shots: 2 });
  expect(a.variables).toEqual([1, 1]);
  expect(b.variables).toEqual([10, 10]);
});
it('invalid (non-finite) output never writes; prior successful state stays', () => {
  const a = racket([0, 0]), b = racket([5, 5]);
  const r = playPoint([a, b], shape, ball(-1e9), 0, runner({ 2: 'nan' }), undefined, true);
  expect(r.reason).toBe('runtime-error');
  expect(a.variables).toEqual([1, 1]); expect(b.variables).toEqual([5, 5]);
});
it('historical stateless points (persist off) never change Player Variables', () => {
  const a = racket([0, 0]), b = racket([5, 5]);
  playPoint([a, b], shape, ball(-1e9), 0, runner({}), undefined, false);
  expect(a.variables).toEqual([0, 0]); expect(b.variables).toEqual([5, 5]);
});
it('deadlock shootout shots are real experience: both successful shooters update per Ball; failures do not', () => {
  const a = racket([0, 0]), b = racket([0, 0]);
  const balls = [0, 1, 2].map(i => ({ hopperId: 'h', ballId: `b${i}`, values: ball(1e9) }));
  // Shot order: a,b per Ball. Equal errors tie on Ball 0 (both advance to [1,1]); Ball 1: b's shot (#4) throws → a wins.
  const r = deadlockShootout([a, b], shape, balls, 'ab'.repeat(16), 'm', runner({ 4: 'throw' }), true);
  expect(r).toMatchObject({ winner: 0, ending: { kind: 'deadlock-shootout', ballsExamined: 2 } });
  expect(a.variables).toEqual([2, 2]); expect(b.variables).toEqual([1, 1]);
});
it('Constants, instructions and DNA never change through a full stateful tournament', () => {
  const input = { ...SMALL_BASE, playerCount: 4, stage: 'practice' as const, hoppers: [{ id: 'h', balls: [0, 1, 2].map(i => ({ id: `p${i}`, stage: 'practice' as const, values: Array.from({ length: 100 }, (_, j) => Math.round(Math.sin(i * 7 + j) * 5000000)) })) }] };
  const players = Array.from({ length: 4 }, (_, i) => createInitialPlayer(input.shape, input.birth, '1a'.repeat(16), i));
  const before = players.map(p => JSON.stringify({ dna: p.dna, i: p.racket.instructions, c: p.racket.constants })), startVars = JSON.stringify(players.map(p => p.racket.variables));
  const run = realMatchRunner({ ...input, seed: '1a'.repeat(16) }, players);
  let cp = initialCheckpoint(4);
  while (cp.completedRound < placementRounds(4)) cp = runPlacementRound(cp, 4, run, undefined, 'practice-main/1');
  expect(players.map(p => JSON.stringify({ dna: p.dna, i: p.racket.instructions, c: p.racket.constants }))).toEqual(before);
  expect(JSON.stringify(players.map(p => p.racket.variables))).not.toBe(startVars);
}, 60_000);
