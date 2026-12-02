export type LeagueLifecycle = "not-started" | "in-progress" | "completed";
import type { AIAnalysis, AIReview, DataPlan, ExperimentDefinition } from "../ballhopper/investigation";
import type { OperationAudit, ReconciliationReport } from "../ballhopper/dataplan";
import type { FrozenExperimentDataset } from "../ballhopper/lineage";
import type { BallHopperRecipe } from "../ballhopper/recipe";
import type { DatasetProfile, Row, StagedBall, ValidationReport } from "../ballhopper/types";
import type { PracticeProfileV1 } from "../ballhopper/practice-profile";
import type { InitializationProfile } from "../engine/initialization";

/**
 * Client-facing views of the server-backed lab. These never contain full
 * datasets or Championship/Exhibition Ball values — only previews, counts,
 * hashes and metadata.
 */
/** `kind: "plan"` = the DataPlan itself cannot execute (AI revision may help); anything else is technical (retry, never revise). */
export type Result<T> = { ok: true; data: T } | { ok: false; error: string; kind?: "plan" | "save" };

export const LAB_BUCKET = "tournamentai-lab-private";

export interface PreviewTable { columns: string[]; rows: Row[] }

export interface SourceView {
  id: string; filename: string; bytes: number; format: "csv" | "json"; fingerprint: string;
  profile: DatasetProfile; columns: string[]; warnings: string[]; previewRows: Row[]; createdAt: string;
}

export interface RunView {
  id: string; planVersion: number; sourceFingerprint: string; profile: DatasetProfile;
  operationAudit: OperationAudit[]; reconciliation: ReconciliationReport; outputHash: string; createdAt: string;
  preview: PreviewTable;
}

/** Frozen lineage pointer (the dataset itself stays in private storage). */
export interface FrozenMeta extends Omit<FrozenExperimentDataset, "dataset"> {
  runId: string; datasetPath: string; rowCount: number; preview: PreviewTable;
}
export type FrozenView = Omit<FrozenMeta, "datasetPath">;

export interface ReviewView { planVersion: number; runId: string; review: AIReview; createdAt: string }

export type ExperimentStatus = "source" | "understand" | "plan" | "review" | "frozen" | "complete";

export interface ExperimentView {
  id: string; name: string; goal: string; status: ExperimentStatus; createdAt: string; updatedAt: string;
  source: SourceView;
  analysis: AIAnalysis | null; experiment: ExperimentDefinition | null;
  plans: DataPlan[]; runs: RunView[]; reviews: ReviewView[]; frozen: FrozenView | null;
  hopperId: string | null;
}

export interface BuildPreview { report: ValidationReport; practicePreview: StagedBall[]; practiceProfile: PracticeProfileV1 | null }

export interface HopperView {
  id: string; name: string; createdAt: string; updatedAt: string;
  recipe: BallHopperRecipe; recipeCode: string; validation: ValidationReport;
  practicePreview: StagedBall[]; experiment: ExperimentView;
  practiceProfile: PracticeProfileV1 | null;
}

export interface HopperSummary { id: string; experimentId: string; name: string; filename: string; totalBalls: number; ok: boolean; createdAt: string; practiceProfile: PracticeProfileV1 | null }
export interface ExperimentSummary { id: string; name: string; filename: string; status: ExperimentStatus; updatedAt: string }
export interface LabListing { hoppers: HopperSummary[]; inProgress: ExperimentSummary[] }

export interface UniverseSummary {
  id: string; name: string; specVersion: number; racketLanguage: string; codeLines: number; constants: number; variables: number;
  structuralSlots: number; dnaWeights: number; mutationWeightsPerArray: number; leagueCount: number; createdAt: string;
}
export interface UniverseView extends UniverseSummary { leagues: { id: string; name: string }[] }
export interface LeagueSummary {
  id: string; name: string; universeId: string; universeName: string; players: number; practiceTournaments: number;
  ballHopperCount: number; locked: boolean; lifecycle: LeagueLifecycle; createdAt: string;
  /** Engine v1-v3: the global birth ranges. Engine v4: only the ±workingCeiling compatibility envelope (never sampled). */
  initialConstantMin: number; initialConstantMax: number; initialVariableMin: number; initialVariableMax: number; initialDiversityPasses: number;
  /** Engine v4 stored multi-scale-v1 profile; null for historical Leagues. */
  initialization: InitializationProfile | null;
}
export type PopulationStatus = "legacy-missing" | "creating" | "ready";
export interface LeagueView extends LeagueSummary { updatedAt: string; population: { status: PopulationStatus; createdAt: string | null; version: string | null; fingerprint: string | null }; shape: { codeLines: number; constants: number; variables: number }; randomSeed: string; engineVersion: string; ballHoppers: { id: string; name: string; totalBalls: number }[] }
