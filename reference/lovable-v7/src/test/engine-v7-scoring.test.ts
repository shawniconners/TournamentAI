// @vitest-environment node
import { describe, it, expect, vi } from 'vitest';
import { playTennis, playPoint, gameDeadlockCoin, tiebreakDeadlockCoin, coinToss } from '../lib/tournament/tennis';
import { V8_TENNIS_RULES, tennisRulesFor, type Side } from '../lib/tournament/types';
import type { FeltRacket } from '../lib/racket/felt';
import { engineProfile, ENGINE_VERSION } from '../lib/engine/version';
import { initialCheckpoint, runPlacementRound, tiebreakDeadlockResolver } from '../lib/tournament/placement';
import { validateCheckpoint } from '../lib/tournament/validation';

const seed = 'ab'.repeat(16);
const point = (winner: Side) => ({ winner, reason: 'ace' as const, shots: 1 });
describe('Engine v7 / tennis v8 scoring', () => {
  it('new Engine maps to explicit 33/33/first2; historical scorer defaults stay 100/100/first3', () => {
    expect(ENGINE_VERSION).toBe('tai-engine-v7');
    expect(engineProfile(ENGINE_VERSION).tournament).toBe('tai-tennis-v8');
    expect(tennisRulesFor('tai-tennis-v8')).toEqual({ gameDeuceCap: 33, tiebreakCap: 33, setsToWin: 2 });
    expect(tennisRulesFor('tai-tennis-v7')).toEqual({ gameDeuceCap: 100, tiebreakCap: 100, setsToWin: 3 });
    expect(playTennis(0, () => point(0)).sets).toEqual([3, 0]);
  });
  it('33rd TRUE deuce is after 70 real points; state commits before coin and service alternates normally', () => {
    const rackets: [FeltRacket, FeltRacket] = [{ instructions: [], constants: [1], variables: [0] }, { instructions: [], constants: [1], variables: [0] }];
    const shape = { codeLines: 0, constants: 1, variables: 1 }, values = Array(100).fill(0);
    let calls = 0, coined = false, stateAtCoin = '', stateAfterCoin = '';
    const servers: Side[] = [];
    const r = playTennis(0, (s, i) => {
      servers.push(s); calls++;
      playPoint([rackets[0], rackets[1]], shape, values, s, (_r, _s, _v, _p, vars) => ({ variables: [Number(vars[0]) + 1], shot: 0 }), undefined, true);
      return point(coined ? 0 : (i % 2) as Side);
    }, undefined, set => tiebreakDeadlockCoin(seed, 'm', set, 33), () => {
      expect(calls).toBe(70); stateAtCoin = JSON.stringify(rackets);
      coined = true; const c = gameDeadlockCoin(seed, 'm', 1, 1); stateAfterCoin = JSON.stringify(rackets); return c;
    }, undefined, V8_TENNIS_RULES);
    expect(stateAtCoin).toBe(stateAfterCoin);
    expect(JSON.parse(stateAtCoin)[0].variables).toEqual([70]);
    expect(servers[70]).toBe(1);
    expect(r.setScores[0]?.gameDeadlocks?.[0]?.deuceCount).toBe(33);
    expect(rackets.map(r => r.constants)).toEqual([[1], [1]]);
    expect(Math.max(...r.sets)).toBe(2); expect(calls).toBe(r.stats.totalPoints);
  });
  it('server-wins points reach 33–33 after 48+66=114 per set; set-only coins continue until two wins', () => {
    let calls = 0; const at: number[] = [];
    const r = playTennis(0, s => { calls++; return point(s); }, undefined, set => {
      at.push(calls); return tiebreakDeadlockCoin(seed, 'm', set, 33);
    }, () => { throw new Error('No game deuces in service-winning games'); }, undefined, V8_TENNIS_RULES);
    expect(at).toEqual(r.setScores.map((_, k) => (k + 1) * 114));
    expect(calls).toBe(r.setScores.length * 114); expect(calls).toBe(r.stats.totalPoints);
    for (const s of r.setScores) { expect(s.tiebreak).toEqual([33, 33]); expect(s.deadlock?.triggerScore).toEqual([33, 33]); }
    expect(Math.max(...r.sets)).toBe(2); expect(r.setScores.length).toBeGreaterThanOrEqual(2);
    expect(r.setScores.length).toBeLessThanOrEqual(3);
  });
  it('normally completed games and tiebreaks never coin; normal match ends after two sets', () => {
    const coin = vi.fn(() => tiebreakDeadlockCoin(seed, 'm', 1, 33));
    const game = vi.fn(() => gameDeadlockCoin(seed, 'm', 1, 1));
    const r = playTennis(0, () => point(0), undefined, coin, game, undefined, V8_TENNIS_RULES);
    expect(r.sets).toEqual([2, 0]); expect(r.stats.totalPoints).toBe(48);
    let i = 0;
    const tb = playTennis(0, () => point(i++ < 48 ? (Math.floor((i - 1) / 4) % 2) as Side : 0), undefined, coin, game, undefined, V8_TENNIS_RULES);
    expect(tb.setScores[0]?.tiebreak).toEqual([7, 0]);
    expect(coin).not.toHaveBeenCalled(); expect(game).not.toHaveBeenCalled();
  });
  it('v8 set resolver reads no Ball and executes no Felt; old v7 coin metadata remains 100–100', () => {
    const shape = { codeLines: 0, constants: 1, variables: 1 };
    const rackets: [FeltRacket, FeltRacket] = [{ instructions: [], constants: [1], variables: [7] }, { instructions: [], constants: [1], variables: [8] }];
    const before = JSON.stringify(rackets), shot = vi.fn();
    const input = { seed, shape, birth: { constantMin: 0, constantMax: 0, variableMin: 0, variableMax: 0, diversityPasses: 0 }, playerCount: 2, hoppers: [] };
    const r = tiebreakDeadlockResolver('tai-tennis-v8', input, 'm', [rackets[0], rackets[1]], shot)(1);
    expect(r.ending.triggerScore).toEqual([33, 33]); expect(shot).not.toHaveBeenCalled(); expect(JSON.stringify(rackets)).toBe(before);
    expect(tiebreakDeadlockCoin(seed, 'm', 1).ending.triggerScore).toEqual([100, 100]);
    expect(r.winner).toBe(tiebreakDeadlockCoin(seed, 'm', 1).winner);
  });
  it('stored checkpoint validation is version-specific and rejects forged thresholds or extra sets', () => {
    const cp = runPlacementRound(initialCheckpoint(2), 2, (id, p) => {
      const toss = coinToss(seed, id);
      const r = playTennis(toss.firstServer, s => point(s), undefined, set => tiebreakDeadlockCoin(seed, id, set, 33), undefined, undefined, V8_TENNIS_RULES);
      return { ...r, ...toss, winner: p[r.winner], loser: p[r.winner === 0 ? 1 : 0] };
    });
    expect(() => validateCheckpoint(cp, 2, seed, 'tai-tennis-v8')).not.toThrow();
    expect(() => validateCheckpoint(cp, 2, seed, 'tai-tennis-v7')).toThrow();
    const bad = structuredClone(cp), m = bad.matches[0], s = m?.setScores[0];
    if (!s?.deadlock || !m) throw new Error('Fixture lacks set coin');
    s.deadlock.triggerScore = [100, 100]; expect(() => validateCheckpoint(bad, 2, seed, 'tai-tennis-v8')).toThrow();
    const extra = structuredClone(cp), match = extra.matches[0];
    if (!match?.setScores[0]) throw new Error('Fixture lacks sets');
    match.setScores.push(match.setScores[0]); expect(() => validateCheckpoint(extra, 2, seed, 'tai-tennis-v8')).toThrow();
  });
});