import { createInitialPlayer, assertPlayer, type Player } from '../engine/player';
import { isValidLeaguePlayers } from '../universe/spec';
import { stream } from '../engine/random';
import { feltNum, type FeltRacket } from '../racket/felt';
import { coinToss, deadlockShootout, gameDeadlockCoin, tiebreakDeadlockCoin, type DeadlockResolver, type ShotRunner, playPoint, playTennis } from './tennis';
import { canonical } from './validation';
import { tennisRulesFor, TAI_TOURNAMENT_VERSION, BALL_SCHEDULE_VERSION, TOURNAMENT_IDENTITY, hasGameDeadlock, hasTiebreakCoin, ballScheduleVersionFor, isStatefulTournament, type Checkpoint, type TournamentVersion, type TournamentView, type MatchResult, type TournamentHopper, type TournamentStage, type ShootoutBall, type TournamentInput, type TournamentResult } from './types';
export const placementRounds = (n: number) => { if (!isValidLeaguePlayers(n)) throw new Error('Invalid tournament Player count.'); return Math.log2(n); };
export const totalMatches = (n: number) => n / 2 * placementRounds(n);
/** Exact schedule-position period, not a content-derived approximation: H * lcm(each Hopper length). */
export function practiceSchedulePeriod(hoppers: readonly Pick<TournamentHopper, 'balls'>[]): bigint {
  if (!hoppers.length) throw new Error('A Practice schedule needs at least one Hopper.');
  const gcd = (a: bigint, b: bigint): bigint => { while (b !== 0n) { const remainder = a % b; a = b; b = remainder; } return a; };
  let lcm = 1n;
  for (const hopper of hoppers) {
    if (!Number.isSafeInteger(hopper.balls.length) || hopper.balls.length < 1) throw new Error('Practice Hopper length must be a positive safe integer.');
    const length = BigInt(hopper.balls.length);
    lcm = lcm / gcd(lcm, length) * length;
  }
  return BigInt(hoppers.length) * lcm;
}
export function validateHoppers(hoppers: TournamentHopper[], stage: TournamentStage = 'practice') {
  if (!hoppers.length) throw new Error('Select at least one tournament BallHopper.');
  for (const h of hoppers) if (!h.balls.length || h.balls.some(b => b.stage !== stage || b.values.length !== 100 || b.values.some(v => !Number.isFinite(v)))) throw new Error(`Only nonempty, valid ${stage} Balls are allowed.`);
}
export function ballAt(hoppers: TournamentHopper[], pointIndex: number, stage: TournamentStage = 'practice'): number[] {
  const hopper = hoppers[pointIndex % hoppers.length];
  if (!hopper || !hopper.balls.length) throw new Error('Missing Practice BallHopper.');
  const ball = hopper.balls[Math.floor(pointIndex / hoppers.length) % hopper.balls.length];
  if (!ball || ball.stage !== stage) throw new Error('Sealed stage is forbidden.');
  return ball.values.map(feltNum);
}
/** Independent point stream; uniform Hopper FIRST, then uniform Ball, with replacement.
 * Canonical input arrays are never sorted. Callers validate the entire eligible field once.
 */
export function selectPointBall(seed: string, matchId: string, pointIndex: number, hoppers: TournamentHopper[], stage: TournamentStage = 'practice') {
  if (!Number.isSafeInteger(pointIndex) || pointIndex < 0) throw new Error('Invalid match point index.');
  const rng = stream(seed, `${matchId}/point/${pointIndex}/${BALL_SCHEDULE_VERSION}`);
  if (!hoppers.length) throw new Error('Select at least one tournament BallHopper.');
  const hopperIndex = rng.uniformInt(hoppers.length), hopper = hoppers[hopperIndex];
  if (!hopper || !hopper.balls.length) throw new Error('Missing tournament BallHopper.');
  const ballIndex = rng.uniformInt(hopper.balls.length), ball = hopper.balls[ballIndex];
  if (!ball || ball.stage !== stage) throw new Error('Sealed stage is forbidden.');
  if (ball.values.length !== 100 || ball.values.some(v => !Number.isFinite(v))) throw new Error('Invalid tournament Ball.');
  return { hopperIndex, ballIndex, hopperId: hopper.id, ballId: ball.id, values: ball.values.map(feltNum) };
}
export const randomBallAt = (seed: string, matchId: string, pointIndex: number, hoppers: TournamentHopper[], stage: TournamentStage = 'practice') => selectPointBall(seed, matchId, pointIndex, hoppers, stage).values;
/** Every Practice Ball exactly once: Hoppers in association order, each in stored order. No wrap. */
export function shootoutBalls(hoppers: TournamentHopper[], stage: TournamentStage = 'practice'): ShootoutBall[] {
  return hoppers.flatMap(h => h.balls.map(b => { if (b.stage !== stage) throw new Error('Sealed stage is forbidden.'); return { hopperId: h.id, ballId: b.id, values: b.values }; }));
}
/** Canonical bracket positions: Player index + 1 is its seed, never randomized. */
export function initialCheckpoint(n: number, _seed?: string): Checkpoint {
  placementRounds(n);
  let seeds = [1];
  for (let size = 2; size <= n; size *= 2) seeds = seeds.flatMap(s => [s, size + 1 - s]);
  const players = seeds.map(s => s - 1);
  return { completedRound: 0, buckets: [{ start: 1, players }], matches: [] };
}
export const matchIdentity = (round: number, start: number, end: number, pair: number, identity: string = TOURNAMENT_IDENTITY) => `${identity}/round/${round}/bucket/${start}-${end}/pair/${pair}`;
export type MatchRunner = (id: string, players: [number,number]) => Omit<MatchResult, 'id' | 'round' | 'interval' | 'pair' | 'players'>;
export function runPlacementRound(checkpoint: Checkpoint, n: number, runner: MatchRunner, progress?: (match: MatchResult, completed: number) => void, identity: string = TOURNAMENT_IDENTITY): Checkpoint {
  const round = checkpoint.completedRound + 1;
  if (round > placementRounds(n)) throw new Error('Tournament already complete.');
  const buckets: Checkpoint['buckets'] = [], matches = [...checkpoint.matches];
  for (const bucket of checkpoint.buckets) {
    const half = bucket.players.length / 2, winners: number[] = [], losers: number[] = [], end = bucket.start + bucket.players.length - 1;
    for (let pair = 0; pair < half; pair++) {
      const a = bucket.players[pair*2], b = bucket.players[pair*2+1];
      if (a === undefined || b === undefined) throw new Error('Corrupt placement bucket.');
      const id = matchIdentity(round, bucket.start, end, pair, identity), outcome = runner(id, [a,b]);
      if (outcome.winner === outcome.loser || ![a,b].includes(outcome.winner) || ![a,b].includes(outcome.loser)) throw new Error('Invalid match outcome.');
      const match: MatchResult = { ...outcome, id, round, interval: [bucket.start,end], pair, players: [a,b] };
      winners.push(match.winner); losers.push(match.loser); matches.push(match); progress?.(match, matches.length);
    }
    buckets.push({ start: bucket.start, players: winners }, { start: bucket.start + half, players: losers });
  }
  return { completedRound: round, buckets, matches };
}
export function finalResult(cp: Checkpoint, n: number): TournamentResult {
  if (cp.completedRound !== placementRounds(n) || cp.matches.length !== totalMatches(n) || cp.buckets.some(b => b.players.length !== 1)) throw new Error('Incomplete tournament.');
  return { ...cp, ranking: cp.buckets.map(b => ({ rank: b.start, playerIndex: b.players[0] ?? -1 })) };
}
/**
 * Players are generated once per execution/resume, never serialized. No UI/cloud imports.
 * Stateful versions (tai-tennis-v4/v5/v6, Engine v2+) MUTATE the participants' `racket.variables` after
 * every successful shot: callers own the Player objects and must hand them forward deliberately.
 * Matches run strictly in placement order (round → bucket → pair); within a round every Player
 * appears in exactly one match, so disjoint matches could later run in parallel per round.
 */
/**
 * 100–100 tiebreak resolver by recorded rules. v7: seeded set coin only (never reads shootout Balls,
 * never executes Felt). v3–v6: historical Ball shootout with an independent per-set coin fallback.
 */
export function tiebreakDeadlockResolver(version: TournamentVersion, input: TournamentInput, id: string, rackets: [FeltRacket, FeltRacket], shotRunner?: ShotRunner, flatBalls?: readonly ShootoutBall[]): DeadlockResolver {
  if (hasTiebreakCoin(version)) return setNumber => tiebreakDeadlockCoin(input.seed, id, setNumber, tennisRulesFor(version).tiebreakCap);
  const flat = flatBalls ?? shootoutBalls(input.hoppers, input.stage ?? 'practice'), stateful = isStatefulTournament(version);
  // Independent deterministic coin stream per set; historical v2 used match identity alone.
  return setNumber => deadlockShootout(rackets, input.shape, flat, input.seed, `${id}/set/${setNumber}`, shotRunner, stateful);
}
export function realMatchRunner(input: TournamentInput, participants?: readonly Player[], version: TournamentVersion = TAI_TOURNAMENT_VERSION): MatchRunner {
  const stage = input.stage ?? 'practice', stateful = isStatefulTournament(version), gameDeadlock = hasGameDeadlock(version), random = ballScheduleVersionFor(version) === BALL_SCHEDULE_VERSION;
  validateHoppers(input.hoppers, stage);
  // The exact cycle detector assumes stateless points; persistent Variables invalidate it.
  const schedulePeriod = stateful ? undefined : practiceSchedulePeriod(input.hoppers);
  // Regenerates the League's original Players (they conceptually exist from League creation).
  const flat = hasTiebreakCoin(version) ? undefined : shootoutBalls(input.hoppers, stage);
  const players = participants ?? Array.from({length: input.playerCount}, (_, i) => createInitialPlayer(input.shape, input.birth, input.seed, i));
  if (players.length !== input.playerCount) throw new Error("Participant count mismatch.");
  for (const p of players) assertPlayer(p, input.shape);
  return (id, indices) => {
    const a = players[indices[0]], b = players[indices[1]];
    if (!a || !b) throw new Error('Player index out of bounds.');
    if (a === b) throw new Error('A Player cannot play itself.');
    const toss = coinToss(input.seed, id);
    const result = playTennis(toss.firstServer, (server, pointIndex) => playPoint([a.racket,b.racket], input.shape, random ? randomBallAt(input.seed, id, pointIndex, input.hoppers, stage) : ballAt(input.hoppers, pointIndex, stage), server, undefined, undefined, stateful), schedulePeriod,
      tiebreakDeadlockResolver(version, input, id, [a.racket,b.racket], undefined, flat),
      gameDeadlock ? (setNumber, gameNumber) => gameDeadlockCoin(input.seed, id, setNumber, gameNumber) : undefined, undefined, tennisRulesFor(version));
    return { ...toss, sets: result.sets, setScores: result.setScores, stats: result.stats, ending: result.ending, winner: indices[result.winner], loser: indices[result.winner === 0 ? 1 : 0] };
  };
}
/**
 * Stateful resume: re-executes the first `saved.completedRound` rounds on the given ENTRY-state
 * Players (mutating them) and requires the replay to equal the saved checkpoint exactly. Afterwards
 * the Players hold the exact Variables they had after that round. Stateless versions return `saved`.
 */
export function replayCheckpoint(input: TournamentInput, players: readonly Player[], saved: Checkpoint, identity: string, version: TournamentVersion = TAI_TOURNAMENT_VERSION, runner = realMatchRunner(input, players, version)): Checkpoint {
  if (!isStatefulTournament(version) || saved.completedRound === 0) return saved;
  let cp = initialCheckpoint(input.playerCount);
  while (cp.completedRound < saved.completedRound) cp = runPlacementRound(cp, input.playerCount, runner, undefined, identity);
  if (canonical(cp) !== canonical(saved)) throw new Error('Replayed tournament rounds differ from the saved checkpoint; Player state cannot be restored.');
  return cp;
}
/** Stateful replay of a COMPLETED saved tournament (exact result equality); mutates `players` to post-tournament state. */
export function replayCompleted(input: TournamentInput, players: readonly Player[], view: TournamentView | null, identity: string): TournamentResult {
  if (!view || view.status !== 'completed' || !view.result) throw new Error(`${identity} is not complete.`);
  if (!isStatefulTournament(view.tournamentVersion)) throw new Error(`${identity} uses historical stateless rules; persistent-state replay is unavailable.`);
  const runner = realMatchRunner(input, players, view.tournamentVersion as TournamentVersion);
  let cp = initialCheckpoint(input.playerCount);
  while (cp.completedRound < placementRounds(input.playerCount)) cp = runPlacementRound(cp, input.playerCount, runner, undefined, identity);
  const result = finalResult(cp, input.playerCount);
  if (canonical(result) !== canonical(view.result)) throw new Error(`${identity} replay differs from the saved result; Player state cannot be restored.`);
  return result;
}
/** Convenience full run on fresh Generation 0 (or `players`); stateful resumes replay saved rounds first. */
export function runTournament(input: TournamentInput, checkpoint = initialCheckpoint(input.playerCount,input.seed), players?: readonly Player[], version: TournamentVersion = TAI_TOURNAMENT_VERSION, identity: string = TOURNAMENT_IDENTITY): TournamentResult {
  const field = players ?? Array.from({length: input.playerCount}, (_, i) => createInitialPlayer(input.shape, input.birth, input.seed, i));
  const runner = realMatchRunner(input, field, version); let cp = replayCheckpoint(input, field, checkpoint, identity, version, runner);
  while (cp.completedRound < placementRounds(input.playerCount)) cp = runPlacementRound(cp,input.playerCount,runner,undefined,identity);
  return finalResult(cp,input.playerCount);
}
