// @vitest-environment node
import { describe, expect, it } from 'vitest';
import { stream } from '../lib/engine/random';
import { ENGINE_VERSION, HISTORICAL_ENGINE_VERSIONS, engineProfile } from '../lib/engine/version';
import { MAX_MATCH_POINTS, coinToss, deadlockCoin, gameDeadlockCoin, isDeuce, playTennis, type DeadlockResolver, type GameDeadlockResolver } from '../lib/tournament/tennis';
import { initialCheckpoint, runPlacementRound, type MatchRunner } from '../lib/tournament/placement';
import { validateCheckpoint } from '../lib/tournament/validation';
import { GAME_DEADLOCK_COIN_VERSION, GAME_DEADLOCK_DEUCE, TAI_TOURNAMENT_VERSION, currentTournamentVersionFor, hasGameDeadlock, isStatefulTournament, type PointResult, type Side } from '../lib/tournament/types';

const SEED = '1a'.repeat(16);
const pt = (winner: Side): PointResult => ({ winner, reason: 'return-error', shots: 2 });
const setCoin = (id: string): DeadlockResolver => set => { const c = deadlockCoin(SEED, `${id}/set/${set}`); return { winner: c.winner, ending: { kind: 'deadlock-coinflip', triggerScore: [100, 100], ballsExamined: 0, coin: c.coin } }; };
/** Pathological: point winner alternates forever (P0, P1, P0, ...), so every game reaches endless deuce. */
const alternating = (i: number) => pt((i % 2) as Side);
const alternatingCb = (_server: Side, i: number) => alternating(i);

describe('Engine v3 / tai-tennis-v5 versions', () => {
  it('maps every Engine to its tournament/Champion/Exhibition versions', () => {
    expect(ENGINE_VERSION).toBe('tai-engine-v7'); expect(TAI_TOURNAMENT_VERSION).toBe('tai-tennis-v8');
    expect(HISTORICAL_ENGINE_VERSIONS).toEqual(['tai-engine-v1', 'tai-engine-v2', 'tai-engine-v3', 'tai-engine-v4', 'tai-engine-v5', 'tai-engine-v6']);
    const legacy = { population: 'gen0-v1', reproduction: 'tai-reproduction-v1', initialization: null };
    expect(engineProfile('tai-engine-v1')).toEqual({ tournament: 'tai-tennis-v3', ballSchedule: 'balanced-round-robin-v1', champion: 'champion-v1', exhibition: 'exhibition-v1', ...legacy });
    expect(engineProfile('tai-engine-v2')).toEqual({ tournament: 'tai-tennis-v4', ballSchedule: 'balanced-round-robin-v1', champion: 'champion-v2', exhibition: 'exhibition-v2', ...legacy });
    expect(engineProfile('tai-engine-v3')).toEqual({ tournament: 'tai-tennis-v5', ballSchedule: 'balanced-round-robin-v1', champion: 'champion-v2', exhibition: 'exhibition-v2', ...legacy });
    expect(engineProfile('tai-engine-v4')).toEqual({ tournament: 'tai-tennis-v5', ballSchedule: 'balanced-round-robin-v1', champion: 'champion-v2', exhibition: 'exhibition-v2', population: 'gen0-v2', reproduction: 'tai-reproduction-v2', initialization: 'multi-scale-v1' });
    expect(['tai-engine-v1', 'tai-engine-v2', 'tai-engine-v3'].map(currentTournamentVersionFor)).toEqual(['tai-tennis-v3', 'tai-tennis-v4', 'tai-tennis-v5']);
    expect([isStatefulTournament('tai-tennis-v3'), isStatefulTournament('tai-tennis-v4'), isStatefulTournament('tai-tennis-v5')]).toEqual([false, true, true]);
    expect([hasGameDeadlock('tai-tennis-v4'), hasGameDeadlock('tai-tennis-v5')]).toEqual([false, true]);
    expect([GAME_DEADLOCK_DEUCE, GAME_DEADLOCK_COIN_VERSION]).toEqual([100, 'game-deadlock-coin-v1']);
  });
});

describe('TRUE deuce counting and the Deuce #100 game coin', () => {
  it('1–2: 40-40 is Deuce #1, Advantage back to equality is #2; Advantage/40-30 are not deuce', () => {
    expect([isDeuce([3, 3]), isDeuce([4, 4]), isDeuce([5, 5])]).toEqual([true, true, true]);
    expect([isDeuce([2, 2]), isDeuce([4, 3]), isDeuce([3, 2]), isDeuce([0, 0])]).toEqual([false, false, false, false]);
  });
  it('3–5: #99 does not coin; #100 coins immediately after point 204; no 101st deuce or extra point', () => {
    const log: number[] = [], seen: number[] = [];
    let played = 0;
    const r: GameDeadlockResolver = (set, game) => { log.push(played); return { coin: 'heads', winner: 0 }; };
    // Game 1 only alternates; afterwards the server wins every point so the match ends quickly.
    const t = playTennis(0, (server, i) => { played = i + 1; seen.push(i); return i < 1000 && log.length === 0 ? alternating(i) : pt(server); }, undefined, setCoin('x'), r);
    expect(log[0]).toBe(6 + 2 * 98 + 2); // 3-3 after 6 points (#1), +2 points per later deuce → #100 after 204
    expect(log[0]).toBe(204);
    expect(log.length).toBe(1);
    expect(t.setScores[0]!.gameDeadlocks).toEqual([{ game: 1, deuceCount: 100, coin: 'heads', winner: 0 }]);
    // Point index 204 is the first point of game 2, served by the other Player (normal alternation).
    expect(seen[204]).toBe(204);
  });
  it('service alternation after a coin-decided game is the normal game rotation', () => {
    const servers: Side[] = [];
    let decided = false;
    playTennis(0, (server, i) => { servers.push(server); return !decided ? alternating(i) : pt(server); }, undefined, setCoin('y'), () => { decided = true; return { coin: 'tails', winner: 1 }; });
    expect(servers.slice(0, 204).every(s => s === 0)).toBe(true);
    expect(servers[204]).toBe(1);
  });
  it('6–7: coin stream is the exact documented path; same identity → same coin; pinned vectors per identity', () => {
    for (const [id, set, game] of [['m', 1, 1], ['m', 2, 5], ['practice-main/1/r1/b1/p1', 3, 7]] as const) {
      const w = stream(SEED, `${id}/set/${set}/game/${game}/game-deadlock-coin-v1`).uniformInt(2);
      expect(gameDeadlockCoin(SEED, id, set, game).winner).toBe(w);
      expect(gameDeadlockCoin(SEED, id, set, game)).toEqual(gameDeadlockCoin(SEED, id, set, game));
    }
    const v = (id: string, s: number, g: number) => gameDeadlockCoin(SEED, id, s, g).coin;
    expect([v('m', 1, 1), v('m', 1, 2), v('m', 2, 1), v('practice-main/1/r1/b1/p1', 1, 1), v('practice-main/1/r1/b1/p1', 3, 7)]).toEqual(['heads', 'heads', 'heads', 'tails', 'heads']);
    const many = Array.from({ length: 64 }, (_, g) => gameDeadlockCoin(SEED, 'm', 1, g + 1).winner);
    expect(new Set(many).size).toBe(2); // identity enters the stream
  });
  it('8: the coin awards only the game; the set and match continue normally', () => {
    let first = true;
    const t = playTennis(0, (server, i) => first ? alternating(i) : pt(server), undefined, setCoin('z'), () => { first = false; return { coin: 'tails', winner: 1 }; });
    expect(t.setScores[0]!.gameDeadlocks).toEqual([{ game: 1, deuceCount: 100, coin: 'tails', winner: 1 }]);
    expect(t.setScores.length).toBeGreaterThanOrEqual(3);
    expect(t.sets[0] + t.sets[1]).toBe(t.setScores.length);
    expect(Math.max(...t.sets)).toBe(3);
  });
  it('9: Variables changed by the point creating Deuce #100 persist; the coin never touches state', () => {
    const racket = { variables: [0] };
    let atCoin: number[] = [], coinCalls = 0;
    playTennis(0, (_s, i) => { racket.variables = [i + 1]; return coinCalls === 0 ? alternating(i) : pt(_s); }, undefined, setCoin('v'), () => { coinCalls++; atCoin = racket.variables.slice(); return { coin: 'heads', winner: 0 }; });
    expect(atCoin).toEqual([204]); // the 204th point's state remains at the coin, not rewound
  });
  it('10: tiebreak 100–100 set deadlock unchanged; game coin never used when no game deuces', () => {
    let gameCalls = 0, setCalls = 0;
    const t = playTennis(0, server => pt(server), undefined, n => { setCalls++; return setCoin('t')(n); }, () => { gameCalls++; return { coin: 'heads', winner: 0 }; });
    expect(gameCalls).toBe(0); expect(setCalls).toBe(t.setScores.length);
    for (const s of t.setScores) { expect(s.tiebreak).toEqual([100, 100]); expect(s.gameDeadlocks).toBeUndefined(); }
  });
  it('11: the stateless cycle detector cannot be combined with game deadlock (v5 production never passes a period)', () => {
    expect(() => playTennis(0, alternatingCb, 10n, setCoin('c'), () => ({ coin: 'heads', winner: 0 }))).toThrow(/stateful/);
  });
  it('pathological endless deuce: without the rule hits MAX_MATCH_POINTS; with it resolves in bounded time', () => {
    expect(() => playTennis(0, alternatingCb, undefined, setCoin('p'))).toThrow(/tripwire/);
    const t0 = performance.now();
    const t = playTennis(0, alternatingCb, undefined, setCoin('p'), (s, g) => gameDeadlockCoin(SEED, 'p', s, g));
    expect(performance.now() - t0).toBeLessThan(1000);
    expect(t.stats.totalPoints).toBeLessThan(MAX_MATCH_POINTS / 50);
    for (const s of t.setScores) for (const d of s.gameDeadlocks ?? []) expect(d.deuceCount).toBe(100);
  });
});

describe('saved result contract', () => {
  const runner: MatchRunner = id => {
    const toss = coinToss(SEED, id);
    const r = playTennis(toss.firstServer, alternatingCb, undefined, setCoin(id), (s, g) => gameDeadlockCoin(SEED, id, s, g));
    // MatchRunner set coins must use the real per-set stream for validation:
    return { ...toss, sets: r.sets, setScores: r.setScores, stats: r.stats, ending: r.ending, winner: r.winner, loser: r.winner === 0 ? 1 : 0 };
  };
  const cp = runPlacementRound(initialCheckpoint(2), 2, (id, p) => { const m = runner(id, p); return { ...m, winner: p[m.winner as 0 | 1], loser: p[m.loser as 0 | 1] }; }, undefined, 'practice-main/1');
  it('v5 accepts recorded game deadlocks; v4 and earlier reject them; tampering is rejected', () => {
    const sets = cp.matches[0]!.setScores;
    expect(sets.some(s => (s.gameDeadlocks?.length ?? 0) > 0)).toBe(true);
    expect(() => validateCheckpoint(cp, 2, SEED, 'tai-tennis-v5')).not.toThrow();
    expect(() => validateCheckpoint(cp, 2, SEED, 'tai-tennis-v4')).toThrow(/tai-tennis-v5/);
    const flip = structuredClone(cp), d = flip.matches[0]!.setScores.find(s => s.gameDeadlocks)!.gameDeadlocks![0]!;
    d.coin = d.coin === 'heads' ? 'tails' : 'heads'; d.winner = d.winner === 0 ? 1 : 0;
    expect(() => validateCheckpoint(flip, 2, SEED, 'tai-tennis-v5')).toThrow();
    const bad = structuredClone(cp); (bad.matches[0]!.setScores.find(s => s.gameDeadlocks)!.gameDeadlocks![0]! as { deuceCount: number }).deuceCount = 99;
    expect(() => validateCheckpoint(bad, 2, SEED, 'tai-tennis-v5')).toThrow();
  });
});
