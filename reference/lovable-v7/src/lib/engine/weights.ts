import type { Rng } from "./random";
/** Integer weight arrays: N nonnegative integers totaling exactly N. Pure. */
export const neutralWeights = (n: number) => new Array<number>(n).fill(1);

/** REDISTRIBUTE(a,b): T=a+b; x uniform in 0..T inclusive; returns [x, T-x]. */
export function redistributePair(a: number, b: number, rng: Rng): [number, number] {
  const t = a + b, x = rng.uniformInt(t + 1);
  return [x, t - x];
}

export function fisherYates(n: number, rng: Rng): number[] {
  const idx = Array.from({ length: n }, (_, i) => i);
  for (let i = n - 1; i > 0; i--) { const j = rng.uniformInt(i + 1); const t = idx[i]!; idx[i] = idx[j]!; idx[j] = t; }
  return idx;
}

/** Initial Diversity: each pass = shuffle, pair consecutive, REDISTRIBUTE current values. Odd N: last shuffled sits out. */
export function applyDiversityPasses(weights: readonly number[], passes: number, rng: Rng): number[] {
  const w = [...weights];
  for (let p = 0; p < passes; p++) {
    const order = fisherYates(w.length, rng);
    for (let k = 0; k + 1 < order.length; k += 2) {
      const i = order[k]!, j = order[k + 1]!;
      [w[i], w[j]] = redistributePair(w[i]!, w[j]!, rng);
    }
  }
  return w;
}

/**
 * Exact integer normalization to total `target` (Hamilton / largest remainder):
 * q_i = w_i*target/S; take floor; give leftover units to the largest exact remainders
 * (w_i*target mod S), ties to the lowest index.
 *
 * Invalid input is corruption and throws loudly. A valid Player weight array always totals
 * N>0, so an all-zero array must NEVER be silently reset to neutral — that would hide a bug
 * and quietly rewrite a Player's inherited tendencies.
 */
export function normalizeIntegerWeights(weights: readonly number[], target = weights.length): number[] {
  if (!Number.isInteger(target) || target < 0) throw new Error(`normalizeIntegerWeights: target must be a nonnegative integer, got ${target}.`);
  const n = weights.length;
  if (n === 0) {
    if (target > 0) throw new Error(`normalizeIntegerWeights: cannot normalize an empty weight array to total ${target}.`);
    return [];
  }
  for (let i = 0; i < n; i++) {
    const x = weights[i]!;
    if (!Number.isInteger(x) || x < 0) throw new Error(`normalizeIntegerWeights: weight[${i}] must be a nonnegative integer, got ${x}.`);
  }
  const sum = weights.reduce((a, b) => a + b, 0);
  if (sum === 0) throw new Error(`normalizeIntegerWeights: weight array totals 0 (target ${target}); a valid weight array always totals N>0 — refusing to reset it to neutral.`);
  if (sum === target) return [...weights];
  const out = new Array<number>(n), rem = new Array<number>(n);
  let used = 0;
  for (let i = 0; i < n; i++) {
    const p = weights[i]! * target; // < 2^53 for supported sizes
    out[i] = Math.floor(p / sum); rem[i] = p - out[i]! * sum; used += out[i]!;
  }
  const order = Array.from({ length: n }, (_, i) => i).sort((a, b) => rem[b]! - rem[a]! || a - b);
  for (let k = 0; k < target - used; k++) out[order[k]!]!++;
  return out;
}

export function validateWeights(w: unknown, n: number, label: string): string | null {
  if (!Array.isArray(w) || w.length !== n) return `${label} must have ${n} weights.`;
  let sum = 0;
  for (const x of w) { if (!Number.isInteger(x) || x < 0) return `${label} weights must be nonnegative integers.`; sum += x; }
  return sum === n ? null : `${label} weights must total ${n}, got ${sum}.`;
}

/** Exact integer trigger: position fires iff uniformInt(N) < weight (0 never, N always). Snapshot-based. */
export function triggers(snapshot: readonly number[], rng: Rng): number[] {
  const n = snapshot.length, fired: number[] = [];
  for (let i = 0; i < n; i++) if (rng.uniformInt(n) < snapshot[i]!) fired.push(i);
  return fired;
}
