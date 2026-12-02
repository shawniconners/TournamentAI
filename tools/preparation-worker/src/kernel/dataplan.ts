import type { AGG_OPS, DataPlan, PlanOperation } from "./investigation";
import type { Cell, ParsedDataset, Row } from "./types";
import { fnv1a } from "./engine";
import { toBool, toDateMs, toNumber } from "./values";
import { shape, periods, inserted, resetPass } from "./limits";

/**
 * Deterministic DataPlan executor. Pure: no DOM, network, randomness or clock.
 * Executes only validated DSL operations — never code.
 *
 * Calendar rules (all UTC): day = YYYY-MM-DD; week = ISO week starting Monday,
 * labelled by its Monday; month = YYYY-MM-01.
 */
export interface OperationAudit {
  index: number;
  type: PlanOperation["type"];
  inputRows: number;
  outputRows: number;
  columnsAdded: string[];
  columnsRemoved: string[];
  renamed?: { from: string; to: string };
  droppedRows: number;
  dropReason?: string;
  invalidValues: number;
  missingBefore?: number;
  missingAfter?: number;
  /** Aggregate SUM reconciliation for this operation's input. */
  sums?: { column: string; as: string; input: number; output: number; delta: number; ok: boolean }[];
  groups?: number;
  filledRows?: number;
  warnings: string[];
}

export interface ReconciliationReport {
  sourceRows: number;
  finalRows: number;
  rowsRemoved: number;
  rowsMerged: number;
  rowsAdded: number;
  rowsAccounted: boolean;
  finalColumns: number;
  target: { column: string; finite: number; missing: number } | null;
  duplicateKeys: number;
  groups: number;
  dateMin: string | null;
  dateMax: string | null;
  missingPeriods: number | null;
  /** Largest calendar gaps (only when a cadence is known). */
  largestGaps: { group: string; after: string; before: string; missing: number }[];
  /** Longest gap-free stretch for any series (only when a cadence is known). */
  longestContiguous: { group: string; start: string; end: string; periods: number } | null;
  aggregateChecks: { op: number; column: string; delta: number; ok: boolean }[];
  outputHash: string;
  deterministic: boolean;
  errors: string[];
  warnings: string[];
  /** Mechanically valid — NOT a judgement of semantic quality. */
  ok: boolean;
}

export interface PlanRunResult { dataset: ParsedDataset; audit: OperationAudit[]; reconciliation: ReconciliationReport }

export class PlanError extends Error { constructor(public index: number, msg: string) { super(`Step ${index + 1}: ${msg}`); } }

const missing = (v: Cell | undefined) => v === null || v === undefined || (typeof v === "string" && v.trim() === "");
const pad = (n: number) => String(n).padStart(2, "0");
const isoDay = (ms: number) => { const d = new Date(ms); return `${d.getUTCFullYear()}-${pad(d.getUTCMonth() + 1)}-${pad(d.getUTCDate())}`; };
const DAY = 86_400_000;

export function bucketStart(ms: number, f: "day" | "week" | "month"): number {
  const d = new Date(ms);
  const day = Date.UTC(d.getUTCFullYear(), d.getUTCMonth(), d.getUTCDate());
  if (f === "day") return day;
  if (f === "week") return day - ((d.getUTCDay() + 6) % 7) * DAY;
  return Date.UTC(d.getUTCFullYear(), d.getUTCMonth(), 1);
}
export function nextPeriod(ms: number, f: "day" | "week" | "month"): number {
  if (f === "day") return ms + DAY;
  if (f === "week") return ms + 7 * DAY;
  const d = new Date(ms);
  return Date.UTC(d.getUTCFullYear(), d.getUTCMonth() + 1, 1);
}

/** Date cell → epoch ms. Accepts ISO-like strings and YYYY-MM-DD. */
const dateOf = (v: Cell | undefined) => (missing(v) ? null : toDateMs(v as Cell));
const keyOf = (row: Row, cols: string[]) => cols.map((c) => { const v = row[c]; return missing(v) ? "\u0001" : `${typeof v}:${String(v)}`; }).join("\u0000");

function cmp(a: Cell | undefined, b: Cell | undefined, as: "number" | "date" | "string"): number {
  const ka = missing(a) ? null : as === "number" ? toNumber(a as Cell) : as === "date" ? toDateMs(a as Cell) : String(a);
  const kb = missing(b) ? null : as === "number" ? toNumber(b as Cell) : as === "date" ? toDateMs(b as Cell) : String(b);
  if (ka === null || kb === null) return ka === kb ? 0 : ka === null ? 1 : -1; // nulls last
  return ka < kb ? -1 : ka > kb ? 1 : 0;
}

function aggregate(values: Cell[], op: (typeof AGG_OPS)[number]): { v: number | null; invalid: number } {
  if (op === "count") return { v: values.filter((x) => !missing(x)).length, invalid: 0 };
  const nums: number[] = [];
  let invalid = 0;
  for (const x of values) { if (missing(x)) continue; const n = toNumber(x); if (n === null) invalid++; else nums.push(n); }
  if (!nums.length) return { v: null, invalid };
  if (op === "sum") return { v: kahan(nums), invalid };
  if (op === "mean") return { v: kahan(nums) / nums.length, invalid };
  if (op === "min") return { v: nums.reduce((a,b)=>Math.min(a,b),Infinity), invalid };
  if (op === "max") return { v: nums.reduce((a,b)=>Math.max(a,b),-Infinity), invalid };
  const s = [...nums].sort((a, b) => a - b), m = s.length >> 1;
  return { v: s.length % 2 ? s[m]! : (s[m - 1]! + s[m]!) / 2, invalid };
}
function kahan(xs: number[]) { let s = 0, c = 0; for (const x of xs) { const y = x - c, t = s + y; c = t - s - y; s = t; } return s; }
const tol = (a: number) => Math.max(1e-6, Math.abs(a) * 1e-9);

/** Column references must exist in the schema current at each step. Returns problems. */
export function checkPlanColumns(plan: DataPlan, sourceColumns: string[]): string[] {
  const out: string[] = [];
  let cols = [...sourceColumns];
  const need = (i: number, c: string) => { if (!cols.includes(c)) out.push(`Step ${i + 1} (${plan.operations[i]!.type}): column "${c}" does not exist at this point.`); };
  plan.operations.forEach((o, i) => {
    switch (o.type) {
      case "filter": need(i, o.column); if ((o.op === "in" || o.op === "notIn") ? !o.values?.length : o.value === undefined || o.value === null) out.push(`Step ${i + 1} (filter): missing comparison value.`); break;
      case "select": o.columns.forEach((c) => need(i, c)); cols = [...o.columns]; break;
      case "rename": need(i, o.from); if (cols.includes(o.to)) out.push(`Step ${i + 1} (rename): "${o.to}" already exists.`); cols = cols.map((c) => (c === o.from ? o.to : c)); break;
      case "cast": need(i, o.column); break;
      case "combineKey": o.columns.forEach((c) => need(i, c)); if (!cols.includes(o.as)) cols.push(o.as); break;
      case "groupAggregate": o.groupBy.forEach((c) => need(i, c)); o.metrics.forEach((m) => need(i, m.column)); cols = [...o.groupBy, ...o.metrics.map((m) => m.as)]; break;
      case "sort": o.columns.forEach((c) => need(i, c.column)); break;
      case "dateBucket": need(i, o.dateColumn); o.groupBy.forEach((c) => need(i, c)); o.metrics.forEach((m) => need(i, m.column)); cols = [o.dateColumn, ...o.groupBy, ...o.metrics.map((m) => m.as)]; break;
      case "fillMissingPeriods": need(i, o.dateColumn); o.groupBy.forEach((c) => need(i, c)); break;
      case "dropInvalid": o.columns.forEach((c) => need(i, c)); break;
      case "sequenceTransform": o.groupBy.forEach((c) => need(i, c)); need(i, o.orderColumn); need(i, o.valueColumn); if (!cols.includes(o.as)) cols.push(o.as); break;
    }
    if (new Set(cols).size !== cols.length) out.push(`Step ${i + 1} (${o.type}): produces duplicate column names.`);
  });
  const e = plan.expectedOutput;
  [e.valueColumn, ...(e.timeColumn ? [e.timeColumn] : []), ...e.keyColumns, ...e.groupColumns].forEach((c) => { if (!cols.includes(c)) out.push(`Expected output column "${c}" is not produced by the plan.`); });
  return [...new Set(out)];
}

function applyOp(o: PlanOperation, index: number, cols: string[], rows: Row[]): { cols: string[]; rows: Row[]; a: OperationAudit } {
  const a: OperationAudit = { index, type: o.type, inputRows: rows.length, outputRows: 0, columnsAdded: [], columnsRemoved: [], droppedRows: 0, invalidValues: 0, warnings: [] };
  let out = rows, next = cols;
  const countMissing = (rs: Row[], c: string) => rs.reduce((n, r) => n + (missing(r[c]) ? 1 : 0), 0);
  const aggRows = (groupCols: string[], metrics: { column: string; op: (typeof AGG_OPS)[number]; as: string }[], src: Row[], keyFor: (r: Row) => string, base: (r: Row) => Row) => {
    const groups = new Map<string, Row[]>();
    for (const r of src) { const k = keyFor(r); let g = groups.get(k); if (!g) groups.set(k, (g = [])); g.push(r); }
    const res: Row[] = [];
    for (const g of groups.values()) {
      const row = base(g[0]!);
      for (const m of metrics) { const { v, invalid } = aggregate(g.map((r) => r[m.column] ?? null), m.op); row[m.as] = v; a.invalidValues += invalid; }
      res.push(row);
    }
    a.groups = groups.size;
    a.sums = metrics.filter((m) => m.op === "sum").map((m) => {
      const input = kahan(src.map((r) => toNumber(r[m.column] ?? null)).filter((x): x is number => x !== null));
      const output = kahan(res.map((r) => (typeof r[m.as] === "number" ? (r[m.as] as number) : 0)));
      const delta = output - input;
      return { column: m.column, as: m.as, input, output, delta, ok: Math.abs(delta) <= tol(input) };
    });
    if (a.invalidValues) a.warnings.push(`${a.invalidValues} non-numeric value(s) were excluded from aggregation.`);
    void groupCols;
    return res;
  };

  switch (o.type) {
    case "filter": {
      const vals = (o.values ?? []).map(String), target = o.value ?? null;
      const test = (v: Cell | undefined): boolean => {
        if (o.op === "in") return !missing(v) && vals.includes(String(v));
        if (o.op === "notIn") return missing(v) || !vals.includes(String(v));
        if (o.op === "eq") return !missing(v) && String(v) === String(target);
        if (o.op === "neq") return missing(v) || String(v) !== String(target);
        if (missing(v) || target === null) return false;
        const as = toNumber(v as Cell) !== null && toNumber(target) !== null ? "number" : toDateMs(v as Cell) !== null && toDateMs(target as Cell) !== null ? "date" : "string";
        const c = cmp(v, target, as);
        return o.op === "gt" ? c > 0 : o.op === "gte" ? c >= 0 : o.op === "lt" ? c < 0 : c <= 0;
      };
      out = rows.filter((r) => test(r[o.column]));
      a.droppedRows = rows.length - out.length; a.dropReason = "did not match filter";
      if (out.length === 0) a.warnings.push("Filter removed every row.");
      break;
    }
    case "select":
      next = [...o.columns]; a.columnsRemoved = cols.filter((c) => !next.includes(c));
      out = rows.map((r) => Object.fromEntries(next.map((c) => [c, r[c] ?? null])));
      break;
    case "rename":
      next = cols.map((c) => (c === o.from ? o.to : c)); a.renamed = { from: o.from, to: o.to };
      out = rows.map((r) => { const { [o.from]: v, ...rest } = r; return { ...rest, [o.to]: v ?? null }; });
      break;
    case "cast": {
      a.missingBefore = countMissing(rows, o.column);
      const conv = (v: Cell): Cell | undefined => {
        if (o.as === "number") return toNumber(v) ?? undefined;
        if (o.as === "date") { const ms = toDateMs(v); if (ms === null) return undefined; return ms % DAY === 0 ? isoDay(ms) : new Date(ms).toISOString(); }
        if (o.as === "boolean") return toBool(v) ?? undefined;
        return String(v);
      };
      out = [];
      for (const r of rows) {
        const v = r[o.column] ?? null;
        if (missing(v)) { out.push({ ...r, [o.column]: null }); continue; }
        const c = conv(v);
        if (c === undefined) { a.invalidValues++; if (o.onInvalid === "null") out.push({ ...r, [o.column]: null }); continue; }
        out.push({ ...r, [o.column]: c });
      }
      a.droppedRows = rows.length - out.length; a.dropReason = `could not be read as ${o.as}`;
      a.missingAfter = countMissing(out, o.column);
      break;
    }
    case "combineKey":
      if (!cols.includes(o.as)) { next = [...cols, o.as]; a.columnsAdded = [o.as]; }
      out = rows.map((r) => ({ ...r, [o.as]: o.columns.map((c) => (missing(r[c]) ? "(missing)" : String(r[c]))).join(o.separator) }));
      break;
    case "groupAggregate":
      next = [...o.groupBy, ...o.metrics.map((m) => m.as)];
      out = aggRows(o.groupBy, o.metrics, rows, (r) => keyOf(r, o.groupBy), (r) => Object.fromEntries(o.groupBy.map((c) => [c, r[c] ?? null])));
      break;
    case "sort": {
      const idx = rows.map((r, i) => ({ r, i }));
      idx.sort((x, y) => { for (const c of o.columns) { const d = cmp(x.r[c.column], y.r[c.column], c.as); if (d) return c.direction === "asc" ? d : -d; } return x.i - y.i; });
      out = idx.map((x) => x.r);
      break;
    }
    case "dateBucket": {
      const valid: Row[] = [];
      for (const r of rows) { const ms = dateOf(r[o.dateColumn]); if (ms === null) { a.invalidValues++; continue; } valid.push({ ...r, [o.dateColumn]: isoDay(bucketStart(ms, o.frequency)) }); }
      a.droppedRows = rows.length - valid.length; a.dropReason = "unreadable date";
      const g = [o.dateColumn, ...o.groupBy];
      next = [...g, ...o.metrics.map((m) => m.as)];
      out = aggRows(g, o.metrics, valid, (r) => keyOf(r, g), (r) => Object.fromEntries(g.map((c) => [c, r[c] ?? null])));
      out.sort((x, y) => cmp(x[o.dateColumn], y[o.dateColumn], "date"));
      break;
    }
    case "fillMissingPeriods": {
      const groups = new Map<string, Row[]>();
      for (const r of rows) { const k = keyOf(r, o.groupBy); let g = groups.get(k); if (!g) groups.set(k, (g = [])); g.push(r); }
      const numericCols = cols.filter((c) => c !== o.dateColumn && !o.groupBy.includes(c) && rows.some((r) => !missing(r[c])) && rows.every((r) => missing(r[c]) || toNumber(r[c] ?? null) !== null));
      const valueCols = cols.filter((c) => c !== o.dateColumn && !o.groupBy.includes(c));
      out = []; let filled = 0;
      for (const g of groups.values()) {
        const byPeriod = new Map<number, Row>();
        for (const r of g) {
          const ms = dateOf(r[o.dateColumn]);
          if (ms === null) { a.invalidValues++; continue; }
          const p = bucketStart(ms, o.frequency);
          if (byPeriod.has(p)) throw new PlanError(index, `"${o.dateColumn}" has more than one row per ${o.frequency}; aggregate first.`);
          byPeriod.set(p, r);
        }
        const ps = [...byPeriod.keys()].sort((x, y) => x - y);
        if (!ps.length) continue;
        const seq: { p: number; r: Row; fill: boolean }[] = [];
        let candidates = 0;
        for (let p = ps[0]!; p <= ps[ps.length - 1]!; p = nextPeriod(p, o.frequency)) {
          periods(++candidates + out.length);
          const r = byPeriod.get(p);
          if (r) seq.push({ p, r, fill: false });
          else { filled++; inserted(1); shape(rows.length + filled, cols.length, false); const base = Object.fromEntries(o.groupBy.map((c) => [c, g[0]![c] ?? null])) as Row; base[o.dateColumn] = isoDay(p); for (const c of valueCols) base[c] = null; seq.push({ p, r: base, fill: true }); }
        }
        if (o.strategy === "zero") for (const s of seq) if (s.fill) for (const c of numericCols) s.r[c] = 0;
        if (o.strategy === "forward-fill") for (let i = 1; i < seq.length; i++) if (seq[i]!.fill) for (const c of valueCols) seq[i]!.r[c] = seq[i - 1]!.r[c] ?? null;
        if (o.strategy === "linear-interpolate") for (const c of numericCols) {
          for (let i = 0; i < seq.length; i++) {
            if (!seq[i]!.fill) continue;
            let l = i - 1; while (l >= 0 && seq[l]!.fill) l--;
            let h = i + 1; while (h < seq.length && seq[h]!.fill) h++;
            const lv = l >= 0 ? toNumber(seq[l]!.r[c] ?? null) : null, hv = h < seq.length ? toNumber(seq[h]!.r[c] ?? null) : null;
            if (lv !== null && hv !== null) seq[i]!.r[c] = lv + ((hv - lv) * (i - l)) / (h - l);
          }
        }
        for (const s of seq) out.push(s.r);
      }
      a.filledRows = filled; a.groups = groups.size;
      a.droppedRows = a.invalidValues; a.dropReason = "unreadable date";
      if (filled) a.warnings.push(`${filled} missing period(s) inserted (${o.strategy}).`);
      break;
    }
    case "dropInvalid":
      a.missingBefore = rows.reduce((n, r) => n + o.columns.filter((c) => missing(r[c])).length, 0);
      out = rows.filter((r) => o.columns.every((c) => { const v = r[c]; if (missing(v)) return false; if (typeof v === "number") return Number.isFinite(v); return !/^(nan|[-+]?infinity)$/i.test(String(v).trim()); }));
      a.droppedRows = rows.length - out.length; a.dropReason = o.reason || "missing or invalid value";
      a.missingAfter = 0;
      break;
    case "sequenceTransform": {
      if (!cols.includes(o.as)) { next = [...cols, o.as]; a.columnsAdded = [o.as]; }
      const ordAs = rows.some((r) => !missing(r[o.orderColumn])) && rows.every((r) => missing(r[o.orderColumn]) || toDateMs(r[o.orderColumn] ?? null) !== null) ? "date"
        : rows.every((r) => missing(r[o.orderColumn]) || toNumber(r[o.orderColumn] ?? null) !== null) ? "number" : "string";
      const groups = new Map<string, { r: Row; i: number }[]>();
      rows.forEach((r, i) => { const k = keyOf(r, o.groupBy); let g = groups.get(k); if (!g) groups.set(k, (g = [])); g.push({ r, i }); });
      out = [];
      for (const g of groups.values()) {
        g.sort((x, y) => cmp(x.r[o.orderColumn], y.r[o.orderColumn], ordAs) || x.i - y.i);
        let prev: number | null = null;
        for (const { r } of g) {
          const v = toNumber(r[o.valueColumn] ?? null);
          let t: number | null = null;
          if (v !== null && prev !== null) { t = o.transform === "difference" ? v - prev : prev === 0 ? null : (v - prev) / prev; if (t === null || !Number.isFinite(t)) { t = null; a.invalidValues++; } }
          out.push({ ...r, [o.as]: t });
          prev = v;
        }
      }
      a.groups = groups.size;
      a.missingAfter = countMissing(out, o.as);
      a.warnings.push(`First row of each group has no previous value (${groups.size} null).`);
      break;
    }
  }
  if (o.type === "groupAggregate" || o.type === "dateBucket") { a.columnsRemoved = cols.filter((c) => !next.includes(c)); a.columnsAdded = next.filter((c) => !cols.includes(c)); }
  a.outputRows = out.length;
  shape(out.length,next.length);
  return { cols: next, rows: out, a };
}

export function hashDataset(columns: string[], rows: Row[]): string {
  let a = 0x811c9dc5, b = 0x01000193 ^ 0x9e3779b9;
  const head = columns.join("\u0000");
  a = parseInt(fnv1a(head, a), 16); b = parseInt(fnv1a(head, b), 16);
  for (const r of rows) { const s = columns.map((c) => { const v = r[c]; return v === null || v === undefined ? "\u0001" : `${typeof v}:${String(v)}`; }).join("\u0000") + "\n"; a = parseInt(fnv1a(s, a), 16); b = parseInt(fnv1a(s, b), 16); }
  return a.toString(16).padStart(8, "0") + b.toString(16).padStart(8, "0");
}

function runOnce(source: ParsedDataset, plan: DataPlan) {
  resetPass();
  shape(source.rows.length,source.columns.length);
  let cols = [...source.columns], rows = source.rows;
  const audit: OperationAudit[] = [];
  plan.operations.forEach((o, i) => { const r = applyOp(o, i, cols, rows); cols = r.cols; rows = r.rows; audit.push(r.a); });
  return { cols, rows, audit, hash: hashDataset(cols, rows) };
}

export function executePlan(source: ParsedDataset, plan: DataPlan, opts: { cadence?: "day" | "week" | "month" | null } = {}): PlanRunResult {
  const problems = checkPlanColumns(plan, source.columns);
  if (problems.length) throw new PlanError(0, problems.join(" "));
  const first = runOnce(source, plan);
  const second = runOnce({ ...source, rows: source.rows.map((r) => ({ ...r })) }, structuredClone(plan));
  const e = plan.expectedOutput;
  const errors: string[] = [], warnings = first.audit.flatMap((x) => x.warnings.map((w) => `Step ${x.index + 1}: ${w}`));
  const removed = first.audit.reduce((n, x) => n + x.droppedRows, 0);
  const added = first.audit.reduce((n, x) => n + (x.filledRows ?? 0), 0);
  const merged = first.audit.filter((x) => x.type === "groupAggregate" || x.type === "dateBucket").reduce((n, x) => n + (x.inputRows - x.droppedRows - x.outputRows), 0);
  const accounted = source.rows.length - removed - merged + added === first.rows.length;

  let finite = 0, miss = 0;
  for (const r of first.rows) { const n = toNumber(r[e.valueColumn] ?? null); if (n === null) miss++; else finite++; }
  const keyCols = e.keyColumns.length ? e.keyColumns : [...e.groupColumns, ...(e.timeColumn ? [e.timeColumn] : [])];
  const seen = new Set<string>(); let dup = 0;
  if (keyCols.length) for (const r of first.rows) { const k = keyOf(r, keyCols); if (seen.has(k)) dup++; else seen.add(k); }
  const groupKeys = new Set(first.rows.map((r) => keyOf(r, e.groupColumns)));

  let dMin: number | null = null, dMax: number | null = null, missingPeriods: number | null = null;
  const gaps: ReconciliationReport["largestGaps"] = [];
  let longestContiguous: ReconciliationReport["longestContiguous"] = null as ReconciliationReport["longestContiguous"];
  if (e.timeColumn) {
    // Internal keys contain \u0000 (rejected by Postgres JSONB); reports use a readable label instead.
    const perGroup = new Map<string, Set<number>>(), labels = new Map<string, string>();
    for (const r of first.rows) {
      const ms = dateOf(r[e.timeColumn]); if (ms === null) continue;
      if (dMin === null || ms < dMin) dMin = ms; if (dMax === null || ms > dMax) dMax = ms;
      const k = keyOf(r, e.groupColumns); let s = perGroup.get(k);
      if (!s) { perGroup.set(k, (s = new Set())); labels.set(k, e.groupColumns.map((c) => (missing(r[c]) ? "(missing)" : String(r[c]))).join(" | ")); }
      s.add(ms);
    }
    const g0 = e.expectedGranularity;
    const f = g0 === "day" || g0 === "week" || g0 === "month" ? g0 : opts.cadence ?? null;
    if (f) {
      missingPeriods = 0;
      for (const [k, s] of perGroup) {
        const g = labels.get(k) ?? "";
        const sorted = [...new Set([...s].map((x) => bucketStart(x, f)))].sort((x, y) => x - y);
        let runStart = sorted[0]!, runLen = 1;
        const consider = (end: number) => { if (!longestContiguous || runLen > longestContiguous.periods) longestContiguous = { group: g, start: isoDay(runStart), end: isoDay(end), periods: runLen }; };
        for (let i = 1; i < sorted.length; i++) {
          let gap = 0; for (let p = nextPeriod(sorted[i - 1]!, f); p < sorted[i]!; p = nextPeriod(p, f)) { gap++; periods(gap + (missingPeriods ?? 0)); }
          if (gap) { missingPeriods += gap; gaps.push({ group: g, after: isoDay(sorted[i - 1]!), before: isoDay(sorted[i]!), missing: gap }); consider(sorted[i - 1]!); runStart = sorted[i]!; runLen = 1; }
          else runLen++;
        }
        consider(sorted[sorted.length - 1]!);
      }
    }
  }
  gaps.sort((x, y) => y.missing - x.missing || (x.after < y.after ? -1 : 1));
  const aggregateChecks = first.audit.flatMap((x) => (x.sums ?? []).map((s) => ({ op: x.index, column: s.column, delta: s.delta, ok: s.ok })));
  const deterministic = first.hash === second.hash;
  if (!first.rows.length) errors.push("The plan produced no rows.");
  if (!deterministic) errors.push("Determinism check failed: two runs produced different output.");
  if (!accounted) errors.push("Row accounting does not balance.");
  if (aggregateChecks.some((c) => !c.ok)) errors.push("An aggregate sum did not reconcile.");
  if (!first.cols.includes(e.valueColumn)) errors.push(`Target "${e.valueColumn}" is not in the output.`);
  else if (finite === 0) errors.push(`Target "${e.valueColumn}" has no finite numeric values.`);
  if (dup) warnings.push(`${dup} row(s) repeat a sequence key (${keyCols.join(" + ")}).`);
  if (miss) warnings.push(`${miss} row(s) have a missing or non-numeric target.`);
  if (missingPeriods) warnings.push(`${missingPeriods} expected period(s) are missing.`);

  return {
    dataset: { columns: first.cols, rows: first.rows, format: source.format, warnings: [] },
    audit: first.audit,
    reconciliation: {
      sourceRows: source.rows.length, finalRows: first.rows.length, rowsRemoved: removed, rowsMerged: merged, rowsAdded: added, rowsAccounted: accounted,
      finalColumns: first.cols.length, target: first.cols.includes(e.valueColumn) ? { column: e.valueColumn, finite, missing: miss } : null,
      duplicateKeys: dup, groups: groupKeys.size,
      dateMin: dMin === null ? null : new Date(dMin).toISOString(), dateMax: dMax === null ? null : new Date(dMax).toISOString(), missingPeriods, largestGaps: gaps.slice(0, 8), longestContiguous: longestContiguous as ReconciliationReport["longestContiguous"],
      aggregateChecks, outputHash: first.hash, deterministic, errors, warnings, ok: errors.length === 0,
    },
  };
}
