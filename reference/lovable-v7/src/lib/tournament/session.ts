import type { Player } from '../engine/player';
import {
  buildField, buildPostPracticeField, descendantFingerprint, entryFingerprint, fieldFingerprint, makeChildren,
  isStatefulChain, mainIdentity, nextFingerprint, nextPlayers, postPracticeFingerprint, type ChainView,
} from './chain';
import { replayCompleted } from './placement';
import type { TournamentInput } from './types';

export type SessionPhase = 'field' | 'verify-field' | 'descendants' | 'verify-descendants' | 'next';
type Progress = (phase: SessionPhase, done: number, total: number) => void;
interface Current { key: string; k: number; field: Player[]; kids: { fingerprint: string; players: Player[] } | null }

/**
 * Long-lived in-memory Practice session for one uninterrupted League run.
 *
 * Holds only the verified field entering Practice k (k = P+1 is the post-Practice field) and,
 * once made, its descendants. Advancing a cycle derives field k+1 from field k + children k
 * (O(N)), instead of rebuilding Generation 0 and every prior cycle (O(k·N)).
 *
 * Safety: persisted fingerprints stay authoritative. Every reuse re-hashes the cached Players and
 * compares against the persisted fingerprint; any mismatch discards memory and falls back to one
 * full forward reconstruction, which throws if the persisted history itself does not verify.
 * A new Worker (reload/interruption) simply starts empty and hydrates once.
 *
 * Engine v2 (manual screens / Championship Worker only): cached fields are ENTRY states; children
 * and next populations replay the saved tournaments on deep copies (practice input required), so
 * the cache itself is never mutated by play and every reuse stays fingerprint-verified.
 */
export class PracticeSession {
  private cur: Current | null = null;
  /** Full-history reconstructions performed (instrumentation). */
  hydrations = 0;
  constructor(private progress?: Progress) {}

  private on = (phase: SessionPhase) => this.progress ? (d: number, t: number) => this.progress!(phase, d, t) : undefined;
  private static key = (c: ChainView) => `${c.base.seed}|${c.populationFingerprint}|${c.base.playerCount}|${c.practiceTournaments}`;
  private expected(chain: ChainView, k: number) { return k <= chain.practiceTournaments ? entryFingerprint(chain, k) : postPracticeFingerprint(chain); }
  private hash(chain: ChainView, k: number, field: Player[]) {
    return k <= chain.practiceTournaments ? fieldFingerprint(chain, k, field, this.on('verify-field')) : nextFingerprint(chain, k - 1, field, this.on('verify-field'));
  }
  reset() { this.cur = null; }
  get cachedPracticeNumber() { return this.cur?.k ?? null; }

  /** Verified ordered field entering Practice k (1..P), or the post-Practice field for k = P+1. */
  async field(chain: ChainView, k: number, practice?: TournamentInput): Promise<Player[]> {
    const key = PracticeSession.key(chain), expected = this.expected(chain, k);
    const c = this.cur;
    if (c && c.key === key) {
      if (c.k === k && await this.hash(chain, k, c.field) === expected) return c.field;
      // Promote from the previous cycle if its descendants are cached and still match persisted history.
      if (!isStatefulChain(chain) && c.k === k - 1 && c.kids && chain.cycles[k - 2]?.record?.descendantFingerprint === c.kids.fingerprint) {
        const next = nextPlayers(chain, k - 1, c.field, c.kids.players);
        if (await this.hash(chain, k, next) === expected) { this.cur = { key, k, field: next, kids: null }; return next; }
      }
    }
    this.cur = null;
    this.hydrations++;
    const field = k <= chain.practiceTournaments ? buildField(chain, k, practice, this.on('field')) : buildPostPracticeField(chain, practice, this.on('field'));
    if (await this.hash(chain, k, field) !== expected) {
      throw new Error(k <= chain.practiceTournaments ? `Practice ${k} population fingerprint mismatch. Nothing was played.` : 'Championship entry population fingerprint mismatch. Nothing was played.');
    }
    this.cur = { key, k, field, kids: null };
    return field;
  }

  /** Children of Practice k. Verified against the persisted descendant fingerprint when one exists; `requireRecord` demands it. */
  /** `field` in the result is the post-Practice-k field (Engine v2: replayed on a copy). */
  async children(chain: ChainView, k: number, requireRecord: boolean, practice?: TournamentInput): Promise<{ field: Player[]; players: Player[]; fingerprint: string }> {
    const entry = await this.field(chain, k, practice), c = this.cur!;
    const field = isStatefulChain(chain) ? postPractice(chain, k, entry, practice) : entry, stored = chain.cycles[k - 1]?.record?.descendantFingerprint ?? null;
    if (requireRecord && !stored) throw new Error(`Descendant ${k} fingerprint mismatch. Nothing was played.`);
    if (c.kids) {
      const fp = await descendantFingerprint(chain, k, c.kids.players, this.on('verify-descendants'));
      if (fp === c.kids.fingerprint && (!stored || stored === fp)) return { field, players: c.kids.players, fingerprint: fp };
      c.kids = null;
    }
    const players = makeChildren(chain, k, field, undefined, this.on('descendants'));
    const fingerprint = await descendantFingerprint(chain, k, players, this.on('verify-descendants'));
    if (stored && stored !== fingerprint) throw new Error(requireRecord ? `Descendant ${k} fingerprint mismatch. Nothing was played.` : `Descendant ${k} fingerprint mismatch.`);
    c.kids = { fingerprint, players };
    return { field, players, fingerprint };
  }

  /** Fingerprint of the field entering Practice k+1 (computed once from cached field k + children k). */
  async next(chain: ChainView, k: number, practice?: TournamentInput): Promise<string> {
    const next = isStatefulChain(chain) ? buildField(chain, k + 1, practice) : await (async () => { const { field, players } = await this.children(chain, k, true); return nextPlayers(chain, k, field, players); })();
    const fingerprint = await nextFingerprint(chain, k, next, this.on('next'));
    const stored = chain.cycles[k - 1]?.record?.nextFingerprint;
    if (stored && stored !== fingerprint) throw new Error(`Practice ${k + 1} population fingerprint mismatch.`);
    return fingerprint;
  }
}

function postPractice(chain: ChainView, k: number, entry: readonly Player[], practice?: TournamentInput): Player[] {
  if (!practice) throw new Error('Practice input is required to replay Engine v2 Player state.');
  const field = structuredClone(entry) as Player[];
  replayCompleted(practice, field, chain.cycles[k - 1]?.main ?? null, mainIdentity(k));
  return field;
}
