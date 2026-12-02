import { assertPlayer, createInitialPlayer, type Player } from '../engine/player';
import { populationFingerprint, type PopulationSpec } from '../engine/population';
import { canonical } from './validation';
import { verifiedPostPracticeField } from './championship';
import {
  buildField, descendantFingerprint, postPracticeRefs, entryFingerprint, fieldFingerprint, fieldRefs, makeChildren, nextFingerprint,
  nextPlayers, nextRefsFrom, qualifierPlayers, type ChainCycle, type ChainRecord, type ChainView, type Ref,
} from './chain';
import type { TournamentInput, TournamentResult, TournamentView } from './types';
import { replayCompleted } from './placement';
import { isStatefulChain, mainIdentity, qualifierIdentity } from './chain';
import { CHAMPIONSHIP_IDENTITY, type ChampionshipView } from './championship';
import { observe, type PopulationTiming } from './practice-diagnostics';

/**
 * Stateful incremental Practice engine for ONE uninterrupted League run (one long-lived Worker).
 *
 * Hydrated exactly once from a ChainView that the server fully audited at Run/Resume; after that it
 * receives only compact authoritative facts (completed result hash + ranking, saved descendant /
 * next-population fingerprints) and advances its own Players + Refs forward one cycle at a time.
 *
 * The formulas are the unchanged chain.ts functions, evaluated on a tiny sparse "window" ChainView
 * holding only cycle k (and cycle k-1's saved next fingerprint, which is cycle k's entry fingerprint).
 * Those functions only ever index cycles k and k-1, so keys/fingerprints are byte-identical.
 *
 * Fingerprints are computed exactly at durable boundaries (descendants k, next population k) and on
 * hydration; between adjacent milestones the engine compares saved fingerprints by string instead
 * of re-hashing the same cached Players. It is a disposable cache, never a persistence authority:
 * any rejection must be followed by discarding the Worker and a full server audit + fresh hydrate.
 */
export interface CompactResult { resultHash: string; ranking: number[] }
export type LivePhase = 'field' | 'main-done' | 'kids' | 'kids-saved' | 'qualifier-done' | 'next' | 'post-practice' | 'post-championship';
/**
 * Engine v2: the held Player objects ARE the persistent state. Tournaments mutate their
 * racket.variables in place, so each field may be played exactly once per session; a second
 * request (e.g. after a lost response) is refused and the runner must Resume (audit + replay).
 */
export const compactResult = (t: TournamentView | null | undefined, what: string): CompactResult => {
  if (t?.status !== 'completed' || !t.result || !t.resultHash) throw new Error(`${what} is not complete.`);
  return { resultHash: t.resultHash, ranking: t.result.ranking.map(r => r.playerIndex) };
};
const asView = (r: CompactResult): TournamentView =>
  ({ id: '', status: 'completed', tournamentVersion: '', checkpoint: { completedRound: 0, buckets: [], matches: [] }, resultHash: r.resultHash, result: { completedRound: 0, buckets: [], matches: [], ranking: r.ranking.map((playerIndex, i) => ({ rank: i + 1, playerIndex })) } });
const rec = (k: number, descendantFingerprint: string, nextFp: string | null): ChainRecord =>
  ({ id: '', practiceNumber: k, practiceTournamentId: '', practiceResultHash: '', descendantFingerprint, qualifierResultHash: null, nextFingerprint: nextFp, nextVersion: null, engineVersion: '', randomVersion: '', reproductionVersion: '' });
const same = (a: CompactResult, b: TournamentView | null) => !!b && b.resultHash === a.resultHash && b.result!.ranking.every((x, i) => x.playerIndex === a.ranking[i]) && b.result!.ranking.length === a.ranking.length;

/** verifiedPostPracticeField reports field build, children build and fingerprint through one callback; route each pass to its own phase so progress never restarts under one label. */
export function passes(...fns: (((d: number, t: number) => void) | undefined)[]) {
  let pass = 0, last = 0;
  return (d: number, t: number) => { if (d <= last && pass < fns.length - 1) pass++; last = d; fns[pass]?.(d, t); if (d === t) last = Number.POSITIVE_INFINITY; };
}
export type LiveProgressPhase = 'create' | 'field' | 'verify-field' | 'descendants' | 'verify-descendants' | 'next' | 'post-field';
type Progress = (phase: LiveProgressPhase, done: number, total: number) => void;

export class LivePracticeEngine {
  private view!: ChainView;
  private k = 0;
  private phase: LivePhase = 'field';
  private field: Player[] = [];
  private refs: Ref[] = [];
  private kids: { players: Player[]; fingerprint: string } | null = null;
  private nxt: { players: Player[]; refs: Ref[]; fingerprint: string } | null = null;
  private localRanking: number[] | null = null;
  /** Instrumentation: full-history hydrations (each = one forward rebuild + verify). */
  hydrations = 0;
  /** Instrumentation: Generation-0 creations, genesis->Practice 1 attaches (no rebuild), post-Practice rebuilds/handoffs. */
  created = 0; attaches = 0; postRebuilds = 0; postHandoffs = 0;
  private genesisState: { spec: PopulationSpec; field: Player[]; fingerprint: string } | null = null;
  private post: { players: Player[]; refs: Ref[]; fingerprint: string } | null = null;
  /** Tournaments already executed on the held Players in this session (identity strings). */
  private consumed = new Set<string>();
  private championshipResult: string | null = null;
  constructor(private progress?: Progress, private timing?: (phase: 'descendants' | 'next', timing: PopulationTiming) => void) {}

  /** Create Generation 0 exactly once for this run and fingerprint it (same formula as population.worker). */
  async genesis(spec: PopulationSpec): Promise<string> {
    this.reset();
    const field = Array.from({ length: spec.playerCount }, (_, i) => { const p = createInitialPlayer(spec.shape, spec.birth, spec.seed, i); this.progress?.('create', i + 1, spec.playerCount); return p; });
    this.created += field.length;
    const fingerprint = await populationFingerprint(spec, this.on('verify-field'), i => assertPlayer(field[i]!, spec.shape));
    this.genesisState = { spec, field, fingerprint };
    return fingerprint;
  }
  /** Adopt the genesis field for Practice 1 once the server has audited the saved population: string compares only. */
  attach(chain: ChainView): void {
    const g = this.genesisState;
    if (!g) this.fail('No Generation-0 field to attach. Nothing was played.');
    const c = chain.cycles[0];
    if (canonical(chain.base) !== canonical({ shape: g.spec.shape, birth: g.spec.birth, seed: g.spec.seed, playerCount: g.spec.playerCount }) || chain.populationFingerprint !== g.fingerprint || !c || c.practiceNumber !== 1 || c.main?.status === 'completed' || c.record) this.fail('Saved original population does not match this run. Nothing was played.');
    const cycles: ChainCycle[] = new Array(chain.practiceTournaments);
    cycles[0] = { practiceNumber: 1, main: null, record: null, qualifier: null };
    this.view = { base: chain.base, populationFingerprint: chain.populationFingerprint, practiceTournaments: chain.practiceTournaments, ...(chain.engineVersion ? { engineVersion: chain.engineVersion } : {}), cycles };
    this.k = 1; this.field = g.field; this.refs = fieldRefs(chain, 1); this.phase = 'field'; this.genesisState = null; this.attaches++;
  }
  get attachable() { return !!this.genesisState; }

  /** Final Practice field handed to the Championship: valid only when the saved next fingerprint P equals the held one. */
  postPractice(savedNext: string): Player[] {
    if (this.phase === 'post-practice' && this.post) { if (savedNext !== this.post.fingerprint) this.fail('Championship entry population fingerprint mismatch. Nothing was played.'); return this.post.players; }
    if (!this.hydrated || this.k !== this.view.practiceTournaments || this.phase !== 'next' || !this.nxt) this.fail('Post-Practice field is not available in this session.');
    if (savedNext !== this.nxt.fingerprint) this.fail('Championship entry population fingerprint mismatch. Nothing was played.');
    this.post = { players: this.nxt.players, refs: this.nxt.refs, fingerprint: this.nxt.fingerprint }; this.phase = 'post-practice'; this.postHandoffs++;
    return this.post.players;
  }
  /** Fresh Worker (Resume): one verified post-Practice rebuild from fully audited history. */
  async hydratePost(chain: ChainView, practice?: TournamentInput): Promise<Player[]> {
    this.reset(); this.hydrations++; this.postRebuilds++;
    const players = await verifiedPostPracticeField(chain, practice, passes(this.on('post-field'), this.on('verify-field')));
    this.view = { base: chain.base, populationFingerprint: chain.populationFingerprint, practiceTournaments: chain.practiceTournaments, ...(chain.engineVersion ? { engineVersion: chain.engineVersion } : {}), cycles: [] };
    this.k = chain.practiceTournaments;
    this.post = { players, refs: postPracticeRefs(chain), fingerprint: chain.cycles[chain.practiceTournaments - 1]!.record!.nextFingerprint! };
    this.phase = 'post-practice';
    return players;
  }
  /** Post-Practice field for the Championship (never after the Championship has mutated it). */
  get postField(): Player[] | null { return this.phase === 'post-practice' && this.post ? this.post.players : null; }
  /** Championship completed on the held field: these Players now hold their post-Championship state. */
  championshipPlayed(result: TournamentResult) { if (this.phase !== 'post-practice' || !this.post) this.fail('Championship field is not held.'); this.phase = 'post-championship'; this.championshipResult = canonical(result); }
  /**
   * Exact post-CHAMPIONSHIP field for the Champion freeze: the Players this session's Championship
   * mutated (result must equal the saved one), or — after a fresh post-Practice hydrate — the saved
   * Championship replayed on the held field with `input`.
   */
  championField(view: ChampionshipView, input?: TournamentInput): Player[] {
    const t = view.tournament;
    if (!this.post || !t?.result || t.status !== 'completed') this.fail('Championship field is not available in this session.');
    if (view.chain.cycles[view.chain.practiceTournaments - 1]?.record?.nextFingerprint !== this.post.fingerprint) this.fail('Championship entry population fingerprint mismatch.');
    if (this.phase === 'post-championship') { if (this.championshipResult !== canonical(t.result)) this.fail('Saved Championship result differs from the played Championship.'); return this.post.players; }
    if (this.phase !== 'post-practice' || !input) this.fail('Championship state must be rebuilt: Championship input is required.');
    try { replayCompleted(input, this.post.players, t, CHAMPIONSHIP_IDENTITY); } catch (e) { this.fail(e instanceof Error ? e.message : 'Championship replay failed.'); }
    this.championshipPlayed(t.result);
    return this.post.players;
  }
  private on = (p: Parameters<Progress>[0]) => this.progress ? (d: number, t: number) => this.progress!(p, d, t) : undefined;
  get hydrated() { return this.k > 0; }
  get position() { return this.k > 0 ? { practiceNumber: this.k, phase: this.phase } : null; }
  private fail(msg: string): never { this.reset(); throw new Error(msg); }
  reset() { this.consumed = new Set(); this.championshipResult = null; this.k = 0; this.field = []; this.refs = []; this.kids = null; this.nxt = null; this.localRanking = null; this.post = null; this.genesisState = null; this.phase = 'field'; }
  private cyc(k = this.k): ChainCycle { return this.view.cycles[k - 1]!; }
  private expect(k: number, phases: LivePhase[], what: string) {
    if (!this.hydrated) this.fail('Practice session is not hydrated.');
    if (k !== this.k || !phases.includes(this.phase)) this.fail(`Out-of-order ${what} for Practice ${k} (session at Practice ${this.k}, ${this.phase}). Nothing was played.`);
  }

  /** One full forward reconstruction from fully audited history, verified against persisted fingerprints. */
  /**
   * Engine v2: the field entering Practice k is rebuilt by REPLAYING every saved tournament before
   * it (buildField), then — for a partly finished cycle k — the saved completed Practice k and
   * Qualifier k are replayed too, so the held Players have their exact current Variables.
   */
  async hydrate(chain: ChainView, k: number, practice?: TournamentInput): Promise<void> {
    this.reset(); this.hydrations++;
    if (!Number.isInteger(k) || k < 1 || k > chain.practiceTournaments) throw new Error('Invalid Practice number.');
    const c = chain.cycles[k - 1];
    if (!c || c.practiceNumber !== k) throw new Error('Missing Practice cycle.');
    const cycles: ChainCycle[] = new Array(chain.practiceTournaments);
    if (k > 1) cycles[k - 2] = { practiceNumber: k - 1, main: null, qualifier: null, record: rec(k - 1, '', entryFingerprint(chain, k)) };
    cycles[k - 1] = { practiceNumber: k, main: null, record: null, qualifier: null };
    const field = buildField(chain, k, practice, this.on('field'));
    if (await fieldFingerprint(chain, k, field, this.on('verify-field')) !== entryFingerprint(chain, k)) throw new Error(`Practice ${k} population fingerprint mismatch. Nothing was played.`);
    this.view = { base: chain.base, populationFingerprint: chain.populationFingerprint, practiceTournaments: chain.practiceTournaments, ...(chain.engineVersion ? { engineVersion: chain.engineVersion } : {}), cycles };
    this.k = k; this.field = field; this.refs = fieldRefs(chain, k); this.phase = 'field';
    if (c.main?.status === 'completed') {
      if (isStatefulChain(chain)) try { if (!practice) throw new Error('Practice input is required to replay Engine v2 state.'); replayCompleted(practice, field, c.main, mainIdentity(k)); } catch (e) { this.fail(e instanceof Error ? e.message : 'Practice replay failed.'); }
      this.consumed.add(mainIdentity(k));
      this.cyc().main = asView(compactResult(c.main, `Practice ${k}`)); this.phase = 'main-done';
    }
    if (c.record) {
      if (this.phase !== 'main-done') this.fail('Descendants recorded before Practice completed.');
      await this.descendants(k, compactResult(c.main, `Practice ${k}`));
      this.savedDescendants(k, c.record.descendantFingerprint);
      if (c.qualifier?.status === 'completed') {
        if (isStatefulChain(chain)) try { if (!practice) throw new Error('Practice input is required to replay Engine v2 state.'); replayCompleted(practice, qualifierPlayers(chain, k, this.field, this.kids!.players), c.qualifier, qualifierIdentity(k)); } catch (e) { this.fail(e instanceof Error ? e.message : 'Qualifier replay failed.'); }
        this.consumed.add(qualifierIdentity(k));
        this.cyc().qualifier = asView(compactResult(c.qualifier, `Qualifier ${k}`)); this.phase = 'qualifier-done';
      }
    }
  }

  /** Ordered field for Practice k. Advancing from k-1 requires the saved next fingerprint (string compare). */
  mainField(k: number, savedEntry: string): Player[] {
    if (this.hydrated && this.phase === 'next' && k === this.k + 1) {
      if (savedEntry !== this.nxt!.fingerprint) this.fail(`Practice ${k} population fingerprint mismatch. Nothing was played.`);
      const prev = this.cyc();
      if (this.k > 1) delete this.view.cycles[this.k - 2];
      this.view.cycles[this.k - 1] = { practiceNumber: this.k, main: null, qualifier: null, record: rec(this.k, prev.record!.descendantFingerprint, savedEntry) };
      this.view.cycles[k - 1] = { practiceNumber: k, main: null, record: null, qualifier: null };
      this.field = this.nxt!.players; this.refs = this.nxt!.refs; this.k = k; this.phase = 'field'; this.kids = null; this.nxt = null; this.localRanking = null;
      return this.consume(mainIdentity(k), this.field);
    }
    this.expect(k, ['field'], 'Practice');
    if (savedEntry !== entryFingerprint(this.view, k)) this.fail(`Practice ${k} population fingerprint mismatch. Nothing was played.`);
    return this.consume(mainIdentity(k), this.field);
  }
  private consume(identity: string, players: Player[]): Player[] {
    if (this.consumed.has(identity)) this.fail(`${identity} was already played on this session's Players; Resume League to rebuild exact state.`);
    this.consumed.add(identity); return players;
  }
  /** Ranking the Worker itself computed; cross-checked against the authoritative saved result. */
  played(k: number, ranking: number[]) { if (k === this.k) this.localRanking = ranking; }

  /** Children of Practice k from the authoritative completed Practice result; fingerprint computed once. */
  async descendants(k: number, main: CompactResult): Promise<string> {
    if (this.hydrated && k === this.k && this.phase === 'kids' && same(main, this.cyc().main)) return this.kids!.fingerprint; // lost-response retry
    this.expect(k, ['field', 'main-done'], 'descendants');
    if (this.localRanking && (this.localRanking.length !== main.ranking.length || this.localRanking.some((x, i) => x !== main.ranking[i]))) this.fail(`Practice ${k} saved ranking differs from the played ranking.`);
    if (this.phase === 'main-done' && !same(main, this.cyc().main)) this.fail(`Practice ${k} result mismatch.`);
    this.cyc().main = asView(main);
    try {
      const timing = { computeMs: 0, fingerprintMs: 0 };
      const players = await observe(() => makeChildren(this.view, k, this.field, this.refs, this.on('descendants')), ms => { timing.computeMs = ms; });
      const fingerprint = await observe(() => descendantFingerprint(this.view, k, players, this.on('verify-descendants')), ms => { timing.fingerprintMs = ms; });
      this.kids = { players, fingerprint };
      this.timing?.('descendants', timing);
    } catch (e) { this.fail(e instanceof Error ? e.message : 'Descendants failed.'); }
    this.phase = 'kids';
    return this.kids.fingerprint;
  }
  private savedDescendants(k: number, saved: string) {
    if (saved !== this.kids!.fingerprint) this.fail(`Descendant ${k} fingerprint mismatch. Nothing was played.`);
    this.cyc().record = rec(k, saved, null); this.phase = 'kids-saved';
  }
  /** Qualifier k field; requires the saved descendant fingerprint (string compare, no re-hash). */
  qualifierField(k: number, savedDescendants: string): Player[] {
    this.expect(k, ['kids', 'kids-saved'], 'Qualifier');
    this.savedDescendants(k, savedDescendants);
    return this.consume(qualifierIdentity(k), qualifierPlayers(this.view, k, this.field, this.kids!.players));
  }
  /** Field entering Practice k+1 from the authoritative completed Qualifier; durable fingerprint computed once. */
  async next(k: number, qualifier: CompactResult, savedDescendants: string): Promise<string> {
    if (this.hydrated && k === this.k && this.phase === 'next' && same(qualifier, this.cyc().qualifier)) return this.nxt!.fingerprint;
    this.expect(k, ['kids', 'kids-saved', 'qualifier-done'], 'next population');
    if (this.phase !== 'qualifier-done') this.savedDescendants(k, savedDescendants);
    else if (savedDescendants !== this.kids!.fingerprint || !same(qualifier, this.cyc().qualifier)) this.fail(`Qualifier ${k} state mismatch.`);
    this.cyc().qualifier = asView(qualifier);
    try {
      const kids = this.kids; if (!kids) this.fail('Descendants missing.');
      const timing = { computeMs: 0, fingerprintMs: 0 };
      const { players, refs } = await observe(() => ({ players: nextPlayers(this.view, k, this.field, kids.players), refs: nextRefsFrom(this.view, k, this.refs) }), ms => { timing.computeMs = ms; });
      const fingerprint = await observe(() => nextFingerprint(this.view, k, players, this.on('next'), refs), ms => { timing.fingerprintMs = ms; });
      this.nxt = { players, refs, fingerprint };
      this.timing?.('next', timing);
    } catch (e) { this.fail(e instanceof Error ? e.message : 'Next population failed.'); }
    this.phase = 'next';
    return this.nxt.fingerprint;
  }
}

// ---- Compact Worker protocol (League runner hot path) ----
/** Only `live-hydrate` carries a ChainView; every other live message is O(1) in League history. */
export type LiveRequest =
  | { type: 'live-hydrate'; chain: ChainView; practiceNumber: number; practice?: TournamentInput }
  | { type: 'live-descendants'; practiceNumber: number; main: CompactResult }
  | { type: 'live-next'; practiceNumber: number; qualifier: CompactResult; descendantFingerprint: string }
  | { type: 'live-genesis'; spec: PopulationSpec }
  | { type: 'live-attach'; chain: ChainView }
  | { type: 'live-post-practice'; savedNextFingerprint: string }
  | { type: 'live-post-hydrate'; chain: ChainView; practice?: TournamentInput }
  | { type: 'live-championship-play'; tournament: TournamentView; input: import('./types').TournamentInput }
  | { type: 'live-freeze'; view: import('./championship').ChampionshipView; championship?: TournamentInput }
  | { type: 'live-play'; kind: 'practice-main' | 'practice-qualifier'; practiceNumber: number; savedFingerprint: string; tournament: TournamentView; inputDigest: string; input?: import('./types').TournamentInput };

/** Pure builders: derive the compact authoritative facts from the client's server-patched ChainView. */
type LiveOf<T extends LiveRequest['type']> = Extract<LiveRequest, { type: T }>;
export const liveRequests = {
  hydrate: (chain: ChainView, practiceNumber: number, practice?: TournamentInput): LiveOf<'live-hydrate'> => ({ type: 'live-hydrate', chain, practiceNumber, ...(practice ? { practice } : {}) }),
  descendants: (chain: ChainView, k: number): LiveOf<'live-descendants'> => ({ type: 'live-descendants', practiceNumber: k, main: compactResult(chain.cycles[k - 1]?.main, `Practice ${k}`) }),
  next: (chain: ChainView, k: number): LiveOf<'live-next'> => {
    const fp = chain.cycles[k - 1]?.record?.descendantFingerprint; if (!fp) throw new Error(`Descendants ${k} not saved.`);
    return { type: 'live-next', practiceNumber: k, qualifier: compactResult(chain.cycles[k - 1]?.qualifier, `Qualifier ${k}`), descendantFingerprint: fp };
  },
  play: (chain: ChainView, kind: 'practice-main' | 'practice-qualifier', k: number, tournament: TournamentView, inputDigest: string, input?: import('./types').TournamentInput): LiveOf<'live-play'> => {
    const savedFingerprint = kind === 'practice-main' ? entryFingerprint(chain, k) : chain.cycles[k - 1]?.record?.descendantFingerprint;
    if (!savedFingerprint) throw new Error(`Descendants ${k} not saved.`);
    return { type: 'live-play', kind, practiceNumber: k, savedFingerprint, tournament, inputDigest, ...(input ? { input } : {}) };
  },
};
