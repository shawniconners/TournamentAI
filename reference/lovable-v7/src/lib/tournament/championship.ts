import { assertPlayer, type Player } from '../engine/player';
import { fingerprintStep } from '../engine/population';
import { ENGINE_VERSION, engineProfile } from '../engine/version';
import { RANDOM_VERSION } from '../engine/random';
import { buildPostPracticeField, chainEngine, chainReproduction, isStatefulChain, nextFingerprint, postPracticeFingerprint, postPracticeRefs, type ChainView, type Ref } from './chain';
import { canonical, hashValue, validateResult } from './validation';
import { currentTournamentVersionFor, type TournamentInput, type TournamentView } from './types';
import { replayCompleted } from './placement';
export const CHAMPIONSHIP_IDENTITY = 'championship/1';
/**
 * champion-v2 (Engine v2 and v3): the frozen Champion commits the winner's state AFTER the Championship
 * (persistent Variables included). champion-v1 is historical (birth/post-Practice-reset semantics).
 */
export const CHAMPION_VERSION = 'champion-v2';
export const CHAMPION_VERSIONS: readonly string[] = ['champion-v1', CHAMPION_VERSION];
export interface ChampionRecord { id: string; championshipTournamentId: string; championshipResultHash: string; entryPopulationFingerprint: string; championRef: Ref; championFingerprint: string; championVersion: string }
export interface ChampionshipView { chain: ChainView; tournament: TournamentView | null; champion: ChampionRecord | null }
export async function verifiedPostPracticeField(chain: ChainView, practice?: TournamentInput, progress?: (done: number, total: number) => void): Promise<Player[]> {
  const field = buildPostPracticeField(chain, practice, progress);
  if (await nextFingerprint(chain, chain.practiceTournaments, field, progress) !== postPracticeFingerprint(chain)) throw new Error('Championship entry population fingerprint mismatch. Nothing was played.');
  return field;
}
export async function winnerRef(view: ChampionshipView): Promise<Ref> {
  const t = view.tournament, chain = view.chain;
  const version = currentTournamentVersionFor(chain.engineVersion ?? ENGINE_VERSION);
  if (!t || t.status !== 'completed' || !t.result || !t.resultHash || t.tournamentVersion !== version) throw new Error('Complete Championship before freezing the Champion.');
  validateResult(t.result, t.checkpoint, chain.base.playerCount, chain.base.seed, version, CHAMPIONSHIP_IDENTITY);
  if (await hashValue(t.result) !== t.resultHash) throw new Error('Championship result hash mismatch.');
  const winner = t.result.ranking[0];
  const ref = winner?.rank === 1 ? postPracticeRefs(chain)[winner.playerIndex] : undefined;
  if (!ref) throw new Error('Missing Champion reference.');
  return ref;
}
export async function championFingerprint(view: ChampionshipView, player: Player, ref: Ref): Promise<string> {
  const expected = await winnerRef(view);
  if (canonical(ref) !== canonical(expected)) throw new Error('Champion winner reference mismatch.');
  return championFingerprintFor(view, player, ref);
}
/** Same commitment as `championFingerprint` for a `ref` the caller has just derived with `winnerRef(view)`. */
export async function championFingerprintFor(view: ChampionshipView, player: Player, ref: Ref): Promise<string> {
  const meta = { purpose: 'champion', version: engineProfile(chainEngine(view.chain)).champion, championshipResultHash: view.tournament?.resultHash, entryPopulationFingerprint: postPracticeFingerprint(view.chain), championRef: ref, engine: chainEngine(view.chain), random: RANDOM_VERSION, reproduction: chainReproduction(view.chain) };
  return fingerprintStep(await hashValue(meta), 0, assertPlayer(player, view.chain.base.shape));
}
export interface ReplayInputs { practice?: TournamentInput; championship?: TournamentInput }
/**
 * Exact post-CHAMPIONSHIP field (fresh Worker): verified post-Practice field, then the saved completed
 * Championship replayed on it (result must equal the saved one). Every Player holds its final Variables.
 */
export async function verifiedPostChampionshipField(view: ChampionshipView, inputs: ReplayInputs, progress?: (done: number, total: number) => void): Promise<Player[]> {
  const field = await verifiedPostPracticeField(view.chain, inputs.practice, progress);
  if (!isStatefulChain(view.chain)) return field; // historical v1: the Championship never changed Player state
  if (inputs.championship?.stage !== 'championship') throw new Error('Championship replay input required.');
  replayCompleted(inputs.championship, field, view.tournament, CHAMPIONSHIP_IDENTITY);
  return field;
}
/** `field` MUST return the post-Championship field (the Players the Championship just mutated). */
export async function freezeChampion(view: ChampionshipView, progress: ((done: number, total: number) => void) | undefined, field: (chain: ChainView) => Promise<Player[]>) {
  const players = await field(view.chain), ref = await winnerRef(view);
  const index = view.tournament?.result?.ranking[0]?.playerIndex;
  const player = index === undefined ? undefined : players[index];
  if (!player) throw new Error('Missing Champion state.');
  return { ref, fingerprint: await championFingerprintFor(view, player, ref), player };
}