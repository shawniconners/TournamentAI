// Normative Engine v5 contract. Synthetic only; no Cloud reads or writes.
import { engineProfile } from '../lib/engine/version';
// Frozen historical contract: pinned explicitly so current-version bumps never change this fixture.
const ENGINE_VERSION = 'tai-engine-v5', TV = 'tai-tennis-v6' as const;
import { RANDOM_VERSION } from '../lib/engine/random';
import { FELT_LANGUAGE_ID } from '../lib/racket/felt';
import { createInitialPlayer } from '../lib/engine/player';
import { selectPointBall, realMatchRunner, initialCheckpoint, runPlacementRound, runTournament, replayCompleted } from '../lib/tournament/placement';
import { BALL_SCHEDULE_VERSION, GAME_DEADLOCK_COIN_VERSION, DEADLOCK_COIN_VERSION, type TournamentHopper } from '../lib/tournament/types';
import { canonical, hashValue } from '../lib/tournament/validation';
import { verifiedPostChampionshipField, freezeChampion } from '../lib/tournament/championship';
import { evaluateExhibition, inputSchema } from '../lib/exhibition/evaluator';
import { v2Championship, SMALL_BASE } from './v2-history';

export const G5_SEED = '0123456789abcdef0123456789abcdef';
export const G5_HOPPERS: TournamentHopper[] = [
  { id: 'small', balls: [{ id: 's0', stage: 'practice', values: Array(100).fill(0.1) }] },
  { id: 'large', balls: Array.from({ length: 5 }, (_, i) => ({ id: `l${i}`, stage: 'practice' as const, values: Array(100).fill(i + 1) })) },
];
export const pointVectors = () => ['practice-main/1/round/1/bucket/1-8/pair/0', 'practice-qualifier/1/round/1/bucket/1-8/pair/0', 'championship/1/round/1/bucket/1-8/pair/0'].map(matchId => ({ matchId, draws: Array.from({ length: 16 }, (_, pointIndex) => {
  const d = selectPointBall(G5_SEED, matchId, pointIndex, G5_HOPPERS);
  return { pointIndex, hopperIndex: d.hopperIndex, ballIndex: d.ballIndex, hopperId: d.hopperId, ballId: d.ballId };
}) }));
export async function generateGolden() {
  const h = await v2Championship(2, undefined, ENGINE_VERSION), { chain } = h;
  const input = h.practice, entry = Array.from({ length: input.playerCount }, (_, i) => createInitialPlayer(input.shape, input.birth, input.seed, i));
  const cp = runPlacementRound(initialCheckpoint(input.playerCount), input.playerCount, realMatchRunner(input, entry, TV));
  const resumed = runTournament(input, cp, undefined, TV), full = runTournament(input, undefined, undefined, TV);
  const replay = Array.from({ length: input.playerCount }, (_, i) => createInitialPlayer(input.shape, input.birth, input.seed, i));
  replayCompleted(input, replay, { id: 'replay', status: 'completed', tournamentVersion: 'tai-tennis-v6', checkpoint: full, result: full, resultHash: await hashValue(full) }, 'practice-main/1');
  const field = await verifiedPostChampionshipField(h.view, { practice: h.practice, championship: h.championshipInput });
  const frozen = await freezeChampion(h.view, undefined, async () => field);
  const exhibitionInput = inputSchema.parse({ stage: 'exhibition' as const, hoppers: [{ id: 'e', balls: [1, 2, 3].map(i => ({ id: `e${i}`, stage: 'exhibition' as const, values: Array.from({ length: 100 }, (_, j) => i * (j + 1)) })) }] });
  const before = canonical(h.frozen.player), exhibition = await evaluateExhibition(h.frozen.player, SMALL_BASE.shape, exhibitionInput);
  return {
    versions: { engine: ENGINE_VERSION, ...engineProfile(ENGINE_VERSION), random: RANDOM_VERSION, felt: FELT_LANGUAGE_ID, gameDeadlockCoin: GAME_DEADLOCK_COIN_VERSION, deadlockCoin: DEADLOCK_COIN_VERSION },
    selector: { schedule: BALL_SCHEDULE_VERSION, path: '${matchId}/point/${pointIndex}/random-point-v1', seed: G5_SEED, hopperLengths: G5_HOPPERS.map(h => h.balls.length), vectors: pointVectors() },
    league: { base: chain.base, populationFingerprint: chain.populationFingerprint, cycles: chain.cycles, championship: h.view.tournament, champion: { ref: h.frozen.ref, fingerprint: h.frozen.fingerprint, player: h.frozen.player } },
    resume: { checkpoint: cp, resultHash: await hashValue(full), resumedHash: await hashValue(resumed), identical: canonical(full) === canonical(resumed), championFingerprint: frozen.fingerprint, championIdentical: frozen.fingerprint === h.frozen.fingerprint },
    exhibition: { result: exhibition, championUnchanged: before === canonical(h.frozen.player) },
  };
}
export const goldenJson = async () => JSON.stringify(await generateGolden(), null, 1) + '\n';
