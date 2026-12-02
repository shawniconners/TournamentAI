import { z } from 'zod';
import { microConfigSchema, MICRO_VERSION, type MicroResult } from './config';
import { assertPlayer, type Player, type BirthSpec } from '../engine/player';
import { canonicalPlayer } from '../engine/population';
import { canonical } from '../tournament/validation';
import { fileSha256 } from '../lab/stage-files';
import { BASELINES, evaluateBall, accumulator, accumulate, metrics, improvement, type Metrics } from '../exhibition/evaluator';
import type { FeltShape } from '../racket/felt';

export const MICRO_EXHIBITION_VERSION = 'micro-exhibition-v1';
export const MICRO_EXHIBITION_ERROR = 'Blind Exhibition unavailable. Check the frozen run and verified source; first-slice limits are 4 MiB, 10,000 Balls and 10 million scoring or initialization operations. No holdout was truncated.';
const hex = z.string().regex(/^[0-9a-f]{64}$/);
const nums = z.array(z.number().finite()).max(12000);
const playerSchema = z.object({
  racket: z.object({ instructions: z.array(z.object({ op: z.number().int(), dst: z.number().int(), a: z.number().int(), b: z.number().int() }).strict()).max(10000), constants: nums, variables: nums }).strict(),
  dna: nums, mutation: z.object({ racketSwap: nums, racketReplace: nums, dnaRedistribute: nums }).strict(),
}).strict();
export const microExhibitionRequestSchema = z.object({ version: z.literal(MICRO_VERSION), config: microConfigSchema,
  source: z.object({ hopperId: z.string().uuid(), name: z.string().max(512), sourceSha256: hex, practiceSha256: hex, championshipSha256: hex }).strict(),
  champion: playerSchema, championIdentity: z.string().regex(/^(original\/[01]|child\/[1-9][0-9]{0,6}\/0)$/), championFingerprint: hex, provenanceFingerprint: hex,
  completed: z.number().int().min(1).max(1000000),
}).strict();
export type MicroExhibitionRequest = z.infer<typeof microExhibitionRequestSchema>;
/** All validation failures collapse to a fixed error, never echo private or client input. */
export function parseMicroExhibitionRequest(value: unknown): MicroExhibitionRequest {
  try {
    if (new TextEncoder().encode(JSON.stringify(value)).length > 2 * 1024 * 1024) throw new Error();
    const r = microExhibitionRequestSchema.parse(value);
    if (r.completed !== r.config.cycles || r.source.hopperId !== r.config.hopperId) throw new Error();
    if (r.championIdentity.startsWith('child/') && Number(r.championIdentity.split('/')[1]) > r.completed) throw new Error();
    assertPlayer(r.champion, r.config.shape);
    return r;
  } catch { throw new Error(MICRO_EXHIBITION_ERROR); }
}
export function exhibitionRequest(r: MicroResult): MicroExhibitionRequest {
  return { version: r.version as typeof MICRO_VERSION, config: r.config, source: r.source, champion: r.champion, championIdentity: r.championIdentity, championFingerprint: r.championFingerprint, provenanceFingerprint: r.provenanceFingerprint, completed: r.completed };
}
/** Byte-identical to Micro v2 finish commitment; identity is a separate unverified client claim. */
export const microProvenance = (r: MicroExhibitionRequest, birth: BirthSpec) => fileSha256(canonical({ version: r.version, engine: 'tai-engine-v7', tennis: 'tai-tennis-v8', config: r.config, birth, source: r.source, championFingerprint: r.championFingerprint }));
export interface ReferenceRow { name: string; metrics: Metrics; wins: number; ties: number; losses: number; maeImprovementPct: number | null }
export interface MicroExhibitionResult {
  version: typeof MICRO_EXHIBITION_VERSION; attestation: 'client-computed, not independently server-replayed';
  totalBalls: number; champion: Metrics; references: ReferenceRow[];
  sourceFingerprint: string; resultFingerprint: string; championFingerprint: string; provenanceFingerprint: string;
}
/** Single pass, six scalar accumulators; no trace, Ball IDs, predictions, targets or history in output. */
export function scoreMicroExhibition(champion: Player, originals: readonly [Player, Player], shape: FeltShape, balls: readonly { stage: string; values: readonly number[] }[]) {
  [champion, ...originals].forEach(p => assertPlayer(p, shape));
  const before = [champion, ...originals].map(canonicalPlayer);
  if (!balls.length) throw new Error('Empty Exhibition.');
  const total = accumulator(), refs = ['original/0', 'original/1', ...BASELINES].map(name => ({ name, a: accumulator(), wins: 0, ties: 0, losses: 0 }));
  for (const ball of balls) {
    if (ball.stage !== 'exhibition') throw new Error('Wrong stage.');
    const e = evaluateBall(champion, shape, ball.values);
    const evaluations = [evaluateBall(originals[0], shape, ball.values).champion, evaluateBall(originals[1], shape, ball.values).champion, ...BASELINES.map(b => e.baselines[b])];
    accumulate(total, e.champion);
    refs.forEach((r, i) => { const v = evaluations[i]; if (!v) throw new Error('Missing reference.'); accumulate(r.a, v); if (e.champion.absoluteError < v.absoluteError) r.wins++; else if (e.champion.absoluteError === v.absoluteError) r.ties++; else r.losses++; });
  }
  if ([champion, ...originals].some((p,i) => canonicalPlayer(p) !== before[i])) throw new Error('Frozen state changed.');
  const m = metrics(total);
  const references = refs.map(r => { const rm = metrics(r.a); return { name: r.name, metrics: rm, wins: r.wins, ties: r.ties, losses: r.losses, maeImprovementPct: improvement(m.mae, rm.mae) }; });
  if ([m, ...references.map(r => r.metrics)].some(r => !Number.isFinite(r.mae) || !Number.isFinite(r.rmse))) throw new Error('Nonfinite aggregate.');
  return { totalBalls: balls.length, champion: m, references };
}