import { z } from "zod";

/**
 * Investigation artifacts (schema v1). Every AI response is validated against
 * these before it is stored or shown. Artifacts hold concise conclusions,
 * evidence and uncertainties — never hidden reasoning.
 */
/** Tolerant text: structured items are flattened to readable text and over-long text is truncated (display only, never executed). */
const flatten = (v: unknown): unknown => {
  if (v === null || v === undefined || typeof v === "string") return v;
  if (typeof v === "number" || typeof v === "boolean") return String(v);
  if (Array.isArray(v)) return v.map(flatten).join("; ");
  if (typeof v === "object") return Object.entries(v as Record<string, unknown>).map(([k, x]) => `${k}: ${typeof x === "object" ? JSON.stringify(x) : String(x)}`).join(" · ");
  return v;
};
const text = (max: number) => z.preprocess(flatten, z.string().trim().min(1).transform((s) => (s.length > max ? `${s.slice(0, max - 1)}…` : s)));
const str = text(1200);
const short = text(200);
const list = (max = 12) => z.preprocess((v) => (Array.isArray(v) ? v.slice(0, max) : v), z.array(str)).default([]);
const confidence = z.enum(["low", "medium", "high"]);

export const understandingSchema = z.object({
  schemaVersion: z.literal(1).default(1),
  datasetSummary: str,
  rowMeaning: str,
  entityFields: z.array(short).max(20).default([]),
  timeOrderFields: z.array(short).max(20).default([]),
  measures: z.array(z.object({ column: short, interpretation: str, unitOrScale: z.string().max(120).nullish() })).max(30).default([]),
  categoricalFields: z.array(short).max(40).default([]),
  uncertainties: list(),
  cautions: list(),
  evidence: list(16),
  confidence,
});
export type AIUnderstanding = z.infer<typeof understandingSchema>;

export const CADENCES = ["daily", "weekly", "monthly", "irregular"] as const;

export const experimentSchema = z.object({
  schemaVersion: z.literal(1).default(1),
  title: short,
  objective: str,
  observationUnit: str,
  sequenceDefinition: str,
  targetConcept: str,
  targetColumnExpected: short,
  cadenceExpected: z.enum(CADENCES).nullish(),
  rationale: str,
  assumptions: list(),
  successCriteria: list(),
});
export type ExperimentDefinition = z.infer<typeof experimentSchema>;

export const analysisSchema = z.object({
  status: z.enum(["ok", "needs_user_input", "not_viable"]),
  message: z.string().max(600).nullish(),
  understanding: understandingSchema,
  recommendedExperiment: experimentSchema.nullish(),
  alternatives: z.array(experimentSchema).max(2).default([]),
});
export type AIAnalysis = z.infer<typeof analysisSchema>;

// ---- Data plan DSL -------------------------------------------------------
const col = z.string().min(1).max(120);
const scalar = z.union([z.string().max(200), z.number(), z.boolean()]);
export const AGG_OPS = ["sum", "mean", "median", "min", "max", "count"] as const;
const metric = z.object({ column: col, op: z.enum(AGG_OPS), as: col });
const freq = z.enum(["day", "week", "month"]);

export const operationSchema = z.discriminatedUnion("type", [
  z.object({ type: z.literal("filter"), column: col, op: z.enum(["eq", "neq", "gt", "gte", "lt", "lte", "in", "notIn"]), value: scalar.nullish(), values: z.array(scalar).max(200).nullish() }),
  z.object({ type: z.literal("select"), columns: z.array(col).min(1).max(200) }),
  z.object({ type: z.literal("rename"), from: col, to: col }),
  z.object({ type: z.literal("cast"), column: col, as: z.enum(["number", "date", "string", "boolean"]), onInvalid: z.enum(["drop-row", "null"]) }),
  z.object({ type: z.literal("combineKey"), columns: z.array(col).min(2).max(10), as: col, separator: z.string().max(10).default(" | ") }),
  z.object({ type: z.literal("groupAggregate"), groupBy: z.array(col).max(10), metrics: z.array(metric).min(1).max(20) }),
  z.object({ type: z.literal("sort"), columns: z.array(z.object({ column: col, direction: z.enum(["asc", "desc"]), as: z.enum(["number", "date", "string"]) })).min(1).max(10) }),
  z.object({ type: z.literal("dateBucket"), dateColumn: col, frequency: freq, groupBy: z.array(col).max(10), metrics: z.array(metric).min(1).max(20) }),
  z.object({ type: z.literal("fillMissingPeriods"), dateColumn: col, frequency: freq, groupBy: z.array(col).max(10), strategy: z.enum(["leave-null", "zero", "forward-fill", "linear-interpolate"]) }),
  z.object({ type: z.literal("dropInvalid"), columns: z.array(col).min(1).max(50), reason: z.string().max(300) }),
  z.object({ type: z.literal("sequenceTransform"), groupBy: z.array(col).max(10), orderColumn: col, valueColumn: col, transform: z.enum(["difference", "percent-change"]), as: col }),
]);
export type PlanOperation = z.infer<typeof operationSchema>;

export const dataPlanSchema = z.object({
  schemaVersion: z.literal(1).default(1),
  planVersion: z.number().int().min(1),
  title: short,
  intent: str,
  operations: z.array(operationSchema).min(1).max(30),
  rationale: list(30),
  assumptions: list(),
  warnings: list(),
  expectedOutput: z.object({
    keyColumns: z.array(col).max(10),
    timeColumn: col.nullish(),
    valueColumn: col,
    groupColumns: z.array(col).max(10).default([]),
    expectedGranularity: z.enum(["day", "week", "month", "irregular"]).nullish(),
  }),
});
export type DataPlan = z.infer<typeof dataPlanSchema>;

export const reviewSchema = z.object({
  schemaVersion: z.literal(1).default(1),
  verdict: z.enum(["ready", "revise", "not_viable", "needs_user_input"]),
  summary: str,
  checks: z.array(z.object({ label: short, status: z.enum(["pass", "warn", "fail"]), evidence: str })).max(16).default([]),
  issues: list(),
  recommendedChanges: list(),
  uncertainties: list(),
  confidence,
});
export type AIReview = z.infer<typeof reviewSchema>;

/** Plain-language one-liner of a plan, e.g. "DATATYPE = Retail → sum TOTAL_$ by SALEDATE → sort SALEDATE". */
export function planSummary(plan: DataPlan): string {
  const m = (ms: { op: string; column: string }[]) => ms.map((x) => `${x.op} ${x.column}`).join(", ");
  return plan.operations.map((o) => {
    switch (o.type) {
      case "filter": return `${o.column} ${({ eq: "=", neq: "≠", gt: ">", gte: "≥", lt: "<", lte: "≤", in: "in", notIn: "not in" })[o.op]} ${o.values?.length ? o.values.join("/") : String(o.value)}`;
      case "select": return `keep ${o.columns.length} columns`;
      case "rename": return `${o.from} → ${o.to}`;
      case "cast": return `${o.column} as ${o.as}`;
      case "combineKey": return `key ${o.as}`;
      case "groupAggregate": return `${m(o.metrics)}${o.groupBy.length ? ` by ${o.groupBy.join(" + ")}` : ""}`;
      case "sort": return `sort ${o.columns.map((c) => c.column).join(", ")}`;
      case "dateBucket": return `${o.frequency}ly ${m(o.metrics)}${o.groupBy.length ? ` by ${o.groupBy.join(" + ")}` : ""}`;
      case "fillMissingPeriods": return `fill missing ${o.frequency}s (${o.strategy})`;
      case "dropInvalid": return `drop invalid ${o.columns.join(", ")}`;
      case "sequenceTransform": return `${o.transform} of ${o.valueColumn}`;
    }
  }).join(" → ");
}
