// Normative Engine v7 contract (docs/runner-contract-v7.md). Synthetic only; no Cloud reads or writes.
import { engineProfile } from '../lib/engine/version';
// Pinned explicitly so a later current-version bump never changes this fixture.
const ENGINE_VERSION = 'tai-engine-v7', TV = 'tai-tennis-v8' as const;
import { RANDOM_VERSION } from '../lib/engine/random';
import { FELT_LANGUAGE_ID } from '../lib/racket/felt';
import { createInitialPlayer } from '../lib/engine/player';
import { selectPointBall, realMatchRunner, initialCheckpoint, runPlacementRound, runTournament, replayCompleted } from '../lib/tournament/placement';
import { V8_TENNIS_RULES, BALL_SCHEDULE_VERSION, GAME_DEADLOCK_COIN_VERSION, TIEBREAK_DEADLOCK_COIN_VERSION, type Side } from '../lib/tournament/types';
import { playTennis, tiebreakDeadlockCoin } from '../lib/tournament/tennis';
import { G5_SEED as G7_SEED, G5_HOPPERS as G7_HOPPERS } from './runner-v5-golden';
export { G7_SEED, G7_HOPPERS };
import { canonical, hashValue } from '../lib/tournament/validation';
import { verifiedPostChampionshipField, freezeChampion } from '../lib/tournament/championship';
import { evaluateExhibition, inputSchema } from '../lib/exhibition/evaluator';
import { v2Championship, SMALL_BASE } from './v2-history';

const IDS = ['practice-main/1/round/1/bucket/1-8/pair/0', 'practice-qualifier/1/round/1/bucket/1-8/pair/0', 'championship/1/round/1/bucket/1-8/pair/0'];
export const pointVectors = () => IDS.map(matchId => ({ matchId, draws: Array.from({ length: 16 }, (_, pointIndex) => {
  const d = selectPointBall(G7_SEED, matchId, pointIndex, G7_HOPPERS);
  return { pointIndex, hopperIndex: d.hopperIndex, ballIndex: d.ballIndex, hopperId: d.hopperId, ballId: d.ballId };
}) }));
export const tiebreakCoinVectors = () => IDS.map(matchId => ({ matchId, sets: [1, 2, 3, 4, 5].map(setNumber => { const c = tiebreakDeadlockCoin(G7_SEED, matchId, setNumber, 33); return { setNumber, winner: c.winner, ending: c.ending }; }) }));
/** Pathological synthetic match: server wins every point → every set reaches 6–6 and a 33–33 tiebreak. */
export function deadlockMatch() {
  const points: number[] = [], coinAfter: number[] = [];
  const r = playTennis(0, (server, i) => { points.push(i); selectPointBall(G7_SEED, IDS[0] ?? 'missing', i, G7_HOPPERS); return { winner: server as Side, reason: 'ace', shots: 1 }; }, undefined,
    set => { coinAfter.push(points.length); return tiebreakDeadlockCoin(G7_SEED, IDS[0] ?? 'missing', set, 33); }, undefined, undefined, V8_TENNIS_RULES);
  return { matchId: IDS[0], sets: r.sets, setScores: r.setScores, totalPoints: r.stats.totalPoints, coinAfterPoints: coinAfter, lastPointIndices: coinAfter.map(n => n - 1) };
}
export async function generateGolden() {
  const h = await v2Championship(2, undefined, ENGINE_VERSION), { chain } = h;
  const input = h.practice, entry = Array.from({ length: input.playerCount }, (_, i) => createInitialPlayer(input.shape, input.birth, input.seed, i));
  const cp = runPlacementRound(initialCheckpoint(input.playerCount), input.playerCount, realMatchRunner(input, entry, TV));
  const resumed = runTournament(input, cp, undefined, TV), full = runTournament(input, undefined, undefined, TV);
  const replay = Array.from({ length: input.playerCount }, (_, i) => createInitialPlayer(input.shape, input.birth, input.seed, i));
  replayCompleted(input, replay, { id: 'replay', status: 'completed', tournamentVersion: TV, checkpoint: full, result: full, resultHash: await hashValue(full) }, 'practice-main/1');
  const field = await verifiedPostChampionshipField(h.view, { practice: h.practice, championship: h.championshipInput });
  const frozen = await freezeChampion(h.view, undefined, async () => field);
  const exhibitionInput = inputSchema.parse({ stage: 'exhibition' as const, hoppers: [{ id: 'e', balls: [1, 2, 3].map(i => ({ id: `e${i}`, stage: 'exhibition' as const, values: Array.from({ length: 100 }, (_, j) => i * (j + 1)) })) }] });
  const before = canonical(h.frozen.player), exhibition = await evaluateExhibition(h.frozen.player, SMALL_BASE.shape, exhibitionInput);
  return {
    scoring: V8_TENNIS_RULES,
    versions: { engine: ENGINE_VERSION, ...engineProfile(ENGINE_VERSION), random: RANDOM_VERSION, felt: FELT_LANGUAGE_ID, gameDeadlockCoin: GAME_DEADLOCK_COIN_VERSION, tiebreakDeadlockCoin: TIEBREAK_DEADLOCK_COIN_VERSION },
    selector: { schedule: BALL_SCHEDULE_VERSION, path: '${matchId}/point/${pointIndex}/random-point-v1', seed: G7_SEED, hopperLengths: G7_HOPPERS.map(h => h.balls.length), vectors: pointVectors() },
    tiebreakDeadlock: { path: '${matchId}/set/${setNumber}/tiebreak-deadlock-coin-v1', shootoutBallsExamined: 0, vectors: tiebreakCoinVectors(), match: deadlockMatch() },
    league: { base: chain.base, populationFingerprint: chain.populationFingerprint, cycles: chain.cycles, championship: h.view.tournament, champion: { ref: h.frozen.ref, fingerprint: h.frozen.fingerprint, player: h.frozen.player } },
    resume: { checkpoint: cp, resultHash: await hashValue(full), resumedHash: await hashValue(resumed), identical: canonical(full) === canonical(resumed), championFingerprint: frozen.fingerprint, championIdentical: frozen.fingerprint === h.frozen.fingerprint },
    exhibition: { result: exhibition, championUnchanged: before === canonical(h.frozen.player) },
  };
}
export const goldenJson = async () => JSON.stringify(await generateGolden(), null, 1) + '\n';
