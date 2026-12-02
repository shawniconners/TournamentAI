import { z } from 'zod';
import { stream } from '../engine/random';
import { coinToss, deadlockCoin, gameDeadlockCoin, tiebreakDeadlockCoin, setWinner, tiebreakWinner } from './tennis';
import { tennisRulesFor, DEADLOCK_TIEBREAK_SCORE, GAME_DEADLOCK_DEUCE, PER_SET_DEADLOCK_VERSIONS, hasGameDeadlock, hasTiebreakCoin, TAI_TOURNAMENT_VERSION, TOURNAMENT_IDENTITY, type TournamentVersion } from './types';
import { finalResult, initialCheckpoint, placementRounds, runPlacementRound, totalMatches } from './placement';
import type { Checkpoint, MatchResult, TournamentResult } from './types';
const int = z.number().int().nonnegative();
const pair = z.tuple([int,int]);
const trigger = pair.refine(p => p[0] === DEADLOCK_TIEBREAK_SCORE && p[1] === DEADLOCK_TIEBREAK_SCORE, 'Deadlock trigger must be 100–100.');
const endingSchema = z.discriminatedUnion('kind',[
  z.object({ kind: z.literal('normal') }).strict(),
  z.object({ kind: z.literal('deadlock-shootout'), triggerScore: trigger, ballsExamined: z.number().int().positive(), winningBallIndex: int, winningHopperId: z.string().max(100), winningBallId: z.string().max(200) }).strict(),
  z.object({ kind: z.literal('deadlock-coinflip'), triggerScore: trigger, ballsExamined: int, coin: z.enum(['heads','tails']) }).strict(),
]);
const side = z.union([z.literal(0),z.literal(1)]);
const deadlockSchema = z.union([endingSchema.options[1].extend({ winner: side }), endingSchema.options[2].extend({ winner: side }), z.object({ kind: z.literal('tiebreak-coin'), triggerScore: pair, coin: z.enum(['heads','tails']), winner: side }).strict()]);
const gameDeadlockSchema = z.object({ game: z.number().int().positive().max(13), deuceCount: z.number().int().positive(), coin: z.enum(['heads','tails']), winner: z.union([z.literal(0),z.literal(1)]) }).strict();
const matchSchema = z.object({ id: z.string().max(200), round: int, interval: pair, pair: int, players: pair, toss: z.enum(['heads','tails']), firstServer: z.union([z.literal(0),z.literal(1)]), winner: int, loser: int, sets: pair, setScores: z.array(z.object({ games: pair, tiebreak: pair.nullable(), deadlock: deadlockSchema.optional(), gameDeadlocks: z.array(gameDeadlockSchema).min(1).max(13).optional() }).strict()).min(1).max(5), stats: z.object({ totalPoints: int, aces: pair, winners: pair, returnErrors: pair, runtimeErrors: pair, totalShots: int, maxRally: int }).strict(), ending: endingSchema }).strict();
export const checkpointSchema = z.object({ completedRound: int, buckets: z.array(z.object({ start: int, players: z.array(int) }).strict()), matches: z.array(matchSchema) }).strict();
export const resultSchema = checkpointSchema.extend({ ranking: z.array(z.object({ rank: int, playerIndex: int }).strict()) }).strict();
export function canonical(value: unknown): string {
  if (Array.isArray(value)) return `[${value.map(canonical).join(',')}]`;
    if (value && typeof value === 'object') return `{${Object.entries(value).sort(([a],[b]) => a < b ? -1 : a > b ? 1 : 0).map(([k,v]) => `${JSON.stringify(k)}:${canonical(v)}`).join(',')}}`;
  return JSON.stringify(value);
}
export async function hashValue(value: unknown): Promise<string> {
  const bytes = await crypto.subtle.digest('SHA-256',new TextEncoder().encode(canonical(value)));
  return Array.from(new Uint8Array(bytes), b => b.toString(16).padStart(2,'0')).join('');
}
function validateMatch(m: MatchResult, seed: string, version: TournamentVersion) {
  const rules = tennisRulesFor(version);
  const toss = coinToss(seed,m.id);
  if (m.toss !== toss.toss || m.firstServer !== toss.firstServer) throw new Error('Coin toss does not match replay stream.');
  const sets: [number,number] = [0,0], deadlock = m.ending.kind !== 'normal';
  if (version !== 'tai-tennis-v2' && deadlock) throw new Error('Match-level deadlocks are historical v2 only.');
  if (!PER_SET_DEADLOCK_VERSIONS.includes(version) && m.setScores.some(s => s.deadlock)) throw new Error('Per-set deadlocks require v3 or later.');
  // v7 resolves every 100–100 tiebreak by set coin; older rules never record it.
  if (m.setScores.some(s => s.deadlock && (s.deadlock.kind === 'tiebreak-coin') !== hasTiebreakCoin(version))) throw new Error('Tiebreak deadlock kind does not match recorded rules.');
  if (m.ending.kind === 'deadlock-shootout' && m.ending.winningBallIndex !== m.ending.ballsExamined-1) throw new Error('Invalid shootout record.');
  if (m.ending.kind === 'deadlock-coinflip' && m.ending.coin !== deadlockCoin(seed,m.id).coin) throw new Error('Deadlock coin does not match replay stream.');
  const scored = deadlock ? m.setScores.slice(0,-1) : m.setScores;
  if (deadlock) {
    const last = m.setScores[m.setScores.length-1];
    if (!last || last.games[0] !== 6 || last.games[1] !== 6 || !last.tiebreak || last.tiebreak[0] !== DEADLOCK_TIEBREAK_SCORE || last.tiebreak[1] !== DEADLOCK_TIEBREAK_SCORE) throw new Error('Deadlock requires a 6–6 set with a 100–100 tiebreak.');
  }
  if (!hasGameDeadlock(version) && m.setScores.some(s => s.gameDeadlocks)) throw new Error('Game deadlocks require tai-tennis-v5.');
  for (const [index,s] of m.setScores.entries()) {
    if (!s.gameDeadlocks) continue;
    const normalGames = s.games[0] + s.games[1] - (s.tiebreak ? 1 : 0);
    let last = 0;
    for (const g of s.gameDeadlocks) {
      if (g.deuceCount !== rules.gameDeuceCap) throw new Error('Game deuce cap does not match recorded rules.');
      if (g.game <= last || g.game > normalGames) throw new Error('Invalid game deadlock position.');
      const c = gameDeadlockCoin(seed, m.id, index+1, g.game);
      if (c.coin !== g.coin || c.winner !== g.winner) throw new Error('Invalid game deadlock coin.');
      last = g.game;
    }
  }
  for (const [index,s] of scored.entries()) {
    if (sets.some(v => v === rules.setsToWin)) throw new Error('Sets after match completion.');
    let w;
    if (s.deadlock) {
      const d = s.deadlock; w = d.winner;
      if (!s.tiebreak || s.tiebreak[0] !== rules.tiebreakCap || s.tiebreak[1] !== rules.tiebreakCap || d.triggerScore[0] !== rules.tiebreakCap || d.triggerScore[1] !== rules.tiebreakCap || s.games[w] !== 7 || s.games[w === 0 ? 1 : 0] !== 6) throw new Error('Invalid deadlocked set score.');
      if (d.kind === 'deadlock-shootout' && d.winningBallIndex !== d.ballsExamined-1) throw new Error('Invalid shootout record.');
      if (d.kind === 'tiebreak-coin') {
        const c = tiebreakDeadlockCoin(seed, m.id, index+1, rules.tiebreakCap);
        if (c.ending.kind !== 'tiebreak-coin' || c.ending.coin !== d.coin || c.winner !== w) throw new Error('Invalid tiebreak deadlock coin.');
      }
      if (d.kind === 'deadlock-coinflip') {
        const c = deadlockCoin(seed,`${m.id}/set/${index+1}`);
        if (c.coin !== d.coin || c.winner !== w) throw new Error('Invalid per-set deadlock coin.');
      }
    } else if (s.tiebreak) {
      w = tiebreakWinner(s.tiebreak);
      if (w === null || s.games[w] !== 7 || s.games[w === 0 ? 1 : 0] !== 6 || s.tiebreak[w] !== Math.max(7,s.tiebreak[w === 0 ? 1 : 0]+2)) throw new Error('Invalid tiebreak score.');
    } else {
      w = setWinner(s.games);
      if (w === null || s.games[w] !== Math.max(6,s.games[w === 0 ? 1 : 0]+2) || s.games[w] > 7 || s.games[w === 0 ? 1 : 0] > 5) throw new Error('Invalid set score.');
    }
    sets[w]++;
  }
  if (deadlock && sets.some(v => v === rules.setsToWin)) throw new Error('Deadlock after match completion.');
  if (deadlock && m.ending.kind === 'deadlock-coinflip' && m.winner !== m.players[deadlockCoin(seed,m.id).winner]) throw new Error('Invalid deadlock coin winner.');
  const w = deadlock ? (m.winner === m.players[0] ? 0 : m.winner === m.players[1] ? 1 : null) : sets[0] === rules.setsToWin ? 0 : sets[1] === rules.setsToWin ? 1 : null;
  if (w === null || canonical(sets) !== canonical(m.sets) || m.winner !== m.players[w] || m.loser !== m.players[w === 0 ? 1 : 0]) throw new Error('Invalid match winner.');
  const st = m.stats, outcomes = [...st.aces,...st.winners,...st.returnErrors,...st.runtimeErrors].reduce((a,b)=>a+b,0);
  const minPoints = m.setScores.reduce((sum,s) => sum + (s.games[0]+s.games[1]-(s.tiebreak && !(deadlock && s === m.setScores[m.setScores.length-1]) ? 1 : 0))*4 + (s.tiebreak ? s.tiebreak[0]+s.tiebreak[1] : 0) + (s.gameDeadlocks?.length ?? 0)*(6 + 2*(rules.gameDeuceCap-1) - 4),0);
  if (outcomes !== st.totalPoints || st.totalPoints < minPoints || st.totalShots < st.totalPoints || st.maxRally < 1 || st.maxRally > st.totalShots || st.maxRally > 100000) throw new Error('Invalid aggregate point statistics.');
}
/** Read-only compatibility for checkpoints created before canonical seeding; never used for new starts. */
function historicalInitialCheckpoint(n: number, seed: string): Checkpoint {
  const players = Array.from({ length: n }, (_, i) => i), rng = stream(seed, `${TOURNAMENT_IDENTITY}/seeding`);
  for (let i = n - 1; i > 0; i--) {
    const j = rng.uniformInt(i + 1), a = players[i], b = players[j];
    if (a === undefined || b === undefined) throw new Error('Invalid historical seeding.');
    players[i] = b; players[j] = a;
  }
  return { completedRound: 0, buckets: [{ start: 1, players }], matches: [] };
}
/** Replay canonical or exact historical placement, validating every match and bucket without re-executing tennis. */
export function validateCheckpoint(value: unknown, n: number, seed: string, version: TournamentVersion = TAI_TOURNAMENT_VERSION, identity: string = TOURNAMENT_IDENTITY): Checkpoint {
  const cp = checkpointSchema.parse(value);
  if (cp.completedRound > placementRounds(n) || cp.matches.length !== n/2*cp.completedRound) throw new Error('Invalid checkpoint round/match count.');
  let expected = initialCheckpoint(n,seed);
  const initialPlayers = cp.completedRound === 0 ? cp.buckets[0]?.players : cp.matches.slice(0, n / 2).flatMap(m => m.players);
  if (canonical(initialPlayers) !== canonical(expected.buckets[0]?.players)) {
    if (identity !== TOURNAMENT_IDENTITY) throw new Error("Invalid qualifier bracket positions.");
    expected = historicalInitialCheckpoint(n, seed);
    if (canonical(initialPlayers) !== canonical(expected.buckets[0]?.players)) throw new Error('Invalid initial bracket positions.');
  }
  for (let round = 1; round <= cp.completedRound; round++) {
    let cursor = (round-1)*n/2;
    expected = runPlacementRound(expected,n,(id,players) => {
      const m = cp.matches[cursor++];
      if (!m || m.id !== id || canonical(m.players) !== canonical(players)) throw new Error('Invalid match identity/Players.');
      validateMatch(m,seed,version); return m;
    }, undefined, identity);
  }
  if (canonical(cp) !== canonical(expected)) throw new Error('Checkpoint is not the exact placement permutation.');
  return cp;
}
export function validateAdvance(previous: Checkpoint, value: unknown, n: number, seed: string, version: TournamentVersion = TAI_TOURNAMENT_VERSION, identity: string = TOURNAMENT_IDENTITY) {
  const cp = validateCheckpoint(value,n,seed,version,identity);
  if (cp.completedRound !== previous.completedRound+1 || canonical(cp.matches.slice(0,previous.matches.length)) !== canonical(previous.matches)) throw new Error('Checkpoint must advance exactly one complete round.');
  let cursor = 0;
  const expected = runPlacementRound(previous, n, (id, players) => {
    const match = cp.matches[previous.matches.length + cursor++];
    if (!match) throw new Error('Missing checkpoint match.');
    if (match.id !== id || canonical(match.players) !== canonical(players)) throw new Error('Checkpoint cannot change its initial bracket.');
    return match;
  }, undefined, identity);
  if (canonical(cp) !== canonical(expected)) throw new Error('Checkpoint cannot change its initial bracket.');
  return cp;
}
/**
 * Coarse checkpoint policy: validates an advance of ONE OR MORE complete placement rounds by
 * deterministically re-deriving every bracket/pairing from `previous` (scores are validated by
 * validateCheckpoint). Equivalent to chaining validateAdvance round by round.
 */
export function validateAdvanceRounds(previous: Checkpoint, value: unknown, n: number, seed: string, version: TournamentVersion = TAI_TOURNAMENT_VERSION, identity: string = TOURNAMENT_IDENTITY) {
  const cp = validateCheckpoint(value,n,seed,version,identity);
  if (cp.completedRound <= previous.completedRound || canonical(cp.matches.slice(0,previous.matches.length)) !== canonical(previous.matches)) throw new Error('Checkpoint must advance complete rounds from the saved checkpoint.');
  return advanceSequence(previous, cp, n, identity).at(-1) as Checkpoint;
}
/**
 * Ordered complete-round checkpoints previous+1 … value, each deterministically re-derived from the
 * one before. The database batch RPC applies them one round at a time (its trigger enforces +1).
 */
export function validateAdvanceSequence(previous: Checkpoint, value: unknown, n: number, seed: string, version: TournamentVersion = TAI_TOURNAMENT_VERSION, identity: string = TOURNAMENT_IDENTITY): Checkpoint[] {
  const cp = validateCheckpoint(value,n,seed,version,identity);
  if (cp.completedRound <= previous.completedRound || canonical(cp.matches.slice(0,previous.matches.length)) !== canonical(previous.matches)) throw new Error('Checkpoint must advance complete rounds from the saved checkpoint.');
  return advanceSequence(previous, cp, n, identity);
}
function advanceSequence(previous: Checkpoint, cp: Checkpoint, n: number, identity: string): Checkpoint[] {
  const out: Checkpoint[] = [];
  let expected = previous, cursor = previous.matches.length;
  while (expected.completedRound < cp.completedRound) {
    expected = runPlacementRound(expected, n, (id, players) => {
      const match = cp.matches[cursor++];
      if (!match) throw new Error('Missing checkpoint match.');
      if (match.id !== id || canonical(match.players) !== canonical(players)) throw new Error('Checkpoint cannot change its initial bracket.');
      return match;
    }, undefined, identity);
    out.push(expected);
  }
  if (canonical(cp) !== canonical(expected)) throw new Error('Checkpoint cannot change its initial bracket.');
  return out;
}
export function validateResult(value: unknown, checkpoint: Checkpoint, n: number, seed: string, version: TournamentVersion = TAI_TOURNAMENT_VERSION, identity: string = TOURNAMENT_IDENTITY): TournamentResult {
  const result = resultSchema.parse(value), { ranking, ...cp } = result;
  validateCheckpoint(cp,n,seed,version,identity);
  if (cp.completedRound !== placementRounds(n) || cp.matches.length !== totalMatches(n) || canonical(cp) !== canonical(checkpoint) || canonical(ranking) !== canonical(finalResult(cp,n).ranking)) throw new Error('Invalid final ranking.');
  return result;
}
