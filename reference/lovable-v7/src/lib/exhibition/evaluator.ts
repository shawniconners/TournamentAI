import { z } from 'zod';
import { assertPlayer, type Player } from '../engine/player';
import { canonicalPlayer } from '../engine/population';
import { executeFelt, feltNum, type FeltShape } from '../racket/felt';
import { hashValue } from '../tournament/validation';
/**
 * exhibition-v2 (Engine v2 and v3): evaluates the post-Championship champion-v2 state. Every Ball starts from
 * the SAME frozen Champion Variables with PreviousShot 0; Felt changes a temporary copy that is
 * discarded after that Ball (no cross-Ball learning). exhibition-v1 results remain readable.
 */
export const EXHIBITION_VERSION = 'exhibition-v2';
export const EXHIBITION_VERSIONS = ['exhibition-v1', EXHIBITION_VERSION] as const;
export const EXHIBITION_BASELINE_VERSION = 'exhibition-baselines-v1';
export const EXHIBITION_METRIC_VERSION = 'absolute-error-v1';
export const BASELINES = ['lastValue', 'visibleMean', 'linearExtrapolation'] as const;
export type Baseline = typeof BASELINES[number];
const ballSchema = z.object({ id: z.string().min(1), stage: z.literal('exhibition'), values: z.array(z.number().finite()).length(100) }).strict();
export const inputSchema = z.object({ stage: z.literal('exhibition'), hoppers: z.array(z.object({ id: z.string().min(1), balls: z.array(ballSchema).nonempty() }).strict()).nonempty() }).strict().superRefine((input, ctx) => {
 if (new Set(input.hoppers.map(h => h.id)).size !== input.hoppers.length) ctx.addIssue({ code: 'custom', message: 'Duplicate Hopper.' });
 for (const h of input.hoppers) if (new Set(h.balls.map(b => b.id)).size !== h.balls.length) ctx.addIssue({ code: 'custom', message: 'Duplicate Ball.' });
});
export type ExhibitionInput = z.infer<typeof inputSchema>;
const count = z.number().int().nonnegative(), number = z.number().finite().nonnegative();
const metricsSchema = z.object({ count: count.positive(), mae: number, rmse: number, exactHits: count }).strict();
const baselinesSchema = z.object({ lastValue: metricsSchema, visibleMean: metricsSchema, linearExtrapolation: metricsSchema }).strict();
const comparisonSchema = z.object({ wins: count, ties: count, losses: count, maeImprovementPct: z.number().finite().nullable(), rmseImprovementPct: z.number().finite().nullable() }).strict();
export const resultSchema = z.object({ exhibitionVersion: z.enum(EXHIBITION_VERSIONS), baselineVersion: z.literal(EXHIBITION_BASELINE_VERSION), metricVersion: z.literal(EXHIBITION_METRIC_VERSION), totalBalls: count.positive(), hopperCount: count.positive(), hoppers: z.array(z.object({ id: z.string().min(1), champion: metricsSchema, baselines: baselinesSchema }).strict()).nonempty(), champion: metricsSchema, baselines: baselinesSchema, comparisons: z.object({ lastValue: comparisonSchema, visibleMean: comparisonSchema, linearExtrapolation: comparisonSchema }).strict(), traceHash: z.string().regex(/^[0-9a-f]{64}$/) }).strict();
export type ExhibitionResult = z.infer<typeof resultSchema>;
export type Metrics = z.infer<typeof metricsSchema>;
export function baselinePredictions(visible: readonly number[]): Record<Baseline, number> {
 if (visible.length !== 99 || visible.some(v => !Number.isFinite(v))) throw new Error('Expected 99 finite visible inputs.');
 const v = visible.map(feltNum), last = v[98], previous = v[97];
 if (last === undefined || previous === undefined) throw new Error('Missing visible input.');
 let sum = 0; for (const x of v) sum += x;
 return { lastValue: feltNum(last), visibleMean: feltNum(sum / 99), linearExtrapolation: feltNum(last + (last - previous)) };
}
export interface Evaluation { prediction: number; absoluteError: number; squaredError: number; exactHit: boolean }
const score = (prediction: number, target: number): Evaluation => { const absoluteError = Math.abs(prediction - target); return { prediction, absoluteError, squaredError: absoluteError ** 2, exactHit: prediction === target }; };
/** One independent Ball: fresh copy of the frozen Champion Variables, PreviousShot 0; the copy is discarded. */
export function evaluateBall(player: Player, shape: FeltShape, values: readonly number[]) {
 if (values.length !== 100 || values.some(v => !Number.isFinite(v))) throw new Error('Expected 100 finite Ball values.');
 const visible = values.slice(0, 99), target = feltNum(values[99] ?? NaN);
 const frozen = player.racket.variables, snapshot = frozen.slice();
 const execution = executeFelt(player.racket, shape, visible, 0); // works on racket.variables.map(feltNum): a copy
 if (player.racket.variables !== frozen || frozen.length !== snapshot.length || frozen.some((v, i) => !Object.is(v, snapshot[i]))) throw new Error('Frozen Champion state changed; Exhibition aborted.');
 if (!Number.isFinite(execution.shot) || execution.variables.some(v => !Number.isFinite(v))) throw new Error('Invalid Champion execution; Exhibition aborted.');
 const predictions = baselinePredictions(visible);
 return { target, champion: score(execution.shot, target), baselines: Object.fromEntries(BASELINES.map(b => [b, score(predictions[b], target)])) as Record<Baseline, Evaluation> };
}
export interface Accumulator { count: number; absoluteSum: number; squaredSum: number; exactHits: number }
export const accumulator = (): Accumulator => ({ count: 0, absoluteSum: 0, squaredSum: 0, exactHits: 0 });
export function accumulate(a: Accumulator, e: Evaluation) { a.count++; a.absoluteSum += e.absoluteError; a.squaredSum += e.squaredError; if (e.exactHit) a.exactHits++; }
export const metrics = (a: Accumulator): Metrics => { if (!a.count) throw new Error('Empty evaluation.'); return { count: a.count, mae: a.absoluteSum / a.count, rmse: Math.sqrt(a.squaredSum / a.count), exactHits: a.exactHits }; };
export const improvement = (champion: number, baseline: number) => baseline === 0 ? null : ((baseline - champion) / baseline) * 100;
export const traceHash = (records: readonly unknown[]) => hashValue(records);
export async function evaluateExhibition(player: Player, shape: FeltShape, value: ExhibitionInput, progress?: (ballsCompleted: number, totalBalls: number) => void): Promise<ExhibitionResult> {
 const input = inputSchema.parse(value); assertPlayer(player, shape); const before = canonicalPlayer(player);
 const overall = accumulator(), bs = Object.fromEntries(BASELINES.map(b => [b, accumulator()])) as Record<Baseline, Accumulator>;
 const comparisons = Object.fromEntries(BASELINES.map(b => [b, { wins: 0, ties: 0, losses: 0, maeImprovementPct: null as number | null, rmseImprovementPct: null as number | null }])) as ExhibitionResult['comparisons'];
 const records: unknown[] = [], hoppers: ExhibitionResult['hoppers'][number][] = [], totalBalls = input.hoppers.reduce((n, h) => n + h.balls.length, 0);
 let index = 0;
 for (const h of input.hoppers) {
  const local = accumulator(), lbs = Object.fromEntries(BASELINES.map(b => [b, accumulator()])) as Record<Baseline, Accumulator>;
  for (const ball of h.balls) {
   const e = evaluateBall(player, shape, ball.values); accumulate(overall, e.champion); accumulate(local, e.champion);
   for (const b of BASELINES) { accumulate(bs[b], e.baselines[b]); accumulate(lbs[b], e.baselines[b]); const comparison = comparisons[b]; if (e.champion.absoluteError < e.baselines[b].absoluteError) comparison.wins++; else if (e.champion.absoluteError === e.baselines[b].absoluteError) comparison.ties++; else comparison.losses++; }
   records.push({ globalIndex: index, hopperId: h.id, ballId: ball.id, target: e.target, champion: { prediction: e.champion.prediction, absoluteError: e.champion.absoluteError }, baselines: Object.fromEntries(BASELINES.map(b => [b, { prediction: e.baselines[b].prediction, absoluteError: e.baselines[b].absoluteError }])) });
   index++; progress?.(index, totalBalls);
  }
  hoppers.push({ id: h.id, champion: metrics(local), baselines: Object.fromEntries(BASELINES.map(b => [b, metrics(lbs[b])])) as ExhibitionResult['baselines'] });
 }
 if (canonicalPlayer(player) !== before) throw new Error('Frozen Champion state changed; Exhibition aborted.');
 const champion = metrics(overall), baselines = Object.fromEntries(BASELINES.map(b => [b, metrics(bs[b])])) as ExhibitionResult['baselines'];
 for (const b of BASELINES) { comparisons[b].maeImprovementPct = improvement(champion.mae, baselines[b].mae); comparisons[b].rmseImprovementPct = improvement(champion.rmse, baselines[b].rmse); }
 return validateResult({ exhibitionVersion: EXHIBITION_VERSION, baselineVersion: EXHIBITION_BASELINE_VERSION, metricVersion: EXHIBITION_METRIC_VERSION, totalBalls, hopperCount: hoppers.length, hoppers, champion, baselines, comparisons, traceHash: await traceHash(records) });
}
export function validateResult(value: unknown): ExhibitionResult {
 const r = resultSchema.parse(value);
 if (r.hopperCount !== r.hoppers.length || new Set(r.hoppers.map(h => h.id)).size !== r.hopperCount || r.hoppers.reduce((n,h) => n+h.champion.count,0) !== r.totalBalls) throw new Error('Exhibition Hopper totals mismatch.');
 const close = (a: number, b: number) => Math.abs(a-b) <= 1e-12 * Math.max(1, Math.abs(a), Math.abs(b));
 for (const key of ['champion', ...BASELINES] as const) {
  const m = key === 'champion' ? r.champion : r.baselines[key]; const locals = r.hoppers.map(h => key === 'champion' ? h.champion : h.baselines[key]);
  if (m.count !== r.totalBalls || m.exactHits > m.count || locals.some((x,i) => x.count !== r.hoppers[i]?.champion.count || x.exactHits>x.count || x.rmse+1e-12<x.mae) || locals.reduce((n,x)=>n+x.exactHits,0)!==m.exactHits || !close(m.mae,locals.reduce((n,x)=>n+x.mae*x.count,0)/r.totalBalls) || !close(m.rmse,Math.sqrt(locals.reduce((n,x)=>n+x.rmse*x.rmse*x.count,0)/r.totalBalls))) throw new Error('Exhibition metric totals mismatch.');
 }
 for (const b of BASELINES) { const c = r.comparisons[b]; if (c.wins+c.ties+c.losses!==r.totalBalls || c.maeImprovementPct!==improvement(r.champion.mae,r.baselines[b].mae) || c.rmseImprovementPct!==improvement(r.champion.rmse,r.baselines[b].rmse)) throw new Error('Exhibition comparison mismatch.'); }
 return r;
}
