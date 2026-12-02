import { checkFileSize, ParseError, parseText } from "../ballhopper/parse";
import { buildProfile } from "../ballhopper/profile";
import { checkPlanColumns, executePlan, PlanError } from "../ballhopper/dataplan";
import { currentStep, freezeRun, latestPlan, latestRun, reviewFor, toRun, type DataPlanRun } from "../ballhopper/lineage";
import { buildBallHopper } from "../ballhopper/engine";
import { checkRecipeColumns, recipeSchema, recipeToCode, type RecipeV1 } from "../ballhopper/recipe";
import { getBallsForStage } from "../ballhopper/stages";
import { checkScientificRevision } from "../ballhopper/scientific-integrity";
import type { AIAnalysis, AIReview, DataPlan, ExperimentDefinition } from "../ballhopper/investigation";
import type { Ball, DatasetProfile, ParsedDataset, Row, StagedBall } from "../ballhopper/types";
import type { BuildPreview, ExperimentStatus, ExperimentView, FrozenMeta, HopperSummary, HopperView, LabListing, RunView } from "./types";
import { stageFilesSchema, type StageFiles } from "./stage-files";
import { writeStageFiles, removeStageFiles } from "./stage-file-workflow";

/**
 * Server-authoritative lab workflow. Pure orchestration over an injected
 * `LabStore` (Postgres rows + private blobs) and `LabAI`, so it runs the same
 * against Lovable Cloud in production and an in-memory store in tests.
 * Clients send IDs and choices only; every artifact is loaded here.
 */
export type Table = "lab_sources" | "lab_experiments" | "lab_plan_versions" | "lab_plan_runs" | "lab_reviews" | "lab_ballhoppers"
  | "lab_universes" | "lab_leagues" | "lab_league_ballhoppers";
type Rec = Record<string, unknown>;

export interface LabStore {
  /** Atomic League + association creation and irreversible membership seal. */
  createLeagueDefinition(league: Rec, links: Rec[]): Promise<void>;
  insert(table: Table, row: Rec): Promise<void>;
  update(table: Table, id: string, patch: Rec): Promise<void>;
  get(table: Table, id: string): Promise<Rec | null>;
  list(table: Table, filter: Rec): Promise<Rec[]>;
  remove(table: Table, filter: Rec): Promise<void>;
  putBlob(path: string, body: string, contentType: string, bucket?: string): Promise<void>;
  getBlob(path: string, bucket?: string): Promise<string | null>;
  removeBlobs(paths: string[], bucket?: string): Promise<void>;
}
type AIRes<T> = { ok: true; data: T } | { ok: false; error: string };
export interface LabAI {
  analyze(p: unknown): Promise<AIRes<AIAnalysis>>;
  plan(p: unknown): Promise<AIRes<DataPlan>>;
  review(p: unknown): Promise<AIRes<AIReview>>;
  revise(p: unknown): Promise<AIRes<DataPlan>>;
}
export interface LabCtx { store: LabStore; ai: LabAI; ownerId: string; now: () => string; uid: () => string; /** Permanent League seed source (Engine CSPRNG by default; injectable in tests). */ leagueSeed?: () => string }

export class LabError extends Error {}
/** The DataPlan's semantics are invalid for this source: the only failure that may be sent to AI revision. */
export class PlanExecutionError extends LabError {}
/** Database/storage write failed. Infrastructure only: retry, never an AI "Fix plan". `cause` keeps detail for server logs. */
export class PersistenceError extends Error { constructor(message: string, readonly detail?: unknown) { super(message); } }
const fail = (m: string): never => { throw new LabError(m); };

/** Messages that describe infrastructure failures; stripped from revise inputs so they never drive a plan change. */
export const isInfrastructureMessage = (m: string) => /^(Could not (save|store|update|load|list|delete)\b|The (run|result) could not be saved|The lab server could not|The request could not be completed|The plan could not be executed\. Check your connection)/i.test(m.trim());

/** Persisted human-readable JSON must never carry NUL (Postgres JSONB rejects \u0000); internal key separators become " | ". */
export function readableJson<T>(v: T): T {
  if (typeof v === "string") return v.replace(/\u0000/g, " | ") as T;
  if (Array.isArray(v)) return v.map(readableJson) as T;
  if (v && typeof v === "object") return Object.fromEntries(Object.entries(v).map(([k, x]) => [readableJson(k), readableJson(x)])) as T;
  return v;
}

export const MAX_AI_INPUT_CHARS = 250_000;
const capped = (p: unknown) => { if (JSON.stringify(p).length > MAX_AI_INPUT_CHARS) fail("Input too large; only compact profiles may be sent to the AI."); return p; };
const PREVIEW_ROWS = 12;
const PRACTICE_PREVIEW = 3;

// ---------- paths ----------
const ext = (filename: string) => { const m = /\.([a-z0-9]{1,5})$/i.exec(filename); return m ? m[1]!.toLowerCase() : "dat"; };
export const sourcePath = (owner: string, sourceId: string, filename: string) => `${owner}/sources/${sourceId}/raw.${ext(filename)}`;
const runPath = (owner: string, exp: string, v: number, runId: string) => `${owner}/experiments/${exp}/runs/v${v}-${runId}.json`;
const frozenPath = (owner: string, exp: string, id: string) => `${owner}/experiments/${exp}/frozen/${id}.json`;
const ballsPath = (owner: string, exp: string, hopper: string) => `${owner}/experiments/${exp}/ballhoppers/${hopper}/balls.json`;
const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
export const assertId = (id: string) => { if (!UUID.test(id)) fail("Invalid id."); return id; };

export async function sha256Hex(text: string): Promise<string> {
  const buf = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text));
  return [...new Uint8Array(buf)].map((b) => b.toString(16).padStart(2, "0")).join("");
}

// ---------- loading ----------
const s = (v: unknown) => v as string;
export async function mustGet(ctx: LabCtx, t: Table, id: string) { return (await ctx.store.get(t, assertId(id))) ?? fail("Not found."); }

async function loadSourceText(ctx: LabCtx, src: Rec): Promise<string> {
  return (await ctx.store.getBlob(s(src["storage_path"]))) ?? fail("The stored source file is missing.");
}
async function loadSourceParsed(ctx: LabCtx, src: Rec): Promise<ParsedDataset> {
  return parseText(s(src["filename"]), await loadSourceText(ctx, src));
}

function toRunView(r: Rec): RunView {
  return {
    id: s(r["id"]), planVersion: r["plan_version"] as number, sourceFingerprint: s(r["source_fingerprint"]), profile: r["profile"] as DatasetProfile,
    operationAudit: r["operation_audit"] as RunView["operationAudit"], reconciliation: r["reconciliation"] as RunView["reconciliation"],
    outputHash: s(r["output_hash"]), createdAt: s(r["created_at"]), preview: { columns: r["columns"] as string[], rows: r["preview_rows"] as Row[] },
  };
}
const byCreated = (a: Rec, b: Rec) => (s(a["created_at"]) < s(b["created_at"]) ? -1 : s(a["created_at"]) > s(b["created_at"]) ? 1 : 0);

export async function getExperimentView(ctx: LabCtx, id: string): Promise<ExperimentView> {
  const e = await mustGet(ctx, "lab_experiments", id);
  const src = await mustGet(ctx, "lab_sources", s(e["source_id"]));
  const [plans, runs, reviews, hoppers] = await Promise.all([
    ctx.store.list("lab_plan_versions", { experiment_id: id }), ctx.store.list("lab_plan_runs", { experiment_id: id }),
    ctx.store.list("lab_reviews", { experiment_id: id }), ctx.store.list("lab_ballhoppers", { experiment_id: id }),
  ]);
  const frozen = e["frozen"] as FrozenMeta | null;
  let frozenView = null;
  if (frozen) { const { datasetPath: _p, ...rest } = frozen; frozenView = rest; }
  return {
    id, name: s(e["name"]), goal: s(e["goal"]), status: e["status"] as ExperimentStatus, createdAt: s(e["created_at"]), updatedAt: s(e["updated_at"]),
    source: {
      id: s(src["id"]), filename: s(src["filename"]), bytes: Number(src["bytes"]), format: src["format"] as "csv" | "json", fingerprint: s(src["fingerprint"]),
      profile: src["profile"] as DatasetProfile, columns: src["columns"] as string[], warnings: src["warnings"] as string[], previewRows: src["preview_rows"] as Row[], createdAt: s(src["created_at"]),
    },
    analysis: (e["analysis"] as AIAnalysis | null) ?? null, experiment: (e["selected_experiment"] as ExperimentDefinition | null) ?? null,
    plans: [...plans].sort((a, b) => (a["plan_version"] as number) - (b["plan_version"] as number)).map((p) => ({ ...(p["plan"] as DataPlan), planVersion: p["plan_version"] as number })),
    runs: [...runs].sort(byCreated).map(toRunView),
    reviews: [...reviews].sort(byCreated).map((r) => ({ planVersion: r["plan_version"] as number, runId: s(r["run_id"]), review: r["review"] as AIReview, createdAt: s(r["created_at"]) })),
    frozen: frozenView, hopperId: hoppers[0] ? s(hoppers[0]["id"]) : null,
  };
}

function statusOf(v: ExperimentView): ExperimentStatus {
  if (v.hopperId) return "complete";
  const st = currentStep(v);
  return st === "hopper" ? "frozen" : st;
}
async function touch(ctx: LabCtx, id: string): Promise<ExperimentView> {
  const v = await getExperimentView(ctx, id);
  const status = statusOf(v), updatedAt = ctx.now();
  await ctx.store.update("lab_experiments", id, { status, updated_at: updatedAt });
  return { ...v, status, updatedAt };
}

export async function listLab(ctx: LabCtx): Promise<LabListing> {
  const [exps, hoppers, sources] = await Promise.all([ctx.store.list("lab_experiments", {}), ctx.store.list("lab_ballhoppers", {}), ctx.store.list("lab_sources", {})]);
  const fname = new Map(sources.map((x) => [s(x["id"]), s(x["filename"])]));
  const expById = new Map(exps.map((x) => [s(x["id"]), x]));
  const withHopper = new Set(hoppers.map((h) => s(h["experiment_id"])));
  const desc = (k: string) => (a: Rec, b: Rec) => (s(a[k]) < s(b[k]) ? 1 : -1);
  return {
    hoppers: [...hoppers].sort(desc("created_at")).map((h) => {
      const v = h["validation"] as { totalBalls: number; ok: boolean }, e = expById.get(s(h["experiment_id"]));
      return { id: s(h["id"]), experimentId: s(h["experiment_id"]), name: s(h["name"]), filename: e ? fname.get(s(e["source_id"])) ?? "" : "", totalBalls: v.totalBalls, ok: v.ok, createdAt: s(h["created_at"]), practiceProfile: (h["practice_profile"] as HopperSummary["practiceProfile"]) ?? null };
    }),
    inProgress: [...exps].filter((e) => !withHopper.has(s(e["id"]))).sort(desc("updated_at"))
      .map((e) => ({ id: s(e["id"]), name: s(e["name"]), filename: fname.get(s(e["source_id"])) ?? "", status: e["status"] as ExperimentStatus, updatedAt: s(e["updated_at"]) })),
  };
}

// ---------- source ----------
export function prepareUpload(ctx: LabCtx, filename: string, bytes: number) {
  checkFileSize(bytes);
  if (!/\.(csv|tsv|txt|json)$/i.test(filename)) fail("Choose a CSV or JSON file.");
  const sourceId = ctx.uid();
  return { sourceId, path: sourcePath(ctx.ownerId, sourceId, filename) };
}

/** Clears plans/runs/reviews and their artifacts (used when the experiment definition changes). */
async function resetLineage(ctx: LabCtx, expId: string) {
  const [runs, e] = await Promise.all([ctx.store.list("lab_plan_runs", { experiment_id: expId }), ctx.store.get("lab_experiments", expId)]);
  const frozen = e?.["frozen"] as FrozenMeta | null;
  const paths = [...runs.map((r) => s(r["dataset_storage_path"])), ...(frozen ? [frozen.datasetPath] : [])];
  await ctx.store.removeBlobs([...new Set(paths)]);
  await ctx.store.remove("lab_reviews", { experiment_id: expId });
  await ctx.store.remove("lab_plan_runs", { experiment_id: expId });
  await ctx.store.remove("lab_plan_versions", { experiment_id: expId });
}

/** Reads the uploaded object server-side, hashes, parses and profiles it, then persists source + experiment. */
export async function finalizeSource(ctx: LabCtx, input: { sourceId: string; filename: string; experimentId?: string | undefined }): Promise<ExperimentView> {
  const path = sourcePath(ctx.ownerId, assertId(input.sourceId), input.filename);
  const text = await ctx.store.getBlob(path);
  if (text === null) fail("The upload could not be found. Choose the file again.");
  let parsed: ParsedDataset;
  try {
    checkFileSize(new TextEncoder().encode(text!).length);
    parsed = parseText(input.filename, text!);
  } catch (e) {
    await ctx.store.removeBlobs([path]).catch(() => {});
    throw new LabError(e instanceof ParseError ? e.message : "This file could not be read.");
  }
  const t = ctx.now();
  await ctx.store.insert("lab_sources", {
    id: input.sourceId, owner_id: ctx.ownerId, filename: input.filename.slice(0, 300), bytes: new TextEncoder().encode(text!).length, format: parsed.format,
    fingerprint: await sha256Hex(text!), storage_path: path, columns: parsed.columns, warnings: parsed.warnings,
    preview_rows: parsed.rows.slice(0, 10), profile: buildProfile(parsed), created_at: t,
  });
  if (input.experimentId) {
    const e = await mustGet(ctx, "lab_experiments", input.experimentId);
    const oldSource = await ctx.store.get("lab_sources", s(e["source_id"]));
    await resetLineage(ctx, input.experimentId);
    await ctx.store.update("lab_experiments", input.experimentId, { source_id: input.sourceId, analysis: null, selected_experiment: null, frozen: null, frozen_run_id: null });
    if (oldSource) { await ctx.store.removeBlobs([s(oldSource["storage_path"])]); await ctx.store.remove("lab_sources", { id: s(oldSource["id"]) }); }
    return touch(ctx, input.experimentId);
  }
  const id = ctx.uid();
  await ctx.store.insert("lab_experiments", {
    id, owner_id: ctx.ownerId, source_id: input.sourceId, name: input.filename.replace(/\.[^.]+$/, "").replace(/[_-]+/g, " ").trim().slice(0, 200),
    goal: "", status: "source", created_at: t, updated_at: t,
  });
  return getExperimentView(ctx, id);
}

export async function updateExperiment(ctx: LabCtx, id: string, patch: { name?: string | undefined; goal?: string | undefined }) {
  await mustGet(ctx, "lab_experiments", id);
  const p: Rec = { updated_at: ctx.now() };
  if (patch.name !== undefined) p["name"] = patch.name.slice(0, 200);
  if (patch.goal !== undefined) p["goal"] = patch.goal.slice(0, 500);
  await ctx.store.update("lab_experiments", id, p);
  return getExperimentView(ctx, id);
}

// ---------- AI steps ----------
const metaOf = (v: ExperimentView) => ({ filename: v.source.filename, bytes: v.source.bytes, format: v.source.format, rowCount: v.source.profile.rowCount, columnCount: v.source.profile.columnCount });
type Out = { view: ExperimentView; aiError?: string };
const assertEditable = (v: ExperimentView) => { if (v.hopperId) fail("This experiment already has a saved BallHopper."); };

export async function analyze(ctx: LabCtx, id: string, goal?: string): Promise<Out> {
  if (goal !== undefined) await updateExperiment(ctx, id, { goal });
  const v = await getExperimentView(ctx, id);
  assertEditable(v);
  const r = await ctx.ai.analyze(capped({ source: metaOf(v), profile: v.source.profile, goal: v.goal }));
  if (!r.ok) return { view: v, aiError: r.error };
  await resetLineage(ctx, id);
  await ctx.store.update("lab_experiments", id, { analysis: r.data, selected_experiment: null, frozen: null, frozen_run_id: null });
  return { view: await touch(ctx, id) };
}

async function proposeInternal(ctx: LabCtx, v: ExperimentView): Promise<Out> {
  const r = await ctx.ai.plan(capped({ source: metaOf(v), profile: v.source.profile, goal: v.goal, understanding: v.analysis!.understanding, experiment: v.experiment, planVersion: 1 }));
  if (!r.ok) return { view: v, aiError: r.error };
  await ctx.store.insert("lab_plan_versions", { id: ctx.uid(), owner_id: ctx.ownerId, experiment_id: v.id, plan_version: 1, plan: { ...r.data, planVersion: 1 }, created_at: ctx.now() });
  return { view: await touch(ctx, v.id) };
}

/** choice: "recommended" or an index into the stored alternatives — resolved server-side. */
export async function chooseExperiment(ctx: LabCtx, id: string, choice: "recommended" | number): Promise<Out> {
  const v0 = await getExperimentView(ctx, id);
  assertEditable(v0);
  const a = v0.analysis ?? fail("Analyze the dataset first.");
  const x = choice === "recommended" ? a.recommendedExperiment : a.alternatives[choice];
  if (!x) fail("That experiment is not available.");
  await resetLineage(ctx, id);
  await ctx.store.update("lab_experiments", id, { selected_experiment: x, frozen: null, frozen_run_id: null });
  return proposeInternal(ctx, await touch(ctx, id));
}

export async function proposePlan(ctx: LabCtx, id: string): Promise<Out> {
  const v = await getExperimentView(ctx, id);
  assertEditable(v);
  if (!v.analysis || !v.experiment) fail("Choose an experiment first.");
  if (v.plans.length) return { view: v };
  return proposeInternal(ctx, v);
}

export async function revisePlan(ctx: LabCtx, id: string, instruction: string, clientErrors: string[]): Promise<Out> {
  const v = await getExperimentView(ctx, id);
  assertEditable(v);
  const prior = latestPlan(v);
  const understanding = v.analysis?.understanding, experiment = v.experiment;
  if (!understanding || !experiment || !prior) return fail("There is no plan to revise.");
  const run = latestRun(v), rv = run ? reviewFor(v, run.id) : null;
  const executionErrors = [...new Set([...checkPlanColumns(prior, v.source.columns), ...clientErrors.filter((e) => !isInfrastructureMessage(e)).map((e) => e.slice(0, 500))])].slice(0, 20);
  const planVersion = Math.max(...v.plans.map((p) => p.planVersion)) + 1;
  const r = await ctx.ai.revise(capped({
    source: metaOf(v), profile: v.source.profile, understanding, experiment, priorPlan: prior,
    review: rv, instruction: instruction.slice(0, 1000), executionErrors, planVersion,
  }));
  if (!r.ok) return { view: v, aiError: r.error };
  const integrity = checkScientificRevision(prior, r.data, experiment.targetColumnExpected, instruction.slice(0, 1000));
  if (integrity.error) return { view: v, aiError: integrity.error };
  if (JSON.stringify(r.data.operations) === JSON.stringify(prior.operations) && JSON.stringify(r.data.expectedOutput) === JSON.stringify(prior.expectedOutput))
    return { view: v, aiError: "The revision came back unchanged, so it was not kept. Add an instruction describing what should change." };
  await ctx.store.insert("lab_plan_versions", { id: ctx.uid(), owner_id: ctx.ownerId, experiment_id: id, plan_version: planVersion, plan: { ...r.data, planVersion, warnings: [...r.data.warnings, ...integrity.warnings] }, created_at: ctx.now() });
  await ctx.store.update("lab_experiments", id, { frozen: null, frozen_run_id: null });
  return { view: await touch(ctx, id) };
}

// ---------- deterministic execution ----------
const cadenceOf = (x: ExperimentDefinition | null) => { const c = x?.cadenceExpected; return c === "daily" ? "day" : c === "weekly" ? "week" : c === "monthly" ? "month" : null; };

/** Loads the stored source and current plan server-side and runs the deterministic DSL. */
export async function runPlan(ctx: LabCtx, id: string): Promise<{ view: ExperimentView; runId: string }> {
  const v = await getExperimentView(ctx, id);
  assertEditable(v);
  const plan = latestPlan(v) ?? fail("There is no plan to run.");
  const src = await mustGet(ctx, "lab_sources", v.source.id);
  const parsed = await loadSourceParsed(ctx, src);
  let result;
  try { result = executePlan(parsed, plan, { cadence: cadenceOf(v.experiment) }); }
  catch (e) { if (e instanceof PlanError) throw new PlanExecutionError(e.message); throw e; }
  const runId = ctx.uid();
  const run = toRun(result, plan, v.source.fingerprint, runId, ctx.now());
  const path = runPath(ctx.ownerId, id, plan.planVersion, runId);
  // Everything below is persistence: failures are infrastructure, never plan problems.
  try { await ctx.store.putBlob(path, JSON.stringify(run.dataset), "application/json"); }
  catch (e) { throw new PersistenceError("The run could not be saved. Nothing was changed; try running the plan again.", e); }
  try {
    await ctx.store.insert("lab_plan_runs", readableJson({
      id: runId, owner_id: ctx.ownerId, experiment_id: id, plan_version: plan.planVersion, source_fingerprint: v.source.fingerprint, dataset_storage_path: path,
      columns: run.dataset.columns, preview_rows: run.dataset.rows.slice(0, PREVIEW_ROWS), profile: run.profile, operation_audit: run.operationAudit,
      reconciliation: run.reconciliation, output_hash: run.outputHash, created_at: run.createdAt,
    }));
  } catch (e) {
    await ctx.store.removeBlobs([path]).catch(() => {});
    throw new PersistenceError("The run could not be saved. Nothing was changed; try running the plan again.", e);
  }
  return { view: await touch(ctx, id), runId };
}

export async function reviewRun(ctx: LabCtx, id: string, runId: string): Promise<Out> {
  const v = await getExperimentView(ctx, id);
  assertEditable(v);
  const run = v.runs.find((r) => r.id === runId) ?? fail("Run not found.");
  const plan = v.plans.find((p) => p.planVersion === run.planVersion)!;
  if (!v.analysis || !v.experiment) fail("Choose an experiment first.");
  const r = await ctx.ai.review(capped({ understanding: v.analysis!.understanding, experiment: v.experiment, plan, audit: run.operationAudit, reconciliation: run.reconciliation, transformedProfile: run.profile }));
  if (!r.ok) return { view: v, aiError: r.error };
  await ctx.store.insert("lab_reviews", { id: ctx.uid(), owner_id: ctx.ownerId, experiment_id: id, plan_version: run.planVersion, run_id: runId, review: r.data, created_at: ctx.now() });
  return { view: await touch(ctx, id) };
}

async function loadRunDataset(ctx: LabCtx, path: string): Promise<ParsedDataset> {
  const t = (await ctx.store.getBlob(path)) ?? fail("The stored experiment dataset is missing.");
  return JSON.parse(t!) as ParsedDataset;
}

/** Freezes the latest run of the latest plan into an immutable lineage pointer. */
export async function approveRun(ctx: LabCtx, id: string, runId: string, override: boolean): Promise<ExperimentView> {
  const v = await getExperimentView(ctx, id);
  assertEditable(v);
  const run = latestRun(v), plan = latestPlan(v);
  if (!run || !plan || run.id !== runId) fail("Only the latest run of the current plan can be approved.");
  if (!run!.reconciliation.ok) fail("This run is not mechanically valid.");
  const rv = reviewFor(v, runId);
  if (!override && rv?.verdict !== "ready") fail("The review has not marked this result ready. Confirm to use it anyway.");
  const row = await mustGet(ctx, "lab_plan_runs", runId);
  const runPathStored = s(row["dataset_storage_path"]);
  const dataset = await loadRunDataset(ctx, runPathStored);
  const full: DataPlanRun = { ...run!, dataset };
  const frozenId = ctx.uid();
  const f = freezeRun(full, plan!, v.experiment, frozenId, ctx.now(), override);
  let datasetPath = runPathStored;
  if (f.dataset !== dataset) { datasetPath = frozenPath(ctx.ownerId, id, frozenId); await ctx.store.putBlob(datasetPath, JSON.stringify(f.dataset), "application/json"); }
  const { dataset: fd, ...rest } = f;
  const meta: FrozenMeta = { ...rest, runId, datasetPath, rowCount: fd.rows.length, preview: { columns: fd.columns, rows: fd.rows.slice(0, PREVIEW_ROWS) } };
  await ctx.store.update("lab_experiments", id, { frozen: meta, frozen_run_id: runId });
  return touch(ctx, id);
}

export async function reopenReview(ctx: LabCtx, id: string): Promise<ExperimentView> {
  const v = await getExperimentView(ctx, id);
  assertEditable(v);
  const e = await mustGet(ctx, "lab_experiments", id);
  const f = e["frozen"] as FrozenMeta | null;
  if (f && !f.datasetPath.includes("/runs/")) await ctx.store.removeBlobs([f.datasetPath]);
  await ctx.store.update("lab_experiments", id, { frozen: null, frozen_run_id: null });
  return touch(ctx, id);
}

// ---------- BallHopper ----------
async function buildFromFrozen(ctx: LabCtx, id: string, recipeInput: unknown) {
  const e = await mustGet(ctx, "lab_experiments", id);
  const f = (e["frozen"] as FrozenMeta | null) ?? fail("Approve an experiment dataset first.");
  const parsedRecipe = recipeSchema.safeParse(recipeInput);
  if (!parsedRecipe.success || parsedRecipe.data.recipeVersion !== 1) fail("Ball settings are invalid.");
  const recipe = parsedRecipe.data as RecipeV1;
  const dataset = await loadRunDataset(ctx, f!.datasetPath);
  const problems = checkRecipeColumns(recipe, dataset.columns);
  if (problems.length) fail(problems.join(" "));
  return { recipe, f: f!, built: buildBallHopper(dataset.rows, recipe) };
}

/** Practice-only preview: first two and last Practice Ball. Championship/Exhibition values never leave the server here. */
export function practicePreview(balls: Ball[]): StagedBall[] {
  const p = getBallsForStage(balls, "practice");
  return p.length <= PRACTICE_PREVIEW ? p : [p[0]!, p[1]!, p[p.length - 1]!];
}

export async function previewBallHopper(ctx: LabCtx, id: string, recipe: unknown): Promise<BuildPreview> {
  const { built } = await buildFromFrozen(ctx, id, recipe);
  return { report: built.report, practicePreview: practicePreview(built.balls), practiceProfile: built.practiceProfile ?? null };
}

export async function saveBallHopper(ctx: LabCtx, id: string, recipe: unknown, name?: string): Promise<{ hopperId: string }> {
  const v = await getExperimentView(ctx, id);
  assertEditable(v);
  const { recipe: r, built } = await buildFromFrozen(ctx, id, recipe);
  if (!built.report.ok) fail("This BallHopper did not validate, so it was not saved.");
  if (name !== undefined) await ctx.store.update("lab_experiments", id, { name: name.slice(0, 200) });
  const hopperId = ctx.uid(), t = ctx.now(), path = ballsPath(ctx.ownerId, id, hopperId);
  const source = JSON.stringify(built.balls);
  // Keep the combined private artifact for historical callers; no scientific recomputation.
  await ctx.store.putBlob(path, source, "application/json");
  let files: StageFiles | undefined;
  try {
    files = await writeStageFiles(ctx, source, built.report as unknown as Record<string, unknown>);
    await ctx.store.insert("lab_ballhoppers", {
      id: hopperId, owner_id: ctx.ownerId, experiment_id: id, name: (name ?? v.name).trim() || v.source.filename, recipe: r, recipe_code: recipeToCode(r),
      validation: built.report, practice_preview: practicePreview(built.balls), balls_storage_path: path, created_at: t, updated_at: t,
      practice_profile: built.practiceProfile ?? null,
      stage_files: files,
    });
  } catch (e) {
    // A lost commit response is not proof of a failed insert: never delete committed artifacts.
    const committed = await ctx.store.get("lab_ballhoppers", hopperId);
    if (!committed) {
      if (files) await removeStageFiles(ctx, files);
      await ctx.store.removeBlobs([path]);
      throw e;
    }
    if (!files || stageFilesSchema.parse(committed["stage_files"]).practice.path !== files.practice.path) throw e;
  }
  await touch(ctx, id);
  return { hopperId };
}

export async function getHopperView(ctx: LabCtx, hopperId: string): Promise<HopperView> {
  const h = await mustGet(ctx, "lab_ballhoppers", hopperId);
  return {
    id: s(h["id"]), name: s(h["name"]), createdAt: s(h["created_at"]), updatedAt: s(h["updated_at"]),
    recipe: h["recipe"] as HopperView["recipe"], recipeCode: s(h["recipe_code"]), validation: h["validation"] as HopperView["validation"],
    practicePreview: h["practice_preview"] as StagedBall[], experiment: await getExperimentView(ctx, s(h["experiment_id"])),
    practiceProfile: (h["practice_profile"] as HopperView["practiceProfile"]) ?? null,
  };
}

/** Server-only: full stored Balls for a hopper. Never return this to clients; use `loadStageBalls`. */
export async function loadAllBalls(ctx: LabCtx, hopperId: string): Promise<Ball[]> {
  const h = await mustGet(ctx, "lab_ballhoppers", hopperId);
  return JSON.parse((await ctx.store.getBlob(s(h["balls_storage_path"]))) ?? fail("Balls artifact missing.")) as Ball[];
}

// ---------- delete ----------
/** Throws a clear LabError naming the League(s) that use any of these BallHoppers. */
export async function assertHoppersUnreferenced(ctx: LabCtx, hopperIds: string[]): Promise<void> {
  const links = (await Promise.all(hopperIds.map((h) => ctx.store.list("lab_league_ballhoppers", { ballhopper_id: h })))).flat();
  if (!links.length) return;
  const names = await Promise.all([...new Set(links.map((l) => s(l["league_id"])))].map(async (lid) => s((await ctx.store.get("lab_leagues", lid))?.["name"] ?? "an unnamed League")));
  fail(`This BallHopper is used by ${names.length === 1 ? "the League" : "the Leagues"} ${names.map((n) => `“${n}”`).join(", ")}. Remove it from ${names.length === 1 ? "that League" : "those Leagues"} first.`);
}

/** Deletes the experiment's whole lineage: storage artifacts first, then rows. */
export async function deleteExperiment(ctx: LabCtx, id: string): Promise<void> {
  const e = await mustGet(ctx, "lab_experiments", id);
  // League references are checked BEFORE any artifact is touched (the DB FK alone would fail only after blobs are gone).
  await assertHoppersUnreferenced(ctx, (await ctx.store.list("lab_ballhoppers", { experiment_id: id })).map((h) => s(h["id"])));
  const [runs, hoppers, src] = await Promise.all([
    ctx.store.list("lab_plan_runs", { experiment_id: id }), ctx.store.list("lab_ballhoppers", { experiment_id: id }), ctx.store.get("lab_sources", s(e["source_id"])),
  ]);
  const f = e["frozen"] as FrozenMeta | null;
  for (const h of hoppers) if (h["stage_files"] != null) await removeStageFiles(ctx, stageFilesSchema.parse(h["stage_files"]));
  const paths = [...runs.map((r) => s(r["dataset_storage_path"])), ...hoppers.map((h) => s(h["balls_storage_path"])), ...(f ? [f.datasetPath] : []), ...(src ? [s(src["storage_path"])] : [])];
  await ctx.store.removeBlobs([...new Set(paths)]);
  for (const t of ["lab_ballhoppers", "lab_reviews", "lab_plan_runs", "lab_plan_versions"] as const) await ctx.store.remove(t, { experiment_id: id });
  await ctx.store.remove("lab_experiments", { id });
  if (src) await ctx.store.remove("lab_sources", { id: s(src["id"]) });
}

export async function deleteHopper(ctx: LabCtx, hopperId: string): Promise<void> {
  const h = await mustGet(ctx, "lab_ballhoppers", hopperId);
  await assertHoppersUnreferenced(ctx, [hopperId]);
  await deleteExperiment(ctx, s(h["experiment_id"]));
}
