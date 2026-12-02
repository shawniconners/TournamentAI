// Shared simulation used by the session equivalence test and the local benchmark script.
import fixture from './fixtures/test-league-5-final-chain.json';
import {
  buildField, buildPostPracticeField, descendantFingerprint, fieldFingerprint, makeChildren, mainIdentity, nextFingerprint, nextPlayers,
  qualifierIdentity, qualifierPlayers, reconstructionCounters, type ChainView,
} from '../lib/tournament/chain';
import { PracticeSession } from '../lib/tournament/session';
import { freezeChampion, CHAMPIONSHIP_IDENTITY, type ChampionshipView } from '../lib/tournament/championship';
import { populationFingerprint } from '../lib/engine/population';
import { finalResult, initialCheckpoint, placementRounds, realMatchRunner, runPlacementRound } from '../lib/tournament/placement';
import { hashValue } from '../lib/tournament/validation';
import type { Player } from '../lib/engine/player';
import { TAI_TOURNAMENT_VERSION, type TournamentVersion, type TournamentInput, type TournamentView } from '../lib/tournament/types';
import { replayCompleted } from '../lib/tournament/placement';

const base0 = (fixture as ChainView).base;
export type Mode = 'legacy' | 'session';
export interface SimOutput { population: string; practice: string[]; descendants: string[]; qualifier: string[]; next: string[]; championship: string; champion: string; counters: { originals: number; children: number }; hydrations: number }
const balls = (stage: 'practice' | 'championship', n: number, salt: number) =>
  [{ id: `h-${stage}`, balls: Array.from({ length: n }, (_, i) => ({ id: `${stage}${i}`, stage, values: Array.from({ length: 100 }, (_, j) => Math.round(Math.sin(i * 7 + j + salt) * 5000000)) })) }];

/** The deterministic synthetic Practice / Championship input every simulated tournament uses. */
export const simInput = (base: ChainView['base'], stage: 'practice' | 'championship'): TournamentInput => ({ ...base, stage, hoppers: balls(stage, 9, stage === 'practice' ? 1 : 2) } as TournamentInput);
/** Plays a full Engine v2 tournament on `players` (MUTATES their Variables, exactly like the Worker). */
export async function play(players: Player[], base: ChainView['base'], stage: 'practice' | 'championship', identity: string, version: TournamentVersion = TAI_TOURNAMENT_VERSION): Promise<TournamentView> {
  const input = simInput(base, stage);
  const runner = realMatchRunner(input, players, version);
  let cp = initialCheckpoint(base.playerCount);
  while (cp.completedRound < placementRounds(base.playerCount)) cp = runPlacementRound(cp, base.playerCount, runner, undefined, identity);
  const result = finalResult(cp, base.playerCount);
  return { id: identity, status: 'completed', tournamentVersion: version, checkpoint: cp, result, resultHash: await hashValue(result) } as TournamentView;
}

/**
 * Drives the exact Run League milestone order. 'legacy' reproduces the pre-session Worker
 * (rebuild + verify from Generation 0 at every milestone); 'session' uses one PracticeSession.
 * `reloadBefore` discards the session at that Practice number to model a page reload.
 */
export async function simulate(mode: Mode, playerCount: number, practiceTournaments: number, opts: { reloadBefore?: number; seed?: string; base?: ChainView['base'] } = {}): Promise<SimOutput> {
  const base = { ...(opts.base ?? base0), playerCount, seed: opts.seed ?? (opts.base ?? base0).seed };
  const fp0 = await populationFingerprint(base);
  const chain: ChainView = { base, populationFingerprint: fp0, practiceTournaments, cycles: Array.from({ length: practiceTournaments }, (_, i) => ({ practiceNumber: i + 1, main: null, record: null, qualifier: null })) };
  const out: SimOutput = { population: fp0, practice: [], descendants: [], qualifier: [], next: [], championship: '', champion: '', counters: { originals: 0, children: 0 }, hydrations: 0 };
  reconstructionCounters.originals = 0; reconstructionCounters.children = 0;
  let session = new PracticeSession();
  const practice = simInput(base, 'practice'), copy = (p: Player[]) => structuredClone(p) as Player[];
  // 'legacy' = rebuild + verify from Generation 0 at every milestone (Engine v2: by replaying saved tournaments).
  const legacyField = async (k: number) => { const f = buildField(chain, k, practice); if (await fieldFingerprint(chain, k, f) !== (k === 1 ? fp0 : chain.cycles[k - 2]!.record!.nextFingerprint)) throw new Error('mismatch'); return f; };
  const legacyPost = async (k: number) => { const f = await legacyField(k); replayCompleted(practice, f, chain.cycles[k - 1]!.main, mainIdentity(k)); return f; };
  const legacyKids = async (k: number, f: Player[]) => { const kids = makeChildren(chain, k, f); if (await descendantFingerprint(chain, k, kids) !== chain.cycles[k - 1]!.record!.descendantFingerprint) throw new Error('mismatch'); return kids; };
  for (let k = 1; k <= practiceTournaments; k++) {
    if (opts.reloadBefore === k) { out.hydrations += session.hydrations; session = new PracticeSession(); }
    const c = chain.cycles[k - 1]!;
    c.main = await play(mode === 'legacy' ? await legacyField(k) : copy(await session.field(chain, k, practice)), base, 'practice', mainIdentity(k));
    out.practice.push(c.main.resultHash!);
    const dfp = mode === 'legacy' ? await descendantFingerprint(chain, k, makeChildren(chain, k, await legacyPost(k))) : (await session.children(chain, k, false, practice)).fingerprint;
    c.record = { id: `r${k}`, practiceNumber: k, practiceTournamentId: mainIdentity(k), practiceResultHash: c.main.resultHash!, descendantFingerprint: dfp, qualifierResultHash: null, nextFingerprint: null, nextVersion: null, engineVersion: '', randomVersion: '', reproductionVersion: '' };
    out.descendants.push(dfp);
    let qPlayers: Player[];
    if (mode === 'legacy') { const f = await legacyPost(k); qPlayers = qualifierPlayers(chain, k, f, await legacyKids(k, f)); }
    else { const s = await session.children(chain, k, true, practice); qPlayers = copy(qualifierPlayers(chain, k, s.field, s.players)); }
    c.qualifier = await play(qPlayers, base, 'practice', qualifierIdentity(k));
    out.qualifier.push(c.qualifier.resultHash!);
    let nfp: string;
    if (mode === 'legacy') { const f = await legacyPost(k), kids = await legacyKids(k, f); replayCompleted(practice, qualifierPlayers(chain, k, f, kids), c.qualifier, qualifierIdentity(k)); nfp = await nextFingerprint(chain, k, nextPlayers(chain, k, f, kids)); }
    else nfp = await session.next(chain, k, practice);
    c.record = { ...c.record, qualifierResultHash: c.qualifier.resultHash!, nextFingerprint: nfp };
    out.next.push(nfp);
  }
  // Championship (verify → play → freeze), mirroring the Championship Worker.
  // Separate Worker in the app, so a separate session: one verified post-Practice rebuild.
  const champ = new PracticeSession();
  const post = async () => {
    if (mode === 'session') return copy(await champ.field(chain, practiceTournaments + 1, practice));
    const f = buildPostPracticeField(chain, practice); if (await nextFingerprint(chain, practiceTournaments, f) !== chain.cycles[practiceTournaments - 1]!.record!.nextFingerprint) throw new Error('mismatch'); return f;
  };
  await post();
  // Engine v2: the Championship mutates the entrants; the Champion is frozen from that post-Championship field.
  const entrants = await post(), t = await play(entrants, base, 'championship', CHAMPIONSHIP_IDENTITY);
  out.championship = t.resultHash!;
  const view: ChampionshipView = { chain, tournament: t, champion: null };
  out.champion = (await freezeChampion(view, undefined, async () => entrants)).fingerprint;
  out.counters = { ...reconstructionCounters };
  out.hydrations += session.hydrations + champ.hydrations;
  return out;
}
