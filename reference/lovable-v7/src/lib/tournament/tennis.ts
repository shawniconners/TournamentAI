import { executeFeltShot, feltNum, type FeltRacket, type FeltShape } from '../racket/felt';
import { stream } from '../engine/random';
import { HISTORICAL_TENNIS_RULES, type TennisRules, DEADLOCK_COIN_VERSION, DEADLOCK_TIEBREAK_SCORE, TIEBREAK_DEADLOCK_COIN_VERSION, type SetDeadlockEnding, GAME_DEADLOCK_COIN_VERSION, GAME_DEADLOCK_DEUCE, type GameDeadlock, type MatchEnding, type Pair, type PointResult, type PointStats, type SetScore, type ShootoutBall, type Side } from './types';
export const MAX_RALLY_SHOTS = 100_000;
/** Deterministic schedules can produce endless deuce; abort, never award an invented winner. */
export const MAX_MATCH_POINTS = 1_000_000; // v5 bounds game deuce at #100; this stays a global tripwire.
/** Memory bound only; exceeding it disables exact tracking, never changes scoring. */
export const MAX_CYCLE_STATES = 100_000;
const other = (s: Side): Side => s === 0 ? 1 : 0;
export type ShotRunner = (r: FeltRacket, s: FeltShape, visible: readonly number[], prev: number, vars: readonly number[]) => { variables: number[]; shot: number };
/**
 * One rally. `persist` (Engine v2+): each successful shot's Variables become that Player's current
 * `racket.variables` immediately (whole-array replace), so state carries into later shots, points,
 * matches and phases. Failed/invalid shots never write. Without `persist` (historical v1/stateless
 * callers) the Players' Variables are copied at point start and discarded at point end.
 */
export function playPoint(rackets: [FeltRacket, FeltRacket], shape: FeltShape, values: readonly number[], server: Side, shotRunner: ShotRunner = executeFeltShot, limit = MAX_RALLY_SHOTS, persist = false): PointResult {
  if (values.length !== 100 || values.some(v => !Number.isFinite(v))) throw new Error('Invalid tournament Ball.');
  const visible = values.slice(0, 99).map(feltNum), target = feltNum(values[99] ?? NaN);
  const vars = rackets.map(r => r.variables.map(feltNum));
  let side = server, previous = 0, previousError = Infinity;
  for (let shots = 1; shots <= limit; shots++) {
    let shot: number;
    try {
      const racket = rackets[side], state = vars[side];
      if (!racket || !state) throw new Error('Missing Player state.');
      const out = shotRunner(racket, shape, visible, previous, state);
      if (!Number.isFinite(out.shot) || out.variables.length !== shape.variables || out.variables.some(v => !Number.isFinite(v))) throw new Error('Invalid shot output.');
      vars[side] = out.variables.map(feltNum); shot = feltNum(out.shot);
      if (persist) racket.variables = vars[side]!.slice();
    } catch { return { winner: other(side), reason: 'runtime-error', shots }; }
    const error = Math.abs(shot - target);
    if (shot === target) return { winner: side, reason: shots === 1 ? 'ace' : 'winner', shots };
    if (shots > 1 && error >= previousError) return { winner: other(side), reason: 'return-error', shots };
    previous = shot; previousError = error; side = other(side);
  }
  throw new Error('Rally correctness tripwire reached; tournament aborted.');
}
/**
 * One serverless shootout shot: PreviousShot 0 from the Player's CURRENT Variables (birth values for
 * historical stateless versions). `persist` (Engine v2+) writes the successful shot's Variables back.
 * null = invalid output/runtime error (never writes).
 */
function freshShotError(racket: FeltRacket, shape: FeltShape, visible: readonly number[], target: number, shotRunner: ShotRunner, persist: boolean): number | null {
  try {
    const out = shotRunner(racket, shape, visible, 0, racket.variables.map(feltNum));
    if (!Number.isFinite(out.shot) || out.variables.length !== shape.variables || out.variables.some(v => !Number.isFinite(v))) return null;
    if (persist) racket.variables = out.variables.map(feltNum);
    const error = Math.abs(feltNum(out.shot) - target);
    return Number.isFinite(error) ? error : null;
  } catch { return null; }
}
export type DeadlockResolver = (setNumber: number) => { winner: Side; ending: SetDeadlockEnding };
/**
 * Serverless deadlock shootout: both Players shoot the SAME Ball; smaller absolute error wins the SET.
 * Exact ties (or both invalid) advance; one invalid loses. Every Practice Ball is examined at most once,
 * then a versioned seeded coin from League seed + match identity decides.
 */
export function deadlockShootout(rackets: [FeltRacket, FeltRacket], shape: FeltShape, balls: readonly ShootoutBall[], seed: string, matchId: string, shotRunner: ShotRunner = executeFeltShot, persist = false): { winner: Side; ending: Exclude<MatchEnding, { kind: 'normal' }> } {
  const triggerScore: Pair = [DEADLOCK_TIEBREAK_SCORE, DEADLOCK_TIEBREAK_SCORE];
  for (let i = 0; i < balls.length; i++) {
    const ball = balls[i];
    if (!ball) throw new Error('Missing shootout Ball.');
    if (ball.values.length !== 100 || ball.values.some(v => !Number.isFinite(v))) throw new Error('Invalid tournament Ball.');
    const visible = ball.values.slice(0, 99).map(feltNum), target = feltNum(ball.values[99] ?? NaN);
    const a = freshShotError(rackets[0], shape, visible, target, shotRunner, persist), b = freshShotError(rackets[1], shape, visible, target, shotRunner, persist);
    let winner: Side | null = null;
    if (a !== null && b === null) winner = 0; else if (a === null && b !== null) winner = 1;
    else if (a !== null && b !== null && a !== b) winner = a < b ? 0 : 1;
    if (winner !== null) return { winner, ending: { kind: 'deadlock-shootout', triggerScore, ballsExamined: i + 1, winningBallIndex: i, winningHopperId: ball.hopperId, winningBallId: ball.ballId } };
  }
  const c = deadlockCoin(seed, matchId);
  return { winner: c.winner, ending: { kind: 'deadlock-coinflip', triggerScore, ballsExamined: balls.length, coin: c.coin } };
}
export function deadlockCoin(seed: string, matchId: string): { coin: 'heads' | 'tails'; winner: Side } {
  const winner = stream(seed, `${matchId}/${DEADLOCK_COIN_VERSION}`).uniformInt(2) as Side;
  return { coin: winner === 0 ? 'heads' : 'tails', winner };
}
/**
 * v7 tiebreak deadlock: contract stream(seed, `${matchId}/set/${setNumber}/tiebreak-deadlock-coin-v1`).uniformInt(2);
 * 0 = heads = side 0. Pure: no Ball, no Felt, no Player state, independent of the random-point-v1 streams.
 */
export function tiebreakDeadlockCoin(seed: string, matchId: string, setNumber: number, threshold = DEADLOCK_TIEBREAK_SCORE): { winner: Side; ending: SetDeadlockEnding } {
  const winner = stream(seed, `${matchId}/set/${setNumber}/${TIEBREAK_DEADLOCK_COIN_VERSION}`).uniformInt(2) as Side;
  return { winner, ending: { kind: 'tiebreak-coin', triggerScore: [threshold, threshold], coin: winner === 0 ? 'heads' : 'tails' } };
}
/** Contract: stream(seed, `${matchId}/set/${setNumber}/game/${gameNumber}/game-deadlock-coin-v1`).uniformInt(2); 0 = heads = side 0. */
export function gameDeadlockCoin(seed: string, matchId: string, setNumber: number, gameNumber: number): { coin: 'heads' | 'tails'; winner: Side } {
  const winner = stream(seed, `${matchId}/set/${setNumber}/game/${gameNumber}/${GAME_DEADLOCK_COIN_VERSION}`).uniformInt(2) as Side;
  return { coin: winner === 0 ? 'heads' : 'tails', winner };
}
export type GameDeadlockResolver = (setNumber: number, gameNumber: number) => { coin: 'heads' | 'tails'; winner: Side };
/** Optional scalar-only observation after scoring; never passed mutable scoring state. */
export type TennisGameObserver = (kind: 'game' | 'tiebreak', points: number, trueDeuces: number, coin: boolean) => void;
/** TRUE deuce test after a played point: equality at/above 40-40 (3-3 = #1, 4-4 = #2, ...). */
export const isDeuce = (points: Pair) => points[0] === points[1] && points[0] >= 3;
export function gameWinner(points: Pair): Side | null {
  if (points[0] >= 4 && points[0] - points[1] >= 2) return 0;
  if (points[1] >= 4 && points[1] - points[0] >= 2) return 1;
  return null;
}
export function gameScore(points: Pair): [string, string] {
  if (points[0] >= 3 && points[1] >= 3) return points[0] === points[1] ? ['Deuce', 'Deuce'] : points[0] > points[1] ? ['Advantage', '40'] : ['40', 'Advantage'];
  const labels = ['Love', '15', '30', '40'];
  return [labels[Math.min(3, points[0])] ?? '40', labels[Math.min(3, points[1])] ?? '40'];
}
export function setWinner(games: Pair): Side | null {
  if (games[0] >= 6 && games[0] - games[1] >= 2) return 0;
  if (games[1] >= 6 && games[1] - games[0] >= 2) return 1;
  return null;
}
export function tiebreakWinner(points: Pair): Side | null {
  if (points[0] >= 7 && points[0] - points[1] >= 2) return 0;
  if (points[1] >= 7 && points[1] - points[0] >= 2) return 1;
  return null;
}
export function tiebreakServer(pointIndex: number, first: Side): Side {
  return pointIndex === 0 || Math.floor((pointIndex - 1) / 2) % 2 === 1 ? first : other(first);
}
export function coinToss(seed: string, matchId: string): { toss: 'heads' | 'tails'; firstServer: Side } {
  const firstServer = stream(seed, `${matchId}/coin`).uniformInt(2) as Side;
  return { toss: firstServer === 0 ? 'heads' : 'tails', firstServer };
}
export function emptyStats(): PointStats { return { totalPoints: 0, aces: [0,0], winners: [0,0], returnErrors: [0,0], runtimeErrors: [0,0], totalShots: 0, maxRally: 0 }; }
/**
 * Service order never resets between sets. Exact tracking is opt-in: the caller guarantees
 * point outcomes depend ONLY on fixed Players, server and pointIndex modulo schedulePeriod.
 * Arbitrary callbacks without that guarantee retain the existing point-limit guard.
 * The guarantee holds only for stateless (historical v1–v3) points. Engine v2+ (tai-tennis-v4/v5/v6)
 * Players carry persistent Variables, so production v4/v5/v6 play never passes a schedulePeriod.
 * `gameDeadlock` (v5/v6): a normal game reaching TRUE Deuce #100 ends immediately by that coin;
 * service then alternates exactly like any completed game.
 */
export function playTennis(firstServer: Side, point: (server: Side, pointIndex: number) => PointResult, schedulePeriod?: bigint, deadlock?: DeadlockResolver, gameDeadlock?: GameDeadlockResolver, observer?: TennisGameObserver, rules: Readonly<TennisRules> = HISTORICAL_TENNIS_RULES) {
  if (gameDeadlock && schedulePeriod !== undefined) throw new Error('Game deadlock rules are stateful; the stateless cycle detector cannot be combined with them.');
  if (schedulePeriod !== undefined && schedulePeriod < 1n) throw new Error('Schedule period must be positive.');
  const sets: Pair = [0,0], setScores: SetScore[] = [], stats = emptyStats();
  let seen: Set<string> | undefined = schedulePeriod !== undefined && schedulePeriod <= BigInt(MAX_CYCLE_STATES) ? new Set() : undefined;
  const boundary = (games: Pair, points: Pair, mode: 'game' | 'tiebreak', serving: Side, first: Side) => {
    if (!seen || schedulePeriod === undefined) return;
    // Above deuce / tiebreak threshold, only the margin affects future scoring.
    // Preserve raw scores below the threshold so 0–0 cannot alias 40–40 or 6–6.
    // With a deadlock resolver, tiebreak totals are bounded by 100–100, so raw scores are future-determining.
    const threshold = mode === 'game' ? 3 : 6;
    const subtract = mode === 'tiebreak' && deadlock ? 0 : Math.max(0, Math.min(points[0], points[1]) - threshold);
    const score = [points[0] - subtract, points[1] - subtract];
    const tbCount = points[0] + points[1];
    // Tiebreak point one is special; subsequently preserve BOTH halves of each serving pair.
    const phase = mode === 'tiebreak' ? (tbCount === 0 ? 'first' : String((tbCount - 1) % 4)) : '-';
    const position = BigInt(stats.totalPoints) % schedulePeriod;
    const key = `${sets[0]},${sets[1]}|${games[0]},${games[1]}|${mode}|${score[0]},${score[1]}|${serving}|${first}|${phase}|${position}`;
    if (seen.has(key)) throw new Error('Exact point-boundary scoring cycle detected; tournament aborted without a winner.');
    if (seen.size >= MAX_CYCLE_STATES) { seen.clear(); seen = undefined; return; }
    seen.add(key);
  };
  let server = firstServer;
  const ending: MatchEnding = { kind: 'normal' };
  const nextPoint = (s: Side) => {
    if (stats.totalPoints >= MAX_MATCH_POINTS) throw new Error('Match scoring correctness tripwire reached (endless deuce/tiebreak); tournament aborted.');
    const p = point(s, stats.totalPoints);
    stats.totalPoints++; stats.totalShots += p.shots; stats.maxRally = Math.max(stats.maxRally, p.shots);
    if (p.reason === 'ace') stats.aces[p.winner]++;
    if (p.reason === 'winner') stats.winners[p.winner]++;
    if (p.reason === 'return-error') stats.returnErrors[other(p.winner)]++;
    if (p.reason === 'runtime-error') stats.runtimeErrors[other(p.winner)]++;
    return p.winner;
  };
  while (sets[0] < rules.setsToWin && sets[1] < rules.setsToWin) {
    const games: Pair = [0,0]; let tb: Pair | null = null, winner: Side | null = null;
    let resolution: SetScore['deadlock'];
    const gameDeadlocks: GameDeadlock[] = [];
    while (winner === null) {
      if (games[0] === 6 && games[1] === 6) {
        tb = [0,0]; const first = server;
        let tw: Side | null = null;
        while (tw === null) {
          const serving = tiebreakServer(tb[0] + tb[1], first);
          boundary(games, tb, 'tiebreak', serving, first);
          tb[nextPoint(serving)]++; tw = tiebreakWinner(tb);
          if (tw === null && deadlock && tb[0] === rules.tiebreakCap && tb[1] === rules.tiebreakCap) {
            const r = deadlock(setScores.length + 1);
            resolution = { ...r.ending, winner: r.winner }; tw = r.winner;
          }
        }
        games[tw]++; winner = tw; server = other(first);
        if (observer) { try { observer('tiebreak', tb[0] + tb[1], 0, resolution?.kind === 'tiebreak-coin'); } catch { /* Observation failure must never change play. */ } }
      } else {
        const points: Pair = [0,0]; let gw: Side | null = null, deuces = 0;
        while (gw === null) {
          boundary(games, points, 'game', server, server);
          points[nextPoint(server)]++; gw = gameWinner(points);
          if (gw === null && isDeuce(points)) deuces++;
          // v5: the point creating TRUE Deuce #100 is real play; the coin executes no Felt.
          if (gw === null && gameDeadlock && deuces === rules.gameDeuceCap) {
            const game = games[0] + games[1] + 1, c = gameDeadlock(setScores.length + 1, game);
            gameDeadlocks.push({ game, deuceCount: rules.gameDeuceCap, coin: c.coin, winner: c.winner }); gw = c.winner;
          }
        }
        games[gw]++; server = other(server); winner = setWinner(games);
        if (observer) { try { observer('game', points[0] + points[1], deuces, Boolean(gameDeadlock) && deuces === rules.gameDeuceCap); } catch { /* Observation failure must never change play. */ } }
      }
    }
    sets[winner]++; setScores.push({ games, tiebreak: tb, ...(resolution ? { deadlock: resolution } : {}), ...(gameDeadlocks.length ? { gameDeadlocks } : {}) });
  }
  return { winner: (sets[0] === rules.setsToWin ? 0 : 1) as Side, sets, setScores, stats, ending };
}
