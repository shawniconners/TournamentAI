import { assertPlayer, createInitialPlayer, type Player } from '../engine/player';
import { reproducePlayer, type ReproductionVersion } from '../engine/reproduction';
import { ENGINE_VERSION, engineProfile } from '../engine/version';
import { RANDOM_VERSION } from '../engine/random';
import { fingerprintStep, populationFingerprint, type PopulationSpec } from '../engine/population';
import { hashValue } from './validation';
import { placementRounds, replayCompleted } from './placement';
import type { TournamentInput, TournamentView } from './types';

/**
 * Generic recursive Practice cycle: Practice k -> reproduction k -> Qualifier k -> field k+1.
 * Players are referenced compactly: original(index) or child(k, pairIndex) = the one child created
 * after Practice k from the Players finishing ranks 2p+1 and 2p+2 of Practice k.
 * Cycle 1 formulas (child keys, fingerprint metadata, next-field version) are byte-identical to
 * the historical first-cycle implementation so stored Practice 1 records verify unchanged.
 */
export type Ref = { kind: 'original'; index: number } | { kind: 'child'; practiceNumber: number; pairIndex: number };
export const mainIdentity = (k: number) => `practice-main/${k}`;
export const qualifierIdentity = (k: number) => `practice-qualifier/${k}`;
/** k=1 yields the historical 'practice-main-2-field-v1'. The post-final-Practice field keeps the same pattern. */
export const nextPopulationVersion = (k: number) => `practice-main-${k + 1}-field-v1`;
export interface ChainRecord { id: string; practiceNumber: number; practiceTournamentId: string; practiceResultHash: string; descendantFingerprint: string; qualifierResultHash: string | null; nextFingerprint: string | null; nextVersion: string | null; engineVersion: string; randomVersion: string; reproductionVersion: string }
export interface ChainCycle { practiceNumber: number; main: TournamentView | null; record: ChainRecord | null; qualifier: TournamentView | null }
/** `engineVersion` (set by the server audit) is the League's immutable Engine; only ENGINE_VERSION chains can be rebuilt/executed. */
export interface ChainView { base: PopulationSpec; populationFingerprint: string; practiceTournaments: number; cycles: ChainCycle[]; engineVersion?: string }

const half = (c: ChainView) => c.base.playerCount / 2;
/** The chain's immutable Engine version (server-audited); absent = current. Formulas embed it, so v1 history re-verifies byte-identically. */
export const chainEngine = (c: ChainView): string => c.engineVersion ?? ENGINE_VERSION;
/** Engine v2+: persistent Variables, so Players are rebuilt by tournament replay. v1: stateless (rankings + keys suffice). */
/** Reproduction version is selected by the chain's immutable Engine (v1-v3: tai-reproduction-v1; v4: v2). */
export const chainReproduction = (c: ChainView): ReproductionVersion => engineProfile(chainEngine(c)).reproduction;
export const isStatefulChain = (c: ChainView) => chainEngine(c) !== 'tai-engine-v1';
export const refKey = (r: Ref) => r.kind === 'original' ? `o${r.index}` : `c${r.practiceNumber}.${r.pairIndex}`;
function cycle(chain: ChainView, k: number): ChainCycle {
  if (!Number.isInteger(k) || k < 1 || k > chain.practiceTournaments) throw new Error('Invalid Practice number.');
  const c = chain.cycles[k - 1];
  if (!c || c.practiceNumber !== k) throw new Error('Missing Practice cycle.');
  return c;
}
function order(view: TournamentView | null, n: number, what: string): number[] {
  const r = view?.status === 'completed' ? view.result : null;
  if (!r || !view?.resultHash) throw new Error(`${what} is not complete.`);
  const o = r.ranking.map(x => x.playerIndex);
  if (o.length !== n || r.ranking.some((x, i) => x.rank !== i + 1) || new Set(o).size !== n || o.some(i => !Number.isInteger(i) || i < 0 || i >= n)) throw new Error(`Invalid ${what} ranking.`);
  return o;
}
export const practiceRanking = (chain: ChainView, k: number) => order(cycle(chain, k).main, chain.base.playerCount, `Practice ${k}`);
export const qualifierRanking = (chain: ChainView, k: number) => order(cycle(chain, k).qualifier, chain.base.playerCount, `Qualifier ${k}`);
export function entryFingerprint(chain: ChainView, k: number): string {
  if (k === 1) return chain.populationFingerprint;
  const fp = cycle(chain, k - 1).record?.nextFingerprint;
  if (!fp) throw new Error(`Practice ${k} population is not verified.`);
  return fp;
}

// ---- Compact reference algebra (cheap, no Player generation) ----
export function fieldRefs(chain: ChainView, k: number): Ref[] {
  chainCounters.refWalks++;
  placementRounds(chain.base.playerCount);
  let field: Ref[] = Array.from({ length: chain.base.playerCount }, (_, index) => ({ kind: 'original', index }));
  for (let j = 1; j < k; j++) field = nextRefsFrom(chain, j, field);
  cycle(chain, k);
  return field;
}
export const parentRefs = (chain: ChainView, k: number, field = fieldRefs(chain, k)): [Ref, Ref][] => {
  const r = practiceRanking(chain, k);
  return Array.from({ length: half(chain) }, (_, p) => [field[r[2 * p]!]!, field[r[2 * p + 1]!]!]);
};
export const childRefs = (chain: ChainView, k: number): Ref[] => Array.from({ length: half(chain) }, (_, pairIndex) => ({ kind: 'child', practiceNumber: k, pairIndex }));
export function qualifierSeedRefs(chain: ChainView, k: number, field = fieldRefs(chain, k)): Ref[] {
  const r = practiceRanking(chain, k);
  return [...r.slice(half(chain)).map(i => field[i]!), ...childRefs(chain, k)];
}
/** One cycle of ref algebra from an already-known field k (O(N); no history walk). */
export function nextRefsFrom(chain: ChainView, k: number, field: Ref[]): Ref[] {
  const r = practiceRanking(chain, k), q = qualifierRanking(chain, k), seeds = qualifierSeedRefs(chain, k, field);
  return [...r.slice(0, half(chain)).map(i => field[i]!), ...q.slice(0, half(chain)).map(i => seeds[i]!)];
}
export const nextRefs = (chain: ChainView, k: number) => nextRefsFrom(chain, k, fieldRefs(chain, k));

/** Final verified population; historical practice-main-(P+1)-field-v1 metadata is unchanged. */
export function postPracticeFingerprint(chain: ChainView): string {
  for (let k = 1; k <= chain.practiceTournaments; k++) {
    practiceRanking(chain, k); qualifierRanking(chain, k);
    if (!cycle(chain, k).record?.nextFingerprint) throw new Error('Practice phase is not fully verified.');
  }
  const fp = cycle(chain, chain.practiceTournaments).record?.nextFingerprint;
  if (!fp) throw new Error('Post-Practice population is not verified.');
  return fp;
}
export function postPracticeRefs(chain: ChainView): Ref[] { postPracticeFingerprint(chain); return nextRefs(chain, chain.practiceTournaments); }
/** Exact CURRENT post-Practice field (Engine v2: replayed through every saved Practice/Qualifier). */
export function buildPostPracticeField(chain: ChainView, practice?: TournamentInput, progress?: (done: number, total: number) => void): Player[] {
  postPracticeFingerprint(chain);
  return buildField(chain, chain.practiceTournaments + 1, practice, progress);
}
export const postPracticePlayers = buildPostPracticeField;

// ---- Deterministic keys and fingerprint metadata ----
/** Metadata hashed before Player states. k=1 keeps the historical first-cycle shape exactly. */
export function cycleSpec(chain: ChainView, k: number) {
  const main = cycle(chain, k).main, base = { shape: chain.base.shape, birth: chain.base.birth, seed: chain.base.seed, playerCount: chain.base.playerCount, practiceResultHash: main?.resultHash ?? '', ranking: practiceRanking(chain, k) };
  return k === 1 ? base : { ...base, practiceNumber: k, entryFingerprint: entryFingerprint(chain, k) };
}
export function childKey(chain: ChainView, k: number, p: number, field = fieldRefs(chain, k)): string {
  const r = practiceRanking(chain, k), hash = cycle(chain, k).main?.resultHash ?? '', s = chain.base.seed, a = r[2 * p], b = r[2 * p + 1];
  if (a === undefined || b === undefined) throw new Error('Invalid child index.');
  const head = `${s}|${chainEngine(chain)}|${RANDOM_VERSION}|${chainReproduction(chain)}|${hash}`;
  if (k === 1) return `${head}|parents/${a}-${b}|practice-main/1/reproduction/pair/${p}/child/0`;
  return `${head}|entry/${entryFingerprint(chain, k)}|parents/${refKey(field[a]!)}-${refKey(field[b]!)}|practice-main/${k}/reproduction/pair/${p}/child/0`;
}

// ---- Iterative Player reconstruction (O(cycles × N), never recursive per Player) ----
/** Instrumentation only: Players generated by buildField (originals) and makeChildren (children). Never affects output. */
export const reconstructionCounters = { originals: 0, children: 0 };
/** Instrumentation only: full-history ref walks (fieldRefs from cycle 1) and Player-state fingerprint passes. */
export const chainCounters = { refWalks: 0, fingerprintPasses: 0 };
export function makeChildren(chain: ChainView, k: number, field: readonly Player[], refs = fieldRefs(chain, k), progress?: (done: number, total: number) => void): Player[] {
  const r = practiceRanking(chain, k), { shape, birth } = chain.base;
  if (field.length !== chain.base.playerCount) throw new Error('Field size mismatch.');
  return Array.from({ length: half(chain) }, (_, p) => {
    reconstructionCounters.children++;
    const child = reproducePlayer(field[r[2 * p]!]!, field[r[2 * p + 1]!]!, shape, birth, childKey(chain, k, p, refs), chainReproduction(chain));
    progress?.(p + 1, half(chain));
    return child;
  });
}
export function qualifierPlayers(chain: ChainView, k: number, field: readonly Player[], children: readonly Player[]): Player[] {
  const r = practiceRanking(chain, k);
  return [...r.slice(half(chain)).map(i => field[i]!), ...children];
}
export function nextPlayers(chain: ChainView, k: number, field: readonly Player[], children: readonly Player[]): Player[] {
  const r = practiceRanking(chain, k), q = qualifierRanking(chain, k), seeds = qualifierPlayers(chain, k, field, children);
  return [...r.slice(0, half(chain)).map(i => field[i]!), ...q.slice(0, half(chain)).map(i => seeds[i]!)];
}
/** Instrumentation only: saved tournaments re-executed to restore Engine v2 Variable state. */
export const replayCounters = { tournaments: 0 };
/**
 * Engine v2 state advance for ONE saved cycle j, mutating Player objects exactly as the live run did:
 * Practice j replay (field -> post-Practice state, verified against the saved result) -> children from
 * the post-Practice parents -> Qualifier j replay on [bottom half, children] (verified) -> next field
 * [top half (post-Practice state), Qualifier winners (post-Qualifier state)].
 */
export function replayCycle(chain: ChainView, j: number, field: Player[], refs: Ref[], practice: TournamentInput | undefined, progress?: () => void): { post: Player[]; children: Player[]; next: Player[] } {
  const c = cycle(chain, j), stateful = isStatefulChain(chain);
  if (stateful && !practice) throw new Error('Practice input is required to replay Engine v2 Player state.');
  if (stateful) { replayCounters.tournaments++; replayCompleted(practice!, field, c.main, mainIdentity(j)); }
  const children = makeChildren(chain, j, field, refs, progress);
  if (stateful) { replayCounters.tournaments++; replayCompleted(practice!, qualifierPlayers(chain, j, field, children), c.qualifier, qualifierIdentity(j)); }
  return { post: field, children, next: nextPlayers(chain, j, field, children) };
}
/**
 * Exact ordered Players entering Practice k (k = P+1: the post-Practice field) with their CURRENT
 * Engine v2 Variables: Generation 0 is regenerated, then every saved cycle before k is replayed
 * in deterministic match order (see replayCycle). Rankings/keys alone are not enough under v2.
 */
export function buildField(chain: ChainView, k: number, practice?: TournamentInput, progress?: (done: number, total: number) => void): Player[] {
  if (!Number.isInteger(k) || k < 1 || k > chain.practiceTournaments + 1) throw new Error('Invalid Practice number.');
  const { shape, birth, seed, playerCount } = chain.base, total = playerCount + (k - 1) * playerCount / 2;
  if (practice && (practice.seed !== seed || practice.playerCount !== playerCount || (practice.stage ?? 'practice') !== 'practice')) throw new Error('Practice replay input does not match this League.');
  let done = 0;
  let field = Array.from({ length: playerCount }, (_, i) => { reconstructionCounters.originals++; const p = createInitialPlayer(shape, birth, seed, i); progress?.(++done, total); return p; });
  let refs = fieldRefs(chain, 1);
  for (let j = 1; j < k; j++) {
    field = replayCycle(chain, j, field, refs, practice, () => progress?.(++done, total)).next; refs = nextRefsFrom(chain, j, refs);
  }
  return field;
}
async function chainHash(meta: unknown, players: readonly Player[], shape: PopulationSpec['shape'], progress?: (done: number, total: number) => void) {
  chainCounters.fingerprintPasses++;
  let h = await hashValue(meta);
  for (let i = 0; i < players.length; i++) { h = await fingerprintStep(h, i, assertPlayer(players[i]!, shape)); progress?.(i + 1, players.length); }
  return h;
}
const meta = (chain: ChainView, k: number, purpose: 'descendants' | 'next', refs: Ref[], qualifierHash: string | null) =>
  ({ purpose, version: purpose === 'next' ? nextPopulationVersion(k) : chainReproduction(chain), engine: chainEngine(chain), random: RANDOM_VERSION, reproduction: chainReproduction(chain), spec: cycleSpec(chain, k), refs, qualifierHash });
export const descendantFingerprint = (chain: ChainView, k: number, children: readonly Player[], progress?: (d: number, t: number) => void) =>
  chainHash(meta(chain, k, 'descendants', childRefs(chain, k), null), children, chain.base.shape, progress);
/** `refs` = the exact next-field refs when already known (live session); defaults to the full walk. */
export function nextFingerprint(chain: ChainView, k: number, next: readonly Player[], progress?: (d: number, t: number) => void, refs?: Ref[]) {
  const q = cycle(chain, k).qualifier?.resultHash;
  if (!q) throw new Error(`Qualifier ${k} is not complete.`);
  return chainHash(meta(chain, k, 'next', refs ?? nextRefs(chain, k), q), next, chain.base.shape, progress);
}
/** Fingerprint of the exact ordered field entering Practice k (Generation 0 for k=1). */
export const fieldFingerprint = (chain: ChainView, k: number, field: readonly Player[], progress?: (d: number, t: number) => void) =>
  k === 1 ? populationFingerprint(chain.base, progress, i => assertPlayer(field[i]!, chain.base.shape)) : nextFingerprint(chain, k - 1, field, progress);

/**
 * One Player by compact reference (inspector) at its BIRTH state: originals as created, children as
 * born after Practice k (from replayed post-Practice parents). Current persistent state is not shown.
 */
export function playerFor(chain: ChainView, ref: Ref, practice?: TournamentInput): Player {
  if (ref.kind === 'original') {
    if (!Number.isInteger(ref.index) || ref.index < 0 || ref.index >= chain.base.playerCount) throw new Error('Invalid original Player.');
    return createInitialPlayer(chain.base.shape, chain.base.birth, chain.base.seed, ref.index);
  }
  if (!Number.isInteger(ref.pairIndex) || ref.pairIndex < 0 || ref.pairIndex >= half(chain)) throw new Error('Invalid child.');
  const stateful = isStatefulChain(chain);
  if (stateful && !practice) throw new Error('Practice input is required to rebuild Engine v2 descendants.');
  const field = buildField(chain, ref.practiceNumber, practice);
  if (stateful) replayCompleted(practice!, field, cycle(chain, ref.practiceNumber).main, mainIdentity(ref.practiceNumber));
  return makeChildren(chain, ref.practiceNumber, field)[ref.pairIndex]!;
}
export function refLabel(ref: Ref): string {
  return ref.kind === 'original' ? `Player ${ref.index + 1}` : `Child from Practice ${ref.practiceNumber} ranks ${ref.pairIndex * 2 + 1}+${ref.pairIndex * 2 + 2}`;
}
/** One level of lineage only; deeper ancestry stays compact. */
export function parentsLabel(chain: ChainView, ref: Ref): string | null {
  if (ref.kind === 'original') return null;
  const [a, b] = parentRefs(chain, ref.practiceNumber)[ref.pairIndex] ?? [];
  return a && b ? `${refLabel(a)} + ${refLabel(b)}` : null;
}

// ---- Next-milestone state machine (pure; foundation for a later Play All) ----
export type Milestone =
  | { kind: 'create-original-population' }
  | { kind: 'practice-main'; practiceNumber: number; resume: boolean }
  | { kind: 'descendants'; practiceNumber: number }
  | { kind: 'practice-qualifier'; practiceNumber: number; resume: boolean }
  | { kind: 'verify-next-population'; practiceNumber: number }
  | { kind: 'practice-phase-complete' }
  | { kind: 'championship'; resume: boolean }
  | { kind: 'freeze-champion' }
  | { kind: 'championship-phase-complete' }
  | { kind: 'exhibition'; resume: boolean }
  | { kind: 'competition-complete' };
type Status = 'running' | 'completed' | null;
export interface MilestoneState { populationReady: boolean; practiceTournaments: number; cycles: { main: Status; descendants: boolean; qualifier: Status; next: boolean }[]; championship?: Status; championFrozen?: boolean; exhibition?: Status; competitionCompleted?: boolean }
export function nextMilestone(s: MilestoneState): Milestone {
  if (!s.populationReady) return { kind: 'create-original-population' };
  for (let k = 1; k <= s.practiceTournaments; k++) {
    const c = s.cycles[k - 1] ?? { main: null, descendants: false, qualifier: null, next: false };
    if (c.main !== 'completed') return { kind: 'practice-main', practiceNumber: k, resume: c.main === 'running' };
    if (!c.descendants) return { kind: 'descendants', practiceNumber: k };
    if (c.qualifier !== 'completed') return { kind: 'practice-qualifier', practiceNumber: k, resume: c.qualifier === 'running' };
    if (!c.next) return { kind: 'verify-next-population', practiceNumber: k };
  }
  if (s.championship === undefined) return { kind: 'practice-phase-complete' };
  if (s.championship !== 'completed') return { kind: 'championship', resume: s.championship === 'running' };
  if (!s.championFrozen) return { kind: 'freeze-champion' };
  if (s.exhibition === 'completed' && s.competitionCompleted) return { kind: 'competition-complete' };
  return { kind: 'exhibition', resume: s.exhibition === 'running' };
}
export const milestoneState = (chain: ChainView, populationReady = true): MilestoneState => ({ populationReady, practiceTournaments: chain.practiceTournaments,
  cycles: chain.cycles.map(c => ({ main: c.main?.status ?? null, descendants: !!c.record, qualifier: c.qualifier?.status ?? null, next: !!c.record?.nextFingerprint })) });
export function milestoneLabel(m: Milestone, practiceTournaments?: number): string {
  switch (m.kind) {
    case 'create-original-population': return 'Create original Players';
    case 'practice-main': return `${m.resume ? 'Resume' : 'Play'} Practice Tournament ${m.practiceNumber}`;
    case 'descendants': return `Create descendants ${m.practiceNumber}`;
    case 'practice-qualifier': return `${m.resume ? 'Resume' : 'Play'} Qualifier ${m.practiceNumber}`;
    case 'verify-next-population': return m.practiceNumber === practiceTournaments ? 'Verify post-Practice population' : `Verify Practice ${m.practiceNumber + 1} population`;
    case 'practice-phase-complete': return 'Practice phase complete';
    case 'championship': return `${m.resume ? 'Resume' : 'Play'} Championship`;
    case 'freeze-champion': return 'Verify & freeze Champion';
    case 'championship-phase-complete': return 'Championship complete';
    case 'exhibition': return `${m.resume ? 'Resume' : 'Run'} Exhibition`;
    case 'competition-complete': return 'Competition complete';
  }
}
