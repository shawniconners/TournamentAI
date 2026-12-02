// @vitest-environment node
import { describe, it, expect } from 'vitest';
import { createMicroDiagnostics } from '../lib/micro-league/diagnostics';
import { playTennis, type TennisGameObserver } from '../lib/tournament/tennis';
import { V8_TENNIS_RULES, type Side } from '../lib/tournament/types';

describe('temporary constant-size Micro diagnostics', () => {
  it('the disabled switch creates no collector or diagnostic data and never reads the clock', () => {
    expect(createMicroDiagnostics(false, () => { throw new Error('Clock must not run'); })).toBeUndefined();
  });
  it.each([1, 5])('reports a final %i-cycle partial and excludes Championship and hashing time', cycles => {
    let now = 0;
    const d = createMicroDiagnostics(true, () => now);
    if (!d) throw new Error('Missing diagnostics');
    now = 3; d.beginPractice();
    for (let k = 1; k <= cycles; k++) { now += 10; d.cycle(k, k * 40, k * 100); }
    d.beginChampionship(); now += 7; d.endChampionship(); now += 50; d.finish();
    expect(d.snapshot()).toMatchObject({ first: null, latest: null,
      partial: { firstCycle: 1, lastCycle: cycles, cycles, msPerCycle: 10, avgPointsPerMatch: 20, avgShotsPerMatch: 50 },
      initializationMs: 3, practiceMs: cycles * 10, championshipMs: 7, finalizationMs: 50, overallMs: 60 + cycles * 10 });
  });
  it('retains first 1–10 and latest 91–100 windows with independent totals', () => {
    let now = 0, points = 0, shots = 0;
    const d = createMicroDiagnostics(true, () => now);
    if (!d) throw new Error('Missing diagnostics');
    d.beginPractice();
    for (let k = 1; k <= 100; k++) { now += k <= 10 ? 10 : 20; points += k <= 10 ? 40 : 80; shots += k <= 10 ? 100 : 200; d.cycle(k, points, shots); }
    expect(d.snapshot()).toMatchObject({ first: { firstCycle: 1, lastCycle: 10, msPerCycle: 10, avgPointsPerMatch: 20, avgShotsPerMatch: 50 },
      latest: { firstCycle: 91, lastCycle: 100, msPerCycle: 20, avgPointsPerMatch: 40, avgShotsPerMatch: 100 }, partial: null });
  });
  it('has identical fixed retained structure at 10 and 100 cycles without arrays/Sets/Maps', () => {
    const d = createMicroDiagnostics(true, () => 0);
    if (!d) throw new Error('Missing diagnostics');
    const footprint = (value: unknown): number => {
      if (value === null || typeof value !== 'object') return 0;
      expect(Array.isArray(value) || value instanceof Set || value instanceof Map).toBe(false);
      return 1 + Object.values(value).reduce<number>((n, v) => n + footprint(v), 0);
    };
    d.beginPractice();
    const match = playTennis(0, () => ({ winner: 0, reason: 'ace', shots: 1 }), undefined, undefined, undefined, undefined, V8_TENNIS_RULES);
    const cycle = (k: number) => {
      d.observeGame('game', 30, 12, false); d.match(match.setScores);
      d.observeGame('game', 30, 12, false); d.match(match.setScores);
      d.cycle(k, k * 2, k * 4);
    };
    for (let k = 1; k <= 10; k++) cycle(k);
    const before = footprint(d);
    for (let k = 11; k <= 100; k++) cycle(k);
    expect(footprint(d)).toBe(before);
    expect(d.snapshot().latest?.lastCycle).toBe(100);
    expect(d.snapshot().first?.lastCycle).toBe(10);
  });
  it('observes below-limit long normal games and ignores observer exceptions without changing scores', () => {
    let games = 0, points = 0, deuces = 0;
    const point = (_s: Side, i: number) => ({ winner: (i % 30 < 28 ? i % 2 : 0) as Side, reason: 'ace' as const, shots: 1 });
    const observer: TennisGameObserver = (kind, p, d, coin) => {
      expect(kind).toBe('game'); expect(p).toBe(30); expect(d).toBe(12); expect(coin).toBe(false);
      games++; points += p; deuces += d;
    };
    const result = playTennis(0, point, undefined, undefined, undefined, observer, V8_TENNIS_RULES);
    expect(games).toBe(12); expect(points).toBe(360); expect(deuces).toBe(144);
    expect(result).toEqual(playTennis(0, point, undefined, undefined, undefined, undefined, V8_TENNIS_RULES));
    expect(result).toEqual(playTennis(0, point, undefined, undefined, undefined, () => { throw new Error('observer failed'); }, V8_TENNIS_RULES));
  });
  it('observes 70-point/33-deuce GAME coins and 66-point tiebreak SET coins', () => {
    let gameCoins = 0, tbCoins = 0;
    playTennis(0, (_s, i) => ({ winner: (i % 2) as Side, reason: 'ace', shots: 1 }), undefined, undefined,
      () => ({ winner: 0, coin: 'heads' }), (kind, p, d, coin) => {
        expect(kind).toBe('game'); expect(p).toBe(70); expect(d).toBe(33); expect(coin).toBe(true); gameCoins++;
      }, V8_TENNIS_RULES);
    expect(gameCoins).toBe(12);
    const result = playTennis(0, s => ({ winner: s, reason: 'ace', shots: 1 }), undefined,
      () => ({ winner: 0, ending: { kind: 'tiebreak-coin', triggerScore: [33, 33], coin: 'heads' } }), undefined,
      (kind, p, d, coin) => { if (kind === 'tiebreak') { expect(p).toBe(66); expect(d).toBe(0); expect(coin).toBe(true); tbCoins++; } }, V8_TENNIS_RULES);
    expect(tbCoins).toBe(2); expect(result.stats.totalPoints).toBe(228);
  });
  it('extracts match totals, commits two-match windows, and excludes pending/Championship observation', () => {
    const d = createMicroDiagnostics(true, () => 0);
    if (!d) throw new Error('Missing diagnostics');
    d.beginPractice();
    for (let k = 1; k <= 100; k++) {
      for (let m = 0; m < 2; m++) {
        d.observeGame('game', k <= 10 ? 30 : 70, k <= 10 ? 12 : 33, k > 10);
        d.observeGame('tiebreak', 66, 0, true);
        d.match([{ games: [7, 6], tiebreak: [33, 33], deadlock: { kind: 'tiebreak-coin', triggerScore: [33, 33], coin: 'heads', winner: 0 },
          ...(k > 10 ? { gameDeadlocks: [{ game: 1, deuceCount: 33, coin: 'heads' as const, winner: 0 as const }] } : {}) }]);
      }
      d.cycle(k, k * 100, k * 200);
    }
    expect(d.snapshot().first).toMatchObject({ matches: 20, avgSetsPerMatch: 1, avgGamesPerMatch: 13, avgTiebreaksPerMatch: 1,
      avgTrueDeucesPerMatch: 12, gameCoins: 0, tiebreakCoins: 20, maxGamePoints: 30, longGames: 20 });
    expect(d.snapshot().latest).toMatchObject({ matches: 20, avgTrueDeucesPerMatch: 33, gameCoins: 20, tiebreakCoins: 20,
      maxGamePoints: 70, longGames: 20, avgPointsPerTiebreak: 66 });
    const before = d.snapshot();
    d.observeGame('game', 30, 12, false);
    expect(d.snapshot().latest).toEqual(before.latest);
    d.beginChampionship(); d.endChampionship(); d.finish();
    expect(d.snapshot().first).toEqual(before.first); expect(d.snapshot().latest).toEqual(before.latest);
  });
});