/**
 * BallHopper v0 domain types. Pure data — no UI, no cloud, no browser APIs —
 * so the engine can later move into a Web Worker or onto a server.
 *
 * A Ball is exactly BALL_SIZE finite numbers in sequence: values 1–99 are the
 * visible inputs and value 100 is the Ball Number (the prediction target).
 */
export const BALL_SIZE = 100;

export type Cell = string | number | boolean | null;
export type Row = Record<string, Cell>;

/** Parsed tabular source, parsed server-side so a plan or recipe can be re-run. */
export interface ParsedDataset {
  columns: string[];
  rows: Row[];
  format: "csv" | "json";
  warnings: string[];
}

export type ColumnType = "number" | "date" | "string" | "boolean" | "mixed" | "empty";

export interface ColumnProfile {
  name: string;
  type: ColumnType;
  nonNull: number;
  missing: number;
  /** Distinct non-null values, capped at UNIQUE_CAP. */
  unique: number;
  uniqueCapped: boolean;
  min?: number;
  max?: number;
  mean?: number;
  dateMin?: string;
  dateMax?: string;
  samples: string[];
  /** Most frequent values for low-cardinality text columns. */
  topValues?: { value: string; count: number }[];
}

/** Compact profile — the only dataset description that may be sent to AI. */
export interface DatasetProfile {
  rowCount: number;
  columnCount: number;
  columns: ColumnProfile[];
  sampleRows: Record<string, string | null>[];
}

/** LEGACY (recipe v0) split. */
export type Split = "train" | "holdout";

/**
 * TournamentAI stages (recipe v1), chronological:
 * - practice: evolution, mutation, tuning, experimentation.
 * - championship: unseen during Practice; picks the champion.
 * - exhibition: sealed until the champion is frozen; final honest measurement only.
 */
export type Stage = "practice" | "championship" | "exhibition";
export const STAGES: readonly Stage[] = ["practice", "championship", "exhibition"];

interface BallBase {
  /** Stable id: `<groupIndex>:<startIndex>`. */
  id: string;
  group: string;
  /** Index of the first value within the group's cleaned, ordered series. */
  start: number;
  values: number[];
}
export interface LegacyBall extends BallBase { split: Split; stage?: undefined }
export interface StagedBall extends BallBase { stage: Stage; split?: undefined }
export type Ball = LegacyBall | StagedBall;
export const isStagedBall = (b: Ball): b is StagedBall => b.stage !== undefined;

interface ReportBase {
  sourceRows: number;
  invalidSortRows: number;
  missingValueRows: number;
  nonFiniteAfterTransform: number;
  groups: number;
  shortGroups: { group: string; length: number }[];
  totalBalls: number;
  allExactly100: boolean;
  allFinite: boolean;
  /** FNV-1a hash of every Ball (id, split/stage, values). */
  outputHash: string;
  /** Second independent run produced the identical hash. */
  deterministic: boolean;
  errors: string[];
  ok: boolean;
}

/** LEGACY (recipe v0) report. */
export interface LegacyValidationReport extends ReportBase {
  reportVersion?: undefined;
  trainBalls: number;
  holdoutBalls: number;
  purgedBalls: number;
}

/** Exact integer observation boundaries of one series: [0,practiceEnd) [practiceEnd,championshipEnd) [championshipEnd,exhibitionEnd). */
export interface StagePartition { group: string; usableValues: number; practiceEnd: number; championshipEnd: number; exhibitionEnd: number }

export interface StagedValidationReport extends ReportBase {
  reportVersion: 1;
  practiceBalls: number;
  championshipBalls: number;
  exhibitionBalls: number;
  boundaryPurgedBalls: number;
  partitions: StagePartition[];
  /** Every Ball lies wholly inside its stage's observation region. */
  allWithinStage: boolean;
}

export type ValidationReport = LegacyValidationReport | StagedValidationReport;
export const isStagedReport = (r: ValidationReport): r is StagedValidationReport => r.reportVersion === 1;
