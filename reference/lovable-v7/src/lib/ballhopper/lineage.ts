import type { RecipeV1 } from "./recipe";
import { defaultRecipe } from "./recipe";
import type { AIAnalysis, AIReview, DataPlan, ExperimentDefinition } from "./investigation";
import type { OperationAudit, PlanRunResult, ReconciliationReport } from "./dataplan";
import { hashDataset } from "./dataplan";
import { buildProfile } from "./profile";
import { sortAsFor } from "./analysis";
import type { DatasetProfile, ParsedDataset } from "./types";

/**
 * Lineage model (pure; persisted server-side by `src/lib/lab/`). SOURCE → understanding → experiment → plan
 * versions → runs → reviews → frozen dataset → BallHopper. Prior versions are
 * kept, never overwritten.
 */
export interface SourceDataset {
  id: string;
  filename: string;
  bytes: number;
  format: "csv" | "json";
  lastModified: number | null;
  fingerprint: string;
  /** Parsed rows (server-side only). */
  parsed: ParsedDataset;
  profile: DatasetProfile;
  createdAt: string;
}

export interface DataPlanRun {
  id: string;
  planVersion: number;
  sourceFingerprint: string;
  dataset: ParsedDataset;
  profile: DatasetProfile;
  operationAudit: OperationAudit[];
  reconciliation: ReconciliationReport;
  outputHash: string;
  createdAt: string;
}

export interface FrozenExperimentDataset {
  id: string;
  sourceFingerprint: string;
  planVersion: number;
  dataset: ParsedDataset;
  profile: DatasetProfile;
  outputHash: string;
  approvedAt: string;
  /** Approved despite a non-ready review (explicit owner override). */
  override: boolean;
  sequence: { orderColumn: string | null; valueColumn: string; groupColumns: string[]; groupColumn: string | null; cadence: string | null };
}

export interface Investigation {
  goal: string;
  analysis: AIAnalysis | null;
  experiment: ExperimentDefinition | null;
  plans: DataPlan[];
  runs: DataPlanRun[];
  reviews: { planVersion: number; runId: string; review: AIReview; createdAt: string }[];
  frozen: FrozenExperimentDataset | null;
}

export type InvestigationStep = "source" | "understand" | "plan" | "review" | "hopper";

/** Structural shape shared by the full lineage and the client view (runs without full datasets). */
export interface InvLike<R extends { id: string; planVersion: number } = { id: string; planVersion: number }> {
  analysis: unknown; experiment: unknown; plans: DataPlan[]; runs: R[]; reviews: { runId: string; review: AIReview }[]; frozen: unknown;
}

export function currentStep(inv: InvLike): InvestigationStep {
  if (inv.frozen) return "hopper";
  if (!inv.analysis) return "source";
  if (!inv.experiment) return "understand";
  const plan = latestPlan(inv);
  if (!plan || !inv.runs.some((r) => r.planVersion === plan.planVersion)) return "plan";
  return "review";
}

export const latestPlan = (inv: { plans: DataPlan[] }) => inv.plans[inv.plans.length - 1] ?? null;
export const latestRun = <R extends { planVersion: number }>(inv: { plans: DataPlan[]; runs: R[] }): R | null => { const p = latestPlan(inv); return p ? [...inv.runs].reverse().find((r) => r.planVersion === p.planVersion) ?? null : null; };
export const reviewFor = (inv: { reviews: { runId: string; review: AIReview }[] }, runId: string) => [...inv.reviews].reverse().find((r) => r.runId === runId)?.review ?? null;

export function toRun(result: PlanRunResult, plan: DataPlan, sourceFingerprint: string, id: string, createdAt: string): DataPlanRun {
  return { id, planVersion: plan.planVersion, sourceFingerprint, dataset: result.dataset, profile: buildProfile(result.dataset), operationAudit: result.audit, reconciliation: result.reconciliation, outputHash: result.reconciliation.outputHash, createdAt };
}

export const GROUP_KEY_COLUMN = "__group_key";

/** Freeze an approved run. Multiple group columns are combined deterministically into one key column. */
export function freezeRun(run: DataPlanRun, plan: DataPlan, experiment: ExperimentDefinition | null, id: string, approvedAt: string, override: boolean): FrozenExperimentDataset {
  const e = plan.expectedOutput;
  let dataset = run.dataset;
  let groupColumn: string | null = e.groupColumns[0] ?? null;
  if (e.groupColumns.length > 1) {
    groupColumn = GROUP_KEY_COLUMN;
    dataset = { ...dataset, columns: [...dataset.columns, GROUP_KEY_COLUMN], rows: dataset.rows.map((r) => ({ ...r, [GROUP_KEY_COLUMN]: e.groupColumns.map((c) => String(r[c] ?? "(missing)")).join(" | ") })) };
  }
  const cadence = experiment?.cadenceExpected ?? e.expectedGranularity ?? null;
  return {
    id, sourceFingerprint: run.sourceFingerprint, planVersion: plan.planVersion, dataset,
    profile: dataset === run.dataset ? run.profile : buildProfile(dataset),
    outputHash: hashDataset(dataset.columns, dataset.rows), approvedAt, override,
    sequence: { orderColumn: e.timeColumn ?? e.keyColumns.find((k) => !e.groupColumns.includes(k)) ?? null, valueColumn: e.valueColumn, groupColumns: e.groupColumns, groupColumn, cadence },
  };
}

/** Ball settings follow the frozen sequence. Semantic transforms belong to the DataPlan, so transform stays "none". */
/** The frozen dataset stays one coherent dataset; recipe v1 partitions it into Practice/Championship/Exhibition. */
export function recipeFromFrozen(f: Pick<FrozenExperimentDataset, "sequence" | "profile">): RecipeV1 {
  const s = f.sequence;
  return {
    ...defaultRecipe(s.valueColumn),
    sortColumn: s.orderColumn, sortAs: s.orderColumn ? sortAsFor(f.profile.columns.find((c) => c.name === s.orderColumn)) : "number",
    groupByColumn: s.groupColumn, stride: 1, transform: "none",
  };
}
