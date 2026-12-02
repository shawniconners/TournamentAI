import { isStagedRecipe, pct, type BallHopperRecipe, type LegacyRecipeV0, type RecipeV1 } from "./recipe";
import { BALL_SIZE, isStagedBall, type Ball, type LegacyValidationReport, type Row, type Stage, type StagedBall, type StagePartition, type StagedValidationReport, type ValidationReport } from "./types";
import { toDateMs, toNumber } from "./values";
import { profilePracticeRegions, type PracticeProfileV1 } from "./practice-profile";

/**
 * Deterministic BallHopper engine. Pure functions only (no DOM, no network,
 * no randomness, no clock) so it can run in a Web Worker or on a server.
 */
export const MAX_BALLS = 25_000;

export interface BuildResult { balls: Ball[]; report: ValidationReport; practiceProfile?: PracticeProfileV1 }

/** FNV-1a 32-bit over a string, as 8 hex chars. */
export function fnv1a(input: string, seed = 0x811c9dc5): string {
  let h = seed >>> 0;
  for (let i = 0; i < input.length; i++) { h ^= input.charCodeAt(i); h = Math.imul(h, 0x01000193) >>> 0; }
  return h.toString(16).padStart(8, "0");
}

/** Hash covers id, split (legacy) or stage (v1), and every value. */
export function hashBalls(balls: Ball[]): string {
  let a = 0x811c9dc5, b = 0x01000193 ^ 0x9e3779b9;
  for (const ball of balls) {
    const s = `${ball.id}|${isStagedBall(ball) ? ball.stage : ball.split}|${ball.values.join(",")};`;
    a = parseInt(fnv1a(s, a), 16);
    b = parseInt(fnv1a(s, b), 16);
  }
  return a.toString(16).padStart(8, "0") + b.toString(16).padStart(8, "0");
}

export function sortKey(v: Row[string], as: BallHopperRecipe["sortAs"]): number | string | null {
  if (v === null) return null;
  if (as === "number") return toNumber(v);
  if (as === "date") return toDateMs(v);
  return String(v);
}

export function applyTransform(xs: number[], t: BallHopperRecipe["transform"]): number[] {
  if (t === "none") return xs.slice();
  const out: number[] = [];
  for (let i = 1; i < xs.length; i++) { const a = xs[i - 1]!, b = xs[i]!; out.push(t === "difference" ? b - a : (b - a) / a); }
  return out;
}

/** Integer stage boundaries for a series of n usable values. */
export function partitionSeries(group: string, n: number, r: Pick<RecipeV1, "practiceFraction" | "championshipFraction">): StagePartition {
  const practiceEnd = Math.floor(n * r.practiceFraction);
  const championshipEnd = Math.min(n, Math.floor(n * (r.practiceFraction + r.championshipFraction)));
  return { group, usableValues: n, practiceEnd, championshipEnd, exhibitionEnd: n };
}

export function stageRegion(p: StagePartition, s: Stage): [number, number] {
  return s === "practice" ? [0, p.practiceEnd] : s === "championship" ? [p.practiceEnd, p.championshipEnd] : [p.championshipEnd, p.exhibitionEnd];
}

interface Prepared { keys: string[]; series: Map<string, number[]>; invalidSortRows: number; missingValueRows: number; nonFinite: number }

/** Group → sort → values (drop missing) → transform → drop non-finite. Shared by all recipe versions. */
function prepare(rows: Row[], r: BallHopperRecipe): Prepared {
  let invalidSortRows = 0, missingValueRows = 0, nonFinite = 0;
  const groups = new Map<string, { row: Row; i: number }[]>();
  rows.forEach((row, i) => {
    const g = r.groupByColumn ? (row[r.groupByColumn] === null || row[r.groupByColumn] === undefined ? "(missing)" : String(row[r.groupByColumn])) : "all";
    if (!groups.has(g)) groups.set(g, []);
    groups.get(g)!.push({ row, i });
  });
  const keys = [...groups.keys()].sort((a, b) => (a < b ? -1 : a > b ? 1 : 0));
  const series = new Map<string, number[]>();
  for (const g of keys) {
    let items = groups.get(g)!;
    if (r.sortColumn) {
      const keyed = items.map((it) => ({ ...it, k: sortKey(it.row[r.sortColumn!] ?? null, r.sortAs) }));
      const valid = keyed.filter((it) => it.k !== null);
      invalidSortRows += keyed.length - valid.length;
      const dir = r.sortDirection === "asc" ? 1 : -1;
      valid.sort((a, b) => (a.k! < b.k! ? -dir : a.k! > b.k! ? dir : a.i - b.i));
      items = valid;
    }
    const raw = items.map((it) => toNumber(it.row[r.valueColumn] ?? null));
    const clean = raw.filter((v): v is number => v !== null);
    missingValueRows += raw.length - clean.length;
    const transformed = applyTransform(clean, r.transform);
    const finite = transformed.filter((v) => Number.isFinite(v));
    nonFinite += transformed.length - finite.length;
    series.set(g, finite);
  }
  return { keys, series, invalidSortRows, missingValueRows, nonFinite };
}

function windowStarts(n: number, stride: number): number[] {
  const out: number[] = [];
  for (let s = 0; s + BALL_SIZE <= n; s += stride) out.push(s);
  return out;
}

function commonChecks(balls: Ball[], errors: string[]) {
  if (balls.length > MAX_BALLS) errors.push(`Recipe produces ${balls.length.toLocaleString()} Balls; the local limit is ${MAX_BALLS.toLocaleString()}. Increase the stride.`);
  if (balls.length === 0 && errors.length === 0) errors.push("No Balls could be built. Every group needs at least 100 usable values.");
  const allExactly100 = balls.every((b) => b.values.length === BALL_SIZE);
  const allFinite = balls.every((b) => b.values.every((v) => typeof v === "number" && Number.isFinite(v)));
  if (!allExactly100) errors.push("Some Balls do not contain exactly 100 values.");
  if (!allFinite) errors.push("Some Balls contain non-finite values.");
  return { allExactly100, allFinite };
}

/** v1: partition each series' observations chronologically; keep only windows wholly inside one stage region. */
function runStaged(rows: Row[], r: RecipeV1): { balls: StagedBall[]; report: StagedValidationReport; practiceProfile: PracticeProfileV1 } {
  const p = prepare(rows, r);
  // Slice at the same integer boundary BEFORE profiling. The profiler receives no sealed observations.
  const practiceProfile = profilePracticeRegions(p.keys.map((group) => {
    const values = p.series.get(group) ?? [];
    return { group, values: values.slice(0, partitionSeries(group, values.length, r).practiceEnd) };
  }));
  const errors: string[] = [];
  const balls: StagedBall[] = [];
  const shortGroups: { group: string; length: number }[] = [];
  const partitions: StagePartition[] = [];
  let purged = 0;

  p.keys.forEach((g, gi) => {
    const values = p.series.get(g)!;
    if (values.length < BALL_SIZE) { shortGroups.push({ group: g, length: values.length }); return; }
    const part = partitionSeries(g, values.length, r);
    partitions.push(part);
    const counts: Record<Stage, number> = { practice: 0, championship: 0, exhibition: 0 };
    for (const s of windowStarts(values.length, r.stride)) {
      const e = s + BALL_SIZE;
      const stage: Stage | null = e <= part.practiceEnd ? "practice" : s >= part.practiceEnd && e <= part.championshipEnd ? "championship" : s >= part.championshipEnd ? "exhibition" : null;
      if (!stage) { purged++; continue; }
      counts[stage]++;
      balls.push({ id: `${gi}:${s}`, group: g, start: s, values: values.slice(s, e), stage });
    }
    const missing = (["practice", "championship", "exhibition"] as const).filter((s) => counts[s] === 0);
    if (missing.length) {
      const sizes = `Practice ${part.practiceEnd}, Championship ${part.championshipEnd - part.practiceEnd}, Exhibition ${part.exhibitionEnd - part.championshipEnd} values`;
      errors.push(`${g === "all" ? "The series" : `Series “${g}”`} has ${values.length.toLocaleString()} usable values; at ${pct(r.practiceFraction)} / ${pct(r.championshipFraction)} / ${pct(r.exhibitionFraction)} that gives ${sizes}, so no ${missing.join(" or ")} Ball fits (each stage needs at least ${BALL_SIZE}).`);
    }
  });

  const { allExactly100, allFinite } = commonChecks(balls, errors);
  const byGroup = new Map(partitions.map((x) => [x.group, x]));
  const allWithinStage = balls.every((b) => {
    const part = byGroup.get(b.group);
    if (!part) return false;
    const [lo, hi] = stageRegion(part, b.stage);
    return b.start >= lo && b.start + BALL_SIZE <= hi;
  });
  if (!allWithinStage) errors.push("Some Balls cross a stage boundary.");
  const count = (s: Stage) => balls.filter((b) => b.stage === s).length;
  return {
    balls,
    practiceProfile,
    report: {
      reportVersion: 1,
      sourceRows: rows.length, invalidSortRows: p.invalidSortRows, missingValueRows: p.missingValueRows,
      nonFiniteAfterTransform: p.nonFinite, groups: p.keys.length, shortGroups,
      totalBalls: balls.length, practiceBalls: count("practice"), championshipBalls: count("championship"), exhibitionBalls: count("exhibition"),
      boundaryPurgedBalls: purged, partitions, allWithinStage,
      allExactly100, allFinite, outputHash: hashBalls(balls), deterministic: false, errors, ok: errors.length === 0,
    },
  };
}

/** LEGACY v0: final fraction of each group's Balls is holdout; optional overlap purge. */
function runLegacy(rows: Row[], r: LegacyRecipeV0): BuildResult {
  const p = prepare(rows, r);
  const errors: string[] = [];
  const balls: Ball[] = [];
  const shortGroups: { group: string; length: number }[] = [];
  let purged = 0;
  p.keys.forEach((g, gi) => {
    const finite = p.series.get(g)!;
    if (finite.length < BALL_SIZE) { shortGroups.push({ group: g, length: finite.length }); return; }
    const starts = windowStarts(finite.length, r.stride);
    const nHold = Math.round(starts.length * r.holdoutFraction);
    const firstHoldStart = nHold > 0 ? starts[starts.length - nHold]! : Infinity;
    starts.forEach((s, k) => {
      const split = k >= starts.length - nHold ? "holdout" : "train";
      if (split === "train" && r.purgeOverlap && s + BALL_SIZE > firstHoldStart) { purged++; return; }
      balls.push({ id: `${gi}:${s}`, group: g, start: s, values: finite.slice(s, s + BALL_SIZE), split });
    });
  });
  const { allExactly100, allFinite } = commonChecks(balls, errors);
  const trainBalls = balls.filter((b) => b.split === "train").length;
  const report: LegacyValidationReport = {
    sourceRows: rows.length, invalidSortRows: p.invalidSortRows, missingValueRows: p.missingValueRows,
    nonFiniteAfterTransform: p.nonFinite, groups: p.keys.length, shortGroups,
    totalBalls: balls.length, trainBalls, holdoutBalls: balls.length - trainBalls, purgedBalls: purged,
    allExactly100, allFinite, outputHash: hashBalls(balls), deterministic: false, errors, ok: errors.length === 0,
  };
  return { balls, report };
}

const runOnce = (rows: Row[], r: BallHopperRecipe): BuildResult => (isStagedRecipe(r) ? runStaged(rows, r) : runLegacy(rows, r));

/** Build twice from independent copies and compare hashes (which include stage/split) to prove determinism. */
export function buildBallHopper(rows: Row[], recipe: BallHopperRecipe): BuildResult {
  const first = runOnce(rows, recipe);
  const second = runOnce(rows.map((r) => ({ ...r })), structuredClone(recipe));
  const deterministic = first.report.outputHash === second.report.outputHash && first.balls.length === second.balls.length;
  const report = { ...first.report, deterministic };
  if (!deterministic) { report.errors = [...report.errors, "Determinism check failed."]; report.ok = false; }
  return { balls: first.balls, report, ...(first.practiceProfile ? { practiceProfile: first.practiceProfile } : {}) };
}
