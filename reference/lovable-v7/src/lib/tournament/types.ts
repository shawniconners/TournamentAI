import type { BirthSpec } from '../engine/player';
import type { FeltShape } from '../racket/felt';
/**
 * v8 (current, Engine v7): v7 with 33/33 caps and first to two sets.
 * v7 (historical, Engine v6): v6 + tiebreak deadlock by seeded set coin at exactly 100–100 (no shootout
 *   Balls, no Felt); the point creating 100–100 is real random-point-v1 play. Recorded as SetScore.deadlock
 *   { kind: 'tiebreak-coin' }.
 * v6 (historical, Engine v5): random-point-v1 competitive selection + Ball-based deadlock shootout.
 * v5 (historical, Engine v3/v4): v4 stateful play (persistent Variables, no stateless cycle detector)
 * plus the game deadlock rule: a normal game reaching TRUE Deuce #100 is stopped immediately and
 * awarded (that game only) by the seeded game-deadlock coin; recorded in SetScore.gameDeadlocks.
 * v4 (historical, Engine v2): stateful, no game deadlock. v1–v3 historical stateless.
 */
export const TAI_TOURNAMENT_VERSION = 'tai-tennis-v8';
export type TournamentVersion = 'tai-tennis-v1' | 'tai-tennis-v2' | 'tai-tennis-v3' | 'tai-tennis-v4' | 'tai-tennis-v5' | 'tai-tennis-v6' | 'tai-tennis-v7' | typeof TAI_TOURNAMENT_VERSION;
export const TOURNAMENT_VERSIONS: readonly TournamentVersion[] = ['tai-tennis-v1', 'tai-tennis-v2', 'tai-tennis-v3', 'tai-tennis-v4', 'tai-tennis-v5', 'tai-tennis-v6', 'tai-tennis-v7', TAI_TOURNAMENT_VERSION];
/** Versions whose per-set deadlock metadata format is current (v3 shape). */
export const PER_SET_DEADLOCK_VERSIONS: readonly string[] = ['tai-tennis-v3', 'tai-tennis-v4', 'tai-tennis-v5', 'tai-tennis-v6', 'tai-tennis-v7', TAI_TOURNAMENT_VERSION];
export const isStatefulTournament = (v: string) => v === 'tai-tennis-v4' || v === 'tai-tennis-v5' || v === 'tai-tennis-v6' || v === 'tai-tennis-v7' || v === TAI_TOURNAMENT_VERSION;
/** Versions that apply (and may record) the Deuce #100 game deadlock. */
export const hasGameDeadlock = (v: string) => v === 'tai-tennis-v5' || v === 'tai-tennis-v6' || v === 'tai-tennis-v7' || v === TAI_TOURNAMENT_VERSION;
/** v7+: 100–100 tiebreak deadlock awards the set by seeded coin; no shootout Balls are examined. */
export const hasTiebreakCoin = (v: string) => v === 'tai-tennis-v7' || v === TAI_TOURNAMENT_VERSION;
/** The tournament rules a League may still execute/read as "current" for its immutable Engine version. */
export const currentTournamentVersionFor = (engineVersion: string): TournamentVersion => engineVersion === 'tai-engine-v1' ? 'tai-tennis-v3' : engineVersion === 'tai-engine-v2' ? 'tai-tennis-v4' : engineVersion === 'tai-engine-v5' ? 'tai-tennis-v6' : engineVersion === 'tai-engine-v6' ? 'tai-tennis-v7' : engineVersion === 'tai-engine-v7' ? TAI_TOURNAMENT_VERSION : 'tai-tennis-v5';
export const BALANCED_BALL_SCHEDULE_VERSION = 'balanced-round-robin-v1';
export const BALL_SCHEDULE_VERSION = 'random-point-v1';
export const ballScheduleVersionFor = (v: TournamentVersion) => v === 'tai-tennis-v6' || v === 'tai-tennis-v7' || v === TAI_TOURNAMENT_VERSION ? BALL_SCHEDULE_VERSION : BALANCED_BALL_SCHEDULE_VERSION;
export const PRACTICE_BALL_SCHEDULE_VERSION = BALL_SCHEDULE_VERSION;
/** Tiebreak score at which the serve-based tiebreak stops and the deadlock shootout begins. */
export const DEADLOCK_TIEBREAK_SCORE = 100;
export const DEADLOCK_COIN_VERSION = 'deadlock-coin-v1';
/** v7 contract stream path: `${matchId}/set/${setNumber}/${TIEBREAK_DEADLOCK_COIN_VERSION}`; 0 = heads = side 0. */
export const TIEBREAK_DEADLOCK_COIN_VERSION = 'tiebreak-deadlock-coin-v1';
/** TRUE deuce count (initial 40-40 = #1) at which a normal game is stopped and coin-decided (v5). */
export const GAME_DEADLOCK_DEUCE = 100 as const;
/** Contract stream path: `${matchId}/set/${setNumber}/game/${gameNumber}/${GAME_DEADLOCK_COIN_VERSION}`; heads = side 0. */
export const GAME_DEADLOCK_COIN_VERSION = 'game-deadlock-coin-v1';
export const TOURNAMENT_IDENTITY = 'practice-main/1';
export type Side = 0 | 1;
export type Pair = [number, number];
export interface PracticeHopper { id: string; balls: { id: string; stage: 'practice'; values: number[] }[] }
export type TournamentStage = 'practice' | 'championship';
export interface TournamentHopper { id: string; balls: { id: string; stage: TournamentStage; values: number[] }[] }
export interface TournamentInput { seed: string; shape: FeltShape; birth: BirthSpec; playerCount: number; hoppers: TournamentHopper[]; stage?: TournamentStage }
export interface PointResult { winner: Side; reason: 'ace' | 'winner' | 'return-error' | 'runtime-error'; shots: number }
export interface PointStats { totalPoints: number; aces: Pair; winners: Pair; returnErrors: Pair; runtimeErrors: Pair; totalShots: number; maxRally: number }
/** v5/v6. `game` is 1-based within the set; `deuceCount` is always GAME_DEADLOCK_DEUCE. */
export interface GameDeadlock { game: number; deuceCount: number; coin: 'heads' | 'tails'; winner: Side }
export interface SetScore { games: Pair; tiebreak: Pair | null; deadlock?: SetDeadlock | undefined; gameDeadlocks?: GameDeadlock[] | undefined }
/** Historical v2 match endings; v3 always ends normally at three sets and records deadlocks per set. */
export type MatchEnding = { kind: 'normal' } | { kind: 'deadlock-shootout'; triggerScore: Pair; ballsExamined: number; winningBallIndex: number; winningHopperId: string; winningBallId: string } | { kind: 'deadlock-coinflip'; triggerScore: Pair; ballsExamined: number; coin: 'heads' | 'tails' };
/** v7 set-only tiebreak coin; never a match ending. */
export type TiebreakCoinDeadlock = { kind: 'tiebreak-coin'; triggerScore: Pair; coin: 'heads' | 'tails' };
export type SetDeadlockEnding = Exclude<MatchEnding, { kind: 'normal' }> | TiebreakCoinDeadlock;
export type SetDeadlock = SetDeadlockEnding & { winner: Side };
export interface ShootoutBall { hopperId: string; ballId: string; values: readonly number[] }
export interface MatchResult { id: string; round: number; interval: Pair; pair: number; players: Pair; toss: 'heads' | 'tails'; firstServer: Side; winner: number; loser: number; sets: Pair; setScores: SetScore[]; stats: PointStats; ending: MatchEnding }
export interface Bucket { start: number; players: number[] }
export interface Checkpoint { completedRound: number; buckets: Bucket[]; matches: MatchResult[] }
export interface TournamentResult extends Checkpoint { ranking: { rank: number; playerIndex: number }[] }
export interface TournamentView { id: string; status: 'running' | 'completed'; tournamentVersion: string; checkpoint: Checkpoint; result: TournamentResult | null; resultHash: string | null }
/** populationFingerprint is the League's recorded Generation 0 fingerprint; the Worker re-verifies it before play. */
export interface PreparedTournament { tournament: TournamentView; input: TournamentInput; populationFingerprint: string }
export type WorkerEvent = { type: 'progress'; round: number; matchesCompleted: number; totalMatches: number } | { type: 'round'; checkpoint: Checkpoint } | { type: 'complete'; result: TournamentResult } | { type: 'error'; error: string };

/** Explicit scoring options: omitted options always preserve historical scorer defaults. */
export interface TennisRules { gameDeuceCap: number; tiebreakCap: number; setsToWin: number }
export const HISTORICAL_TENNIS_RULES: Readonly<TennisRules> = Object.freeze({ gameDeuceCap: 100, tiebreakCap: 100, setsToWin: 3 });
export const V8_TENNIS_RULES: Readonly<TennisRules> = Object.freeze({ gameDeuceCap: 33, tiebreakCap: 33, setsToWin: 2 });
export const tennisRulesFor = (version: string): Readonly<TennisRules> => version === 'tai-tennis-v8' ? V8_TENNIS_RULES : HISTORICAL_TENNIS_RULES;
