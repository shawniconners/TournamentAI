/** Descriptive statistics only. Inputs are unique Practice observations, never Ball windows.
 * Percentiles use R-7 linear interpolation: index = (n - 1) * p.
 * Standard deviation is population (divide by n). Empty/unrepresentable statistics are null.
 */
export interface ChangeDistribution {
  count: number;
  mean: number | null; median: number | null; stdDev: number | null;
  p05: number | null; p95: number | null;
  medianAbsolute: number | null; p95Absolute: number | null;
}
export interface ValueDistribution extends Omit<ChangeDistribution, "count"> {
  min: number | null; max: number | null;
  p01: number | null; p25: number | null; p75: number | null; p99: number | null;
  zeroFraction: number | null; negativeFraction: number | null;
}
export interface PracticeScale {
  valueP95Absolute: number;
  changeP95Absolute: number | null;
  magnitudeExponent: number; magnitudeBandLower: number; magnitudeBandUpper: number;
  suggestedSeedLower: number; suggestedSeedUpper: number;
  basis: "practice-p95-absolute";
}
export interface PracticeGroupProfile {
  group: string; observationCount: number;
  value: ValueDistribution; change: ChangeDistribution; scale: PracticeScale;
}
export interface PracticeProfileV1 {
  profileVersion: 1; scope: "practice";
  observationCount: number; groupCount: number;
  value: ValueDistribution; change: ChangeDistribution; scale: PracticeScale;
  groups: PracticeGroupProfile[];
}

const representable = (n: number): number | null => Number.isFinite(n) ? (Object.is(n, -0) ? 0 : n) : null;

/** R-7 percentile of already sorted observations, p in [0,1]. */
export function percentile(sorted: readonly number[], p: number): number | null {
  if (p < 0 || p > 1 || !Number.isFinite(p)) throw new Error("Percentile must be in [0,1].");
  if (!sorted.length) return null;
  const index = (sorted.length - 1) * p, lo = Math.floor(index), weight = index - lo;
  const a = sorted[lo], b = sorted[Math.min(lo + 1, sorted.length - 1)];
  if (a === undefined || b === undefined) return null;
  return representable(a * (1 - weight) + b * weight);
}

function distribution(xs: readonly number[]): ChangeDistribution {
  const empty: ChangeDistribution = { count: xs.length, mean: null, median: null, stdDev: null, p05: null, p95: null, medianAbsolute: null, p95Absolute: null };
  // A finite input can have an unrepresentable first difference. Do not clip or invent it.
  if (!xs.length || xs.some((x) => !Number.isFinite(x))) return empty;
  const sorted = [...xs].sort((a, b) => a - b), absolute = xs.map(Math.abs).sort((a, b) => a - b);
  const scale = absolute[absolute.length - 1] ?? 0;
  const normalizedMean = scale === 0 ? 0 : xs.reduce((sum, x) => sum + x / scale / xs.length, 0);
  const variance = scale === 0 ? 0 : xs.reduce((sum, x) => sum + ((x / scale - normalizedMean) ** 2) / xs.length, 0);
  return {
    count: xs.length, mean: representable(normalizedMean * scale), median: percentile(sorted, .5), stdDev: representable(Math.sqrt(variance) * scale),
    p05: percentile(sorted, .05), p95: percentile(sorted, .95), medianAbsolute: percentile(absolute, .5), p95Absolute: percentile(absolute, .95),
  };
}

function values(xs: readonly number[]): ValueDistribution {
  const { count: _count, ...d } = distribution(xs), sorted = [...xs].sort((a, b) => a - b);
  return {
    ...d, min: sorted[0] ?? null, max: sorted[sorted.length - 1] ?? null,
    p01: percentile(sorted, .01), p25: percentile(sorted, .25), p75: percentile(sorted, .75), p99: percentile(sorted, .99),
    zeroFraction: xs.length ? xs.filter((x) => x === 0).length / xs.length : null,
    negativeFraction: xs.length ? xs.filter((x) => x < 0).length / xs.length : null,
  };
}

function scaleHint(value: ValueDistribution, change: ChangeDistribution): PracticeScale {
  const magnitude = value.p95Absolute ?? 0;
  const exponent = magnitude > 0 ? Math.floor(Math.log10(magnitude)) : 0;
  // Round UP to two significant decimal digits (e.g. 1234 -> 1300), not a broad power-of-ten ceiling.
  // All-zero/empty Practice uses ±1 as a finite seed hint, not an inferred data scale.
  const unit = Math.max(Number.MIN_VALUE, 10 ** (exponent - 1));
  const upper = magnitude > 0 ? Math.min(Number.MAX_VALUE, Math.ceil(magnitude / unit) * unit) : 1;
  return {
    valueP95Absolute: magnitude, changeP95Absolute: change.p95Absolute,
    magnitudeExponent: exponent, magnitudeBandLower: Math.max(Number.MIN_VALUE, 10 ** exponent), magnitudeBandUpper: Math.min(Number.MAX_VALUE, 10 ** (exponent + 1)),
    suggestedSeedLower: -upper, suggestedSeedUpper: upper, basis: "practice-p95-absolute",
  };
}

/** Call only with already sliced Practice regions from the engine's prepared series.
 * Each observation is counted once by position, even when equal numeric values repeat.
 * Pool values and WITHIN-group differences; never difference across series boundaries.
 */
export function profilePracticeRegions(regions: readonly { group: string; values: readonly number[] }[]): PracticeProfileV1 {
  const pooled: number[] = [], changes: number[] = [];
  const groups = regions.map(({ group, values: xs }) => {
    const ds: number[] = [];
    for (let i = 1; i < xs.length; i++) {
      const a = xs[i - 1], b = xs[i];
      if (a !== undefined && b !== undefined) ds.push(b - a);
    }
    for (const x of xs) pooled.push(x);
    for (const d of ds) changes.push(d);
    const value = values(xs), change = distribution(ds);
    return { group, observationCount: xs.length, value, change, scale: scaleHint(value, change) };
  });
  const value = values(pooled), change = distribution(changes);
  return { profileVersion: 1, scope: "practice", observationCount: pooled.length, groupCount: groups.length, value, change, scale: scaleHint(value, change), groups };
}

/** Descriptive only; no League/Season pass/fail policy. Undefined zero-scale ratios are null. */
export function comparePracticeScale(a: PracticeProfileV1, b: PracticeProfileV1): { ratio: number | null; exponentGap: number } {
  const x = a.scale.valueP95Absolute, y = b.scale.valueP95Absolute;
  return { ratio: x > 0 && y > 0 ? representable(Math.max(x, y) / Math.min(x, y)) : null, exponentGap: Math.abs(a.scale.magnitudeExponent - b.scale.magnitudeExponent) };
}