import type { Cell } from "./types";

const NUM_RE = /^[-+]?(\d+\.?\d*|\.\d+)(e[-+]?\d+)?$/i;
const DATE_RE = /^(\d{4}[-/]\d{1,2}[-/]\d{1,2}([T ][\d:.]+(Z|[+-]\d{2}:?\d{2})?)?|\d{1,2}\/\d{1,2}\/\d{4})$/;

export function isMissing(v: Cell): boolean {
  return v === null || (typeof v === "string" && v.trim() === "");
}

/** Strict numeric parse: finite numbers or plain numeric strings only. */
export function toNumber(v: Cell): number | null {
  if (typeof v === "number") return Number.isFinite(v) ? v : null;
  if (typeof v !== "string") return null;
  const t = v.trim();
  if (!NUM_RE.test(t)) return null;
  const n = Number(t);
  return Number.isFinite(n) ? n : null;
}

/** Date parse limited to unambiguous-looking formats; returns epoch ms. */
export function toDateMs(v: Cell): number | null {
  if (typeof v !== "string") return null;
  const t = v.trim();
  if (!DATE_RE.test(t)) return null;
  const ms = Date.parse(t.includes("/") && /^\d{4}/.test(t) ? t.replace(/\//g, "-") : t);
  return Number.isFinite(ms) ? ms : null;
}

export function toBool(v: Cell): boolean | null {
  if (typeof v === "boolean") return v;
  if (typeof v !== "string") return null;
  const t = v.trim().toLowerCase();
  return t === "true" ? true : t === "false" ? false : null;
}

export function cellText(v: Cell, max = 60): string | null {
  if (v === null) return null;
  const s = String(v);
  return s.length > max ? `${s.slice(0, max - 1)}…` : s;
}
