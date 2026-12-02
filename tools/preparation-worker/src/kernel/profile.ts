import type { Cell, ColumnProfile, ColumnType, DatasetProfile, ParsedDataset } from "./types";
import { cellText, isMissing, toBool, toDateMs, toNumber } from "./values";

export const UNIQUE_CAP = 1000;
const AGREEMENT = 0.95;
/** Low-cardinality text columns list their most frequent values (deterministic order). */
export const TOP_VALUES_MAX_UNIQUE = 60;

export function inferValueType(v: Cell): Exclude<ColumnType, "mixed" | "empty"> | null {
  if (isMissing(v)) return null;
  if (toNumber(v) !== null) return "number";
  if (toBool(v) !== null) return "boolean";
  if (toDateMs(v) !== null) return "date";
  return "string";
}

export function inferColumnType(values: Cell[]): ColumnType {
  const counts = { number: 0, boolean: 0, date: 0, string: 0 };
  let n = 0;
  for (const v of values) {
    const t = inferValueType(v);
    if (t) { counts[t]++; n++; }
  }
  if (n === 0) return "empty";
  for (const t of ["number", "date", "boolean"] as const) if (counts[t] / n >= AGREEMENT) return t;
  if (counts.string / n >= AGREEMENT) return "string";
  return "mixed";
}

export function profileColumn(name: string, values: Cell[]): ColumnProfile {
  const type = inferColumnType(values);
  const uniq = new Map<string, number>();
  let nonNull = 0, sum = 0, nums = 0, min = Infinity, max = -Infinity, dMin = Infinity, dMax = -Infinity;
  const samples: string[] = [];
  for (const v of values) {
    if (isMissing(v)) continue;
    nonNull++;
    const key = String(v);
    if (uniq.has(key)) uniq.set(key, uniq.get(key)! + 1);
    else if (uniq.size < UNIQUE_CAP) uniq.set(key, 1);
    if (samples.length < 5 && !samples.includes(cellText(v, 40)!)) samples.push(cellText(v, 40)!);
    if (type === "number") {
      const x = toNumber(v);
      if (x !== null) { nums++; sum += x; if (x < min) min = x; if (x > max) max = x; }
    } else if (type === "date") {
      const d = toDateMs(v);
      if (d !== null) { if (d < dMin) dMin = d; if (d > dMax) dMax = d; }
    }
  }
  const p: ColumnProfile = {
    name, type, nonNull, missing: values.length - nonNull,
    unique: uniq.size, uniqueCapped: uniq.size >= UNIQUE_CAP, samples,
  };
  if (type !== "number" && type !== "date" && uniq.size <= TOP_VALUES_MAX_UNIQUE) {
    p.topValues = [...uniq.entries()].sort((a, b) => b[1] - a[1] || (a[0] < b[0] ? -1 : 1)).slice(0, 25).map(([value, count]) => ({ value: value.slice(0, 60), count }));
  }
  if (nums) { p.min = min; p.max = max; p.mean = Number((sum / nums).toPrecision(8)); }
  if (Number.isFinite(dMin)) { p.dateMin = new Date(dMin).toISOString(); p.dateMax = new Date(dMax).toISOString(); }
  return p;
}

/** Deterministic, compact profile: first 10 rows plus up to 8 evenly spaced rows. */
export function buildProfile(ds: ParsedDataset, maxSampleRows = 18): DatasetProfile {
  const columns = ds.columns.map((c) => profileColumn(c, ds.rows.map((r) => r[c] ?? null)));
  const idx = new Set<number>();
  for (let i = 0; i < Math.min(10, ds.rows.length); i++) idx.add(i);
  const extra = maxSampleRows - idx.size;
  if (ds.rows.length > 10 && extra > 0) {
    for (let k = 1; k <= extra; k++) idx.add(Math.min(ds.rows.length - 1, Math.floor((k * (ds.rows.length - 1)) / extra)));
  }
  const sampleCols = ds.columns.slice(0, 40);
  const sampleRows = [...idx].sort((a, b) => a - b).map((i) => {
    const out: Record<string, string | null> = {};
    for (const c of sampleCols) out[c] = cellText(ds.rows[i]?.[c] ?? null);
    return out;
  });
  return { rowCount: ds.rows.length, columnCount: ds.columns.length, columns, sampleRows };
}
