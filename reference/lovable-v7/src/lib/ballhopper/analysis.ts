import type { BallHopperRecipe } from "./recipe";
import type { ColumnProfile, DatasetProfile, Row } from "./types";
import { sortKey } from "./engine";

/**
 * Deterministic pre-build checks and column guidance. Pure — no DOM/network.
 */

/** Share of rows (within current groups) whose sort key repeats at or above which Build needs confirmation. */
export const SEVERE_DUPLICATE_RATIO = 0.05;
const STRONG_RESOLUTION = 0.95;
const MAX_GROUP_UNIQUE = 200;

export type ColumnRole = "categorical" | "id-like" | "numeric" | "date" | "other";

export function columnRole(c: ColumnProfile): ColumnRole {
  const ratio = c.nonNull ? c.unique / c.nonNull : 1;
  if (c.type === "number") return "numeric";
  if (c.type === "date") return "date";
  if (c.uniqueCapped || (ratio > 0.9 && c.nonNull > 20)) return "id-like";
  if ((c.type === "string" || c.type === "boolean") && c.unique >= 1 && c.unique <= MAX_GROUP_UNIQUE && ratio <= 0.5) return "categorical";
  return "other";
}

export interface GroupOptions { recommended: string[]; other: string[] }

/** Group-by options: never the value or sort column; ID-like columns omitted. */
export function groupOptions(profile: DatasetProfile, recipe: BallHopperRecipe): GroupOptions {
  const out: GroupOptions = { recommended: [], other: [] };
  for (const c of profile.columns) {
    if (c.name === recipe.valueColumn || c.name === recipe.sortColumn) continue;
    const role = columnRole(c);
    if (role === "id-like") continue;
    (role === "categorical" ? out.recommended : out.other).push(c.name);
  }
  return out;
}

/** Sort-by options: dates and numbers first; others de-emphasized. */
export function sortOptions(profile: DatasetProfile): GroupOptions {
  const out: GroupOptions = { recommended: [], other: [] };
  for (const c of profile.columns) (c.type === "date" || c.type === "number" ? out.recommended : out.other).push(c.name);
  return out;
}

export function sortAsFor(c: ColumnProfile | undefined): BallHopperRecipe["sortAs"] {
  return c?.type === "date" ? "date" : c?.type === "number" ? "number" : "string";
}

export interface DuplicateAnalysis {
  /** Rows whose sort key already appeared within the same group. */
  duplicateRows: number;
  ratio: number;
  severe: boolean;
  /** Best grouping column that separates duplicates, if any. */
  candidate: string | null;
  /** Fraction of duplicates the candidate resolves (0–1). */
  candidateResolution: number;
  strong: boolean;
}

export function analyzeDuplicates(rows: Row[], recipe: BallHopperRecipe, profile: DatasetProfile): DuplicateAnalysis | null {
  const sc = recipe.sortColumn;
  if (!sc || rows.length === 0) return null;
  const gc = recipe.groupByColumn;
  const keyOf = (row: Row, extra: string | null) => {
    const k = sortKey(row[sc] ?? null, recipe.sortAs);
    if (k === null) return null;
    return `${gc ? String(row[gc] ?? "") : ""}\u0000${extra ? String(row[extra] ?? "") : ""}\u0000${typeof k}:${k}`;
  };
  const countDup = (extra: string | null) => {
    const seen = new Set<string>();
    let d = 0;
    for (const row of rows) { const k = keyOf(row, extra); if (k === null) continue; if (seen.has(k)) d++; else seen.add(k); }
    return d;
  };
  const duplicateRows = countDup(null);
  if (duplicateRows === 0) return null;
  let candidate: string | null = null, best = 0;
  if (!gc) {
    for (const name of groupOptions(profile, recipe).recommended) {
      const res = 1 - countDup(name) / duplicateRows;
      if (res > best + 1e-9) { best = res; candidate = name; }
    }
    if (best < 0.5) { candidate = null; best = 0; }
  }
  const ratio = duplicateRows / rows.length;
  return { duplicateRows, ratio, severe: ratio >= SEVERE_DUPLICATE_RATIO, candidate, candidateResolution: best, strong: best >= STRONG_RESOLUTION };
}

const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const pad = (n: number) => String(n).padStart(2, "0");

/** Compact UTC range; includes time when either endpoint is not midnight. */
export function formatDateRange(minIso: string, maxIso: string): string {
  const a = new Date(minIso), b = new Date(maxIso);
  const hasTime = [a, b].some((d) => d.getUTCHours() || d.getUTCMinutes() || d.getUTCSeconds());
  const hasSec = [a, b].some((d) => d.getUTCSeconds());
  const f = (d: Date) => {
    const day = `${MONTHS[d.getUTCMonth()]} ${d.getUTCDate()}, ${d.getUTCFullYear()}`;
    return hasTime ? `${day} ${pad(d.getUTCHours())}:${pad(d.getUTCMinutes())}${hasSec ? `:${pad(d.getUTCSeconds())}` : ""}` : day;
  };
  return `${f(a)} → ${f(b)}`;
}
