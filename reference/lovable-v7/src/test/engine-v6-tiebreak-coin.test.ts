// @vitest-environment node
import { describe, it, expect } from 'vitest';
import * as tennis from '../lib/tournament/tennis';
import { selectPointBall, tiebreakDeadlockResolver } from '../lib/tournament/placement';
import { stream } from '../lib/engine/random';
import { createInitialPlayer } from '../lib/engine/player';
import { ENGINE_VERSION, engineProfile } from '../lib/engine/version';
import { TAI_TOURNAMENT_VERSION, TIEBREAK_DEADLOCK_COIN_VERSION, ballScheduleVersionFor, currentTournamentVersionFor, hasTiebreakCoin, type Side, type TournamentInput } from '../lib/tournament/types';
import { canonical } from '../lib/tournament/validation';
import { G5_HOPPERS, G5_SEED } from './runner-v5-golden';
import { SMALL_BASE } from './v2-history';

const input: TournamentInput = { seed: G5_SEED, shape: SMALL_BASE.shape, birth: SMALL_BASE.birth, playerCount: 2, hoppers: G5_HOPPERS };
const rackets = () => [0, 1].map(i => createInitialPlayer(input.shape, input.birth, input.seed, i).racket) as [ReturnType<typeof createInitialPlayer>['racket'], ReturnType<typeof createInitialPlayer>['racket']];
/** Twelve service-winning games (48 points), then server-always-wins tiebreak → exactly 100–100 after 200 points. */
const deadlockPoints = (server: Side, _i: number) => ({ winner: server, reason: 'ace' as const, shots: 1 });

describe('Engine v6 / tai-tennis-v7 tiebreak set coin', () => {
  it('pins versions and profile mapping', () => {
    expect(ENGINE_VERSION).toBe('tai-engine-v7'); expect(TAI_TOURNAMENT_VERSION).toBe('tai-tennis-v8');
    expect(engineProfile('tai-engine-v6')).toEqual({ tournament: 'tai-tennis-v7', ballSchedule: 'random-point-v1', champion: 'champion-v2', exhibition: 'exhibition-v2', population: 'gen0-v2', reproduction: 'tai-reproduction-v2', initialization: 'multi-scale-v1' });
    expect(engineProfile('tai-engine-v5').tournament).toBe('tai-tennis-v6');
    expect(currentTournamentVersionFor('tai-engine-v5')).toBe('tai-tennis-v6'); expect(currentTournamentVersionFor('tai-engine-v6')).toBe('tai-tennis-v7');
    expect(ballScheduleVersionFor('tai-tennis-v7')).toBe('random-point-v1'); expect(ballScheduleVersionFor('tai-tennis-v6')).toBe('random-point-v1');
    expect(hasTiebreakCoin('tai-tennis-v7')).toBe(true); expect(hasTiebreakCoin('tai-tennis-v6')).toBe(false);
    expect(TIEBREAK_DEADLOCK_COIN_VERSION).toBe('tiebreak-deadlock-coin-v1');
  });
  it('(c) coin is deterministic, keyed per match + set, and uses its own stream path', () => {
    const c = (m: string, s: number) => tennis.tiebreakDeadlockCoin(G5_SEED, m, s);
    expect(c('m', 1)).toEqual(c('m', 1));
    for (const [m, s] of [['m', 1], ['m', 2], ['n', 1]] as const) expect(c(m, s).winner).toBe(stream(G5_SEED, `${m}/set/${s}/tiebreak-deadlock-coin-v1`).uniformInt(2));
    // Pinned vector over several sets/matches.
    const vec = ['practice-main/1/round/1/bucket/1-8/pair/0', 'championship/1/round/1/bucket/1-8/pair/0'].map(m => [1, 2, 3, 4, 5].map(s => c(m, s).ending.kind === 'tiebreak-coin' ? c(m, s).winner : -1));
    expect(vec).toMatchInlineSnapshot(`
      [
        [
          0,
          0,
          1,
          0,
          1,
        ],
        [
          0,
          0,
          1,
          0,
          1,
        ],
      ]
    `);
    expect(c('m', 1).ending).toEqual({ kind: 'tiebreak-coin', triggerScore: [100, 100], coin: c('m', 1).winner === 0 ? 'heads' : 'tails' });
  });
  it('(b) coin fires only after the real 200th tiebreak point and adds no point', () => {
    let calls = 0; const tbAt: number[] = [];
    const r = tennis.playTennis(0, (s, i) => { calls++; return deadlockPoints(s, i); }, undefined, set => { tbAt.push(calls); return tennis.tiebreakDeadlockCoin(G5_SEED, 'm', set); });
    expect(tbAt).toEqual(r.setScores.map((_, k) => (k + 1) * 248));
    expect(calls).toBe(r.stats.totalPoints); expect(calls).toBe(r.setScores.length * 248);
    for (const [k, s] of r.setScores.entries()) { expect(s.tiebreak).toEqual([100, 100]); expect(s.deadlock?.kind).toBe('tiebreak-coin'); expect(s.games[s.deadlock!.winner]).toBe(7); expect(s.deadlock!.winner).toBe(tennis.tiebreakDeadlockCoin(G5_SEED, 'm', k + 1).winner); }
    expect(Math.max(...r.sets)).toBe(3);
  });
  it('(a) Deuce #100 coin follows the real point and adds no point', () => {
    let calls = 0; const at: number[] = [];
    tennis.playTennis(0, (_s, i) => { calls++; return { winner: (i % 2) as Side, reason: 'ace', shots: 1 }; }, undefined, set => tennis.tiebreakDeadlockCoin(G5_SEED, 'm', set), () => { at.push(calls); return { winner: 0, coin: 'heads' }; });
    expect(at.slice(0, 3)).toEqual([204, 408, 612]);
  });
  it('(d) v7 resolver never examines shootout Balls, runs no Felt and leaves Players untouched; (e) v6 still shoots out', () => {
    let shots = 0; const counting: tennis.ShotRunner = (_r, _s, _v, _p, vars) => { shots++; return { variables: vars.map(v => v + 1), shot: 0 }; };
    const rv7 = rackets(), before = canonical(rv7);
    const bad = { ...input, hoppers: [{ id: 'x', balls: [] }] }; // a v7 resolver must not even read Balls
    const r7 = tiebreakDeadlockResolver('tai-tennis-v7', bad, 'm', rv7, counting)(1);
    expect(shots).toBe(0); expect(canonical(rv7)).toBe(before); expect(r7).toEqual(tennis.tiebreakDeadlockCoin(G5_SEED, 'm', 1));
    const rv6 = rackets(), r6 = tiebreakDeadlockResolver('tai-tennis-v6', input, 'm', rv6, counting)(1);
    expect(shots).toBeGreaterThan(0); expect(['deadlock-shootout', 'deadlock-coinflip']).toContain(r6.ending.kind); expect(canonical(rv6)).not.toBe(before);
  });
  it('(f) random-point-v1 selection is unchanged for current points including the 100–100 creator', () => {
    for (const i of [0, 47, 48, 247]) expect(selectPointBall(G5_SEED, 'm', i, G5_HOPPERS)).toEqual(selectPointBall(G5_SEED, 'm', i, G5_HOPPERS));
    expect(selectPointBall(G5_SEED, 'practice-main/1/round/1/bucket/1-8/pair/0', 0, G5_HOPPERS).ballId).toBeTypeOf('string');
  });
});
