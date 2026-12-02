// Shared deterministic current-Engine (v4: persistent Variables + multi-scale init) League history for workflow / pipeline tests (small shape for speed).
import { LivePracticeEngine, liveRequests } from '../lib/tournament/live-session';
import { mainIdentity, qualifierIdentity, type ChainView } from '../lib/tournament/chain';
import { CHAMPIONSHIP_IDENTITY, freezeChampion, type ChampionshipView } from '../lib/tournament/championship';
import { ENGINE_VERSION } from '../lib/engine/version';
import { RANDOM_VERSION } from '../lib/engine/random';
import { REPRODUCTION_VERSION } from '../lib/engine/reproduction';
import type { Player } from '../lib/engine/player';
import { v4Birth } from './v4-league';
import { currentTournamentVersionFor, ballScheduleVersionFor } from '../lib/tournament/types';
import { play, simInput } from './practice-session-sim';

export const SMALL_BASE: ChainView['base'] = { shape: { codeLines: 24, constants: 4, variables: 4 }, birth: v4Birth({ constants: 4, variables: 4 }, 3, 37), seed: '5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e', playerCount: 8 };

/** Uninterrupted live Engine v2 run from genesis: the engine ends holding the post-Practice field. */
export async function v2History(P = 2, base: ChainView['base'] = SMALL_BASE, engineVersion: string = ENGINE_VERSION) {
  const engine = new LivePracticeEngine(), fp0 = await engine.genesis(base);
  const chain: ChainView = { base, populationFingerprint: fp0, practiceTournaments: P, engineVersion, cycles: Array.from({ length: P }, (_, i) => ({ practiceNumber: i + 1, main: null, record: null, qualifier: null })) };
  engine.attach(chain);
  for (let k = 1; k <= P; k++) {
    const c = chain.cycles[k - 1]!, r = liveRequests.play(chain, 'practice-main', k, null as never, 'd');
    c.main = await play(engine.mainField(k, r.savedFingerprint), base, 'practice', mainIdentity(k), currentTournamentVersionFor(engineVersion));
    const dfp = await engine.descendants(k, liveRequests.descendants(chain, k).main);
    c.record = { id: `r${k}`, practiceNumber: k, practiceTournamentId: c.main.id, practiceResultHash: c.main.resultHash!, descendantFingerprint: dfp, qualifierResultHash: null, nextFingerprint: null, nextVersion: null, engineVersion, randomVersion: RANDOM_VERSION, reproductionVersion: REPRODUCTION_VERSION };
    c.qualifier = await play(engine.qualifierField(k, dfp), base, 'practice', qualifierIdentity(k), currentTournamentVersionFor(engineVersion));
    const nx = liveRequests.next(chain, k), nfp = await engine.next(k, nx.qualifier, nx.descendantFingerprint);
    c.record = { ...c.record, qualifierResultHash: c.qualifier.resultHash!, nextFingerprint: nfp, nextVersion: `practice-main-${k + 1}-field-v1` };
  }
  return { engine, chain, base, practice: simInput(base, 'practice'), championshipInput: simInput(base, 'championship') };
}
/** Adds a real Engine v2 Championship played on the handed post-Practice field and the frozen Champion. */
export async function v2Championship(P = 2, base: ChainView['base'] = SMALL_BASE, engineVersion: string = ENGINE_VERSION) {
  const h = await v2History(P, base, engineVersion), saved = h.chain.cycles[P - 1]!.record!.nextFingerprint!;
  const entrants: Player[] = h.engine.postPractice(saved), before = structuredClone(entrants);
  const tournament = { ...(await play(entrants, base, 'championship', CHAMPIONSHIP_IDENTITY, currentTournamentVersionFor(engineVersion))), id: 'champ' };
  const view: ChampionshipView = { chain: h.chain, tournament, champion: null };
  const frozen = await freezeChampion(view, undefined, async () => entrants);
  return { ...h, entrants, preChampionship: before, view, frozen };
}
/** Database-shaped rows for a v2 chain (owner `owner`). */
export function chainRows(chain: ChainView, owner = 'owner') {
  const t = (v: NonNullable<ChainView['cycles'][number]['main']>, kind: string, k: number) => ({ ...v, owner_id: owner, kind, practice_number: k, player_count: chain.base.playerCount, engine_version: chain.engineVersion ?? ENGINE_VERSION, random_version: RANDOM_VERSION, ball_schedule_version: ballScheduleVersionFor(currentTournamentVersionFor(chain.engineVersion ?? ENGINE_VERSION)), tournament_version: v.tournamentVersion, result_hash: v.resultHash });
  const rows = chain.cycles.flatMap(c => [c.main && t(c.main, 'practice-main', c.practiceNumber), c.qualifier && t(c.qualifier, 'practice-qualifier', c.practiceNumber)].filter(Boolean)) as Record<string, unknown>[];
  const recs = chain.cycles.map(c => { const r = c.record!; return { owner_id: owner, id: r.id, practice_number: c.practiceNumber, practice_tournament_id: c.main?.id, practice_result_hash: c.main?.resultHash, descendant_fingerprint: r.descendantFingerprint, next_population_fingerprint: r.nextFingerprint, next_population_version: r.nextVersion, qualifier_result_hash: c.qualifier?.resultHash, engine_version: chain.engineVersion ?? ENGINE_VERSION, random_version: RANDOM_VERSION, reproduction_version: REPRODUCTION_VERSION }; });
  const universe = { owner_id: owner, racket_language: 'felt-v1', code_lines: chain.base.shape.codeLines, constants: chain.base.shape.constants, variables: chain.base.shape.variables };
  const league = (id: string, extra: Record<string, unknown> = {}) => ({ id, owner_id: owner, universe_id: '22222222-2222-4222-8222-222222222222', players: chain.base.playerCount, practice_tournaments: chain.practiceTournaments, engine_version: chain.engineVersion ?? ENGINE_VERSION, random_seed: chain.base.seed, population_fingerprint: chain.populationFingerprint, initial_constant_min: chain.base.birth.constantMin, initial_constant_max: chain.base.birth.constantMax, initial_variable_min: chain.base.birth.variableMin, initial_variable_max: chain.base.birth.variableMax, initial_diversity_passes: chain.base.birth.diversityPasses, ...(chain.base.birth.initialization ? { initialization_version: chain.base.birth.initialization.version, initialization_profile: chain.base.birth.initialization } : {}), ...extra });
  return { rows, recs, universe, league };
}
