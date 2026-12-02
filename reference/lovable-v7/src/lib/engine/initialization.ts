import { FLOAT32_MAX, FLOAT32_MIN_NORMAL, feltNum } from "../racket/felt";
import type { PracticeProfileV1 } from "../ballhopper/practice-profile";

/**
 * multi-scale-v1: deterministic, Practice-only League initialization profile (Engine v4). Pure.
 *
 * Input: ONLY each selected BallHopper's stored PracticeProfileV1 `scale.valueP95Absolute`
 * (derived from unique Practice observations; Championship/Exhibition values are never read).
 * combined = max over Hoppers (selection-order invariant). E = ceil(log10(combined)) clamped to
 * [MIN_EXPONENT, MAX_EXPONENT]; combined 0 -> E = 0. Ceiling = 10^E, or FLOAT32_MAX at E = 39.
 * Bands (smallest -> largest) end at E; any band below the float32 normal minimum is dropped and
 * the retained weights are re-allocated, so the stored bands are the actual ones.
 * Bands are GENERATORS for Generation 0 and for REPLACE at the destination position — never clamps.
 */
export const INITIALIZATION_VERSION = "multi-scale-v1" as const;
export const INITIALIZATION_BASIS = "selected-practice-p95-absolute" as const;
export const ALLOCATION_VERSION = "hamilton-min1-even-subset-v1" as const;
/** Smallest decimal exponent whose 10^e is a float32 NORMAL (1e-38 is subnormal -> +0). */
export const MIN_EXPONENT = -37;
/** 10^38 < FLOAT32_MAX < 10^39; exponent 39 maps to FLOAT32_MAX. */
export const MAX_EXPONENT = 39;
export const VARIABLE_WEIGHTS = [20, 20, 15, 15, 15, 10, 5] as const;
export const CONSTANT_WEIGHTS = [15, 15, 15, 15, 10, 10, 8, 5, 4, 3] as const;

export interface InitializationBand { start: number; end: number; count: number; exponent: number; min: number; max: number }
export interface InitializationSource { hopperId: string; valueP95Absolute: number }
export interface InitializationProfile {
  version: typeof INITIALIZATION_VERSION; basis: typeof INITIALIZATION_BASIS; allocation: typeof ALLOCATION_VERSION;
  combinedPracticeP95Absolute: number; workingCeiling: number; ceilingExponent: number;
  sources: InitializationSource[];
  constants: InitializationBand[]; variables: InitializationBand[];
}
export class InitializationError extends Error {}

const pow10 = (e: number) => Number(`1e${e}`);
export const bandMagnitude = (e: number) => (e >= MAX_EXPONENT ? FLOAT32_MAX : pow10(e));

/** Exact smallest integer E with 10^E >= m (decimal-string comparison guards log10 rounding), clamped. */
export function ceilingExponent(m: number): number {
  if (!Number.isFinite(m) || m < 0) throw new InitializationError("Practice magnitude must be a finite nonnegative number.");
  if (m === 0) return 0;
  let e = Math.ceil(Math.log10(m));
  while (pow10(e - 1) >= m) e--;
  while (pow10(e) < m) e++;
  return Math.min(MAX_EXPONENT, Math.max(MIN_EXPONENT, e));
}

/**
 * Exact-sum allocation of `count` positions over `weights` (pinned in tests):
 *  - count >= k: Hamilton / largest remainder (ties -> lower index); then every zero band takes one
 *    slot from the currently largest band (ties -> lower index), ascending.
 *  - count < k: evenly spaced subset of band indices round_half_up(i*(k-1)/(count-1)), one slot each;
 *    count = 1 keeps only the largest band.
 * Returns per-band counts (0 = band omitted).
 */
export function allocate(count: number, weights: readonly number[]): number[] {
  const k = weights.length;
  if (!Number.isInteger(count) || count < 1 || k < 1) throw new InitializationError("Invalid allocation input.");
  const out = new Array<number>(k).fill(0);
  if (count < k) {
    if (count === 1) { out[k - 1] = 1; return out; }
    for (let i = 0; i < count; i++) out[Math.floor((2 * i * (k - 1) + (count - 1)) / (2 * (count - 1)))] = 1;
    return out;
  }
  const W = weights.reduce((a, b) => a + b, 0);
  const rem: { i: number; r: number }[] = [];
  let used = 0;
  weights.forEach((w, i) => { const q = count * w; out[i] = Math.floor(q / W); used += out[i]!; rem.push({ i, r: q % W }); });
  rem.sort((a, b) => b.r - a.r || a.i - b.i);
  for (let j = 0; j < count - used; j++) out[rem[j]!.i]!++;
  for (let i = 0; i < k; i++) if (out[i] === 0) {
    let big = 0; for (let j = 1; j < k; j++) if (out[j]! > out[big]!) big = j;
    out[big]!--; out[i] = 1;
  }
  return out;
}

function bands(count: number, E: number, weights: readonly number[]): InitializationBand[] {
  const k = weights.length;
  const retained = weights.map((w, i) => ({ w, e: E - (k - 1 - i) })).filter((b) => b.e >= MIN_EXPONENT);
  const counts = allocate(count, retained.map((b) => b.w));
  const out: InitializationBand[] = [];
  let start = 0;
  retained.forEach((b, i) => {
    const c = counts[i]!; if (c === 0) return;
    const mag = bandMagnitude(b.e);
    out.push({ start, end: start + c, count: c, exponent: b.e, min: -mag, max: mag });
    start += c;
  });
  return out;
}

/** Pure profile from audited magnitudes. Sources are sorted by Hopper id, so selection order is irrelevant. */
export function profileFromSources(sources: readonly InitializationSource[], shape: { constants: number; variables: number }): InitializationProfile {
  if (!sources.length) throw new InitializationError("Choose at least one BallHopper.");
  const ids = new Set<string>();
  for (const s of sources) {
    if (typeof s.hopperId !== "string" || !s.hopperId || ids.has(s.hopperId)) throw new InitializationError("Each BallHopper may be chosen once.");
    if (typeof s.valueP95Absolute !== "number" || !Number.isFinite(s.valueP95Absolute) || s.valueP95Absolute < 0 || s.valueP95Absolute > FLOAT32_MAX) throw new InitializationError("Practice profile scale is invalid.");
    ids.add(s.hopperId);
  }
  const sorted = [...sources].map((s) => ({ hopperId: s.hopperId, valueP95Absolute: s.valueP95Absolute })).sort((a, b) => (a.hopperId < b.hopperId ? -1 : a.hopperId > b.hopperId ? 1 : 0));
  const combined = Math.max(...sorted.map((s) => s.valueP95Absolute));
  const E = ceilingExponent(combined);
  return {
    version: INITIALIZATION_VERSION, basis: INITIALIZATION_BASIS, allocation: ALLOCATION_VERSION,
    combinedPracticeP95Absolute: combined, workingCeiling: bandMagnitude(E), ceilingExponent: E, sources: sorted,
    constants: bands(shape.constants, E, CONSTANT_WEIGHTS), variables: bands(shape.variables, E, VARIABLE_WEIGHTS),
  };
}

/** Builds from stored Hopper Practice profiles; any Hopper without PracticeProfileV1 blocks (no fallback). */
export function buildInitializationProfile(hoppers: readonly { id: string; name?: string; practiceProfile: PracticeProfileV1 | null | undefined }[], shape: { constants: number; variables: number }): InitializationProfile {
  const missing = hoppers.filter((h) => !h.practiceProfile || h.practiceProfile.profileVersion !== 1 || h.practiceProfile.scope !== "practice");
  if (missing.length) throw new InitializationError(`League creation is blocked: ${missing.map((h) => `“${h.name ?? h.id}”`).join(", ")} ha${missing.length === 1 ? "s" : "ve"} no Practice profile. Automatic initialization uses Practice profiles only; choose BallHoppers built with one.`);
  return profileFromSources(hoppers.map((h) => ({ hopperId: h.id, valueP95Absolute: h.practiceProfile!.scale.valueP95Absolute })), shape);
}

/** Stored profiles must equal an exact rebuild from their own audited sources and the Universe shape. */
export function assertInitializationProfile(p: unknown, shape: { constants: number; variables: number }): InitializationProfile {
  const v = p as InitializationProfile | null;
  if (!v || typeof v !== "object" || v.version !== INITIALIZATION_VERSION || !Array.isArray(v.sources)) throw new InitializationError("Unsupported initialization profile.");
  const rebuilt = profileFromSources(v.sources, shape);
  if (sortedJson(rebuilt) !== sortedJson(v)) throw new InitializationError("Initialization profile does not match its Practice sources.");
  return v;
}

/** Key-sorted JSON (stored jsonb reorders object keys). */
function sortedJson(x: unknown): string {
  if (Array.isArray(x)) return `[${x.map(sortedJson).join(",")}]`;
  if (x && typeof x === "object") return `{${Object.keys(x).sort().map((k) => `${JSON.stringify(k)}:${sortedJson((x as Record<string, unknown>)[k])}`).join(",")}}`;
  return JSON.stringify(x);
}
/** Per-offset band lookup (dense, O(count)). */
export function bandIndex(bs: readonly InitializationBand[], count: number): InitializationBand[] {
  const out: InitializationBand[] = [];
  for (const b of bs) for (let i = b.start; i < b.end; i++) out.push(b);
  if (out.length !== count) throw new InitializationError("Initialization bands do not cover the Universe.");
  return out;
}
export const bandAt = (bs: readonly InitializationBand[], offset: number): InitializationBand => {
  const b = bs.find((x) => offset >= x.start && offset < x.end);
  if (!b) throw new InitializationError("No initialization band for this position.");
  return b;
};
/** Felt-normalized band bounds actually sampled (uniformFelt applies feltNum). */
export const feltBounds = (b: InitializationBand) => [feltNum(b.min), feltNum(b.max)] as const;
export { FLOAT32_MIN_NORMAL };
