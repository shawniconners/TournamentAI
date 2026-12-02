import Papa from "papaparse";
import type { Cell, ParsedDataset, Row } from "./types";
import { shape } from "./limits";

export class ParseError extends Error {}

export function detectFormat(filename: string, text: string): "csv" | "json" {
  if (/\.json$/i.test(filename)) return "json";
  if (/\.(csv|tsv|txt)$/i.test(filename)) return "csv";
  const t = text.trimStart();
  return t.startsWith("[") || t.startsWith("{") ? "json" : "csv";
}

export function parseText(filename: string, text: string): ParsedDataset {
  return detectFormat(filename, text) === "json" ? parseJsonText(text) : parseCsvText(text);
}

function normalizeHeaders(raw: string[]): string[] {
  const seen = new Map<string, number>();
  return raw.map((h, i) => {
    let name = String(h ?? "").trim() || `column_${i + 1}`;
    const n = seen.get(name) ?? 0;
    seen.set(name, n + 1);
    if (n > 0) name = `${name}_${n + 1}`;
    return name;
  });
}

function limits(rows: number, cols: number) {
  if (cols === 0) throw new ParseError("No columns were found.");
  if (rows === 0) throw new ParseError("No data rows were found.");
  shape(rows, cols);
}

export function parseCsvText(text: string): ParsedDataset {
  const res = Papa.parse<string[]>(text.replace(/^\uFEFF/, ""), { skipEmptyLines: false, dynamicTyping: false });
  if (res.errors.length) throw new ParseError('malformed_delimited_input');
  const data = res.data;
  if (data.length === 0) throw new ParseError("No rows were found.");
  const columns = normalizeHeaders(data[0] ?? []);
  if (new Set(columns).size !== columns.length || columns.some(c=>c==='__proto__'||c==='constructor'||c==='prototype'||c.length>120)) throw new ParseError('ambiguous_columns');
  const rawBody = data.slice(1);
  const body = rawBody.filter(r=>!(r.length===1&&r[0]===''));
  limits(body.length, columns.length);
  const warnings: string[] = [];
  if(body.length!==rawBody.length)warnings.push(`Explicit parser policy ignored ${rawBody.length-body.length} empty physical record(s), including a possible trailing separator.`);
  let ragged = 0;
  const rows: Row[] = body.map((r) => {
    if (r.length !== columns.length) { ragged++; throw new ParseError('ragged_record'); }
    const row: Row = {};
    columns.forEach((c, i) => {
      const v = r[i];
      row[c] = v === undefined || v.trim() === "" ? null : v;
    });
    return row;
  });
  if (ragged) warnings.push(`${ragged} row(s) had a different number of fields than the header.`);
  for (const e of res.errors.slice(0, 3)) if (e.code !== "TooFewFields" && e.code !== "TooManyFields") warnings.push(`Row ${e.row ?? "?"}: ${e.message}`);
  return { columns, rows, format: "csv", warnings };
}

function toCell(v: unknown): Cell {
  if (v === null || v === undefined) return null;
  if (typeof v === "number") return Number.isFinite(v) ? v : null;
  if (typeof v === "string") return v.trim() === "" ? null : v;
  if (typeof v === "boolean") return v;
  return JSON.stringify(v);
}

export function parseJsonText(text: string): ParsedDataset {
  let data: unknown;
  try { data = JSON.parse(text); } catch { throw new ParseError("This is not valid JSON."); }
  if (data && typeof data === "object" && !Array.isArray(data)) {
    const arrays = Object.entries(data as Record<string, unknown>).filter(([, v]) => Array.isArray(v));
    if (arrays.length !== 1) throw new ParseError("Expected a JSON array of records, or an object with exactly one array.");
    data = arrays[0]![1];
  }
  if (!Array.isArray(data)) throw new ParseError("Expected a JSON array of records.");
  const arr = data as unknown[];
  const warnings: string[] = [];
  if (arr.length && arr.every((v) => typeof v !== "object" || v === null)) {
    limits(arr.length, 1);
    return { columns: ["value"], rows: arr.map((v) => ({ value: toCell(v) })), format: "json", warnings };
  }
  const colSet = new Set<string>();
  for (const r of arr) if (r && typeof r === "object" && !Array.isArray(r)) for (const k of Object.keys(r)) colSet.add(k);
  const columns = [...colSet];
  if (columns.some(c=>c==='__proto__'||c==='constructor'||c==='prototype'||c.length>120)) throw new ParseError('ambiguous_columns');
  limits(arr.length, columns.length);
  let skipped = 0;
  const rows: Row[] = [];
  for (const r of arr) {
    if (!r || typeof r !== "object" || Array.isArray(r)) { skipped++; throw new ParseError('non_record_item'); }
    const row: Row = {};
    for (const c of columns) row[c] = toCell((r as Record<string, unknown>)[c]);
    rows.push(row);
  }
  if (skipped) warnings.push(`${skipped} non-record item(s) were skipped.`);
  return { columns, rows, format: "json", warnings };
}
