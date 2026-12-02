import { z } from "zod";
import { BALL_SIZE } from "./types";

/**
 * BallHopperRecipe — the only conversion description the engine executes.
 *
 * recipeVersion 1 (current): chronological three-stage partition of each
 * cleaned, ordered series into Practice → Championship → Exhibition. Balls that
 * would cross a stage boundary are always purged (hard invariant).
 *
 * recipeVersion 0 (LEGACY, read-only compatibility): train/holdout split. Kept
 * so saved BallHoppers stay readable; new hoppers never use it.
 *
 * Transforms are limited to ones that cannot leak future information. Any
 * future learned normalization/scaling/feature fitting must be fitted on
 * Practice only and applied unchanged to Championship/Exhibition.
 */
export const MISSING_STRATEGIES = ["drop"] as const;
export const TRANSFORMS = ["none", "difference", "percent-change"] as const;
export const SORT_AS = ["number", "date", "string"] as const;
export const BOUNDARY_POLICY = "purge-crossing-windows" as const;
export const DEFAULT_STAGE_FRACTIONS = { practiceFraction: 0.7, championshipFraction: 0.15, exhibitionFraction: 0.15 } as const;
const SUM_TOLERANCE = 1e-6;

const common = {
  sortColumn: z.string().min(1).nullable(),
  sortDirection: z.enum(["asc", "desc"]),
  sortAs: z.enum(SORT_AS),
  groupByColumn: z.string().min(1).nullable(),
  valueColumn: z.string().min(1),
  missingStrategy: z.enum(MISSING_STRATEGIES),
  transform: z.enum(TRANSFORMS),
  windowSize: z.literal(BALL_SIZE),
  stride: z.number().int().min(1).max(BALL_SIZE),
};

/** LEGACY v0 train/holdout recipe. */
export const legacyRecipeV0Schema = z.object({
  recipeVersion: z.literal(0),
  ...common,
  holdoutFraction: z.number().min(0).max(0.5),
  purgeOverlap: z.boolean(),
});

const fraction = z.number().gt(0).lt(1);
export const recipeV1Schema = z.object({
  recipeVersion: z.literal(1),
  ...common,
  practiceFraction: fraction,
  championshipFraction: fraction,
  exhibitionFraction: fraction,
  boundaryPolicy: z.literal(BOUNDARY_POLICY),
});

export const recipeSchema = z.discriminatedUnion("recipeVersion", [legacyRecipeV0Schema, recipeV1Schema]).superRefine((r, ctx) => {
  if (r.recipeVersion === 1 && !stageFractionsValid(r)) ctx.addIssue({ code: z.ZodIssueCode.custom, message: "Practice, Championship and Exhibition must add up to 100%.", path: ["exhibitionFraction"] });
});

export type LegacyRecipeV0 = z.infer<typeof legacyRecipeV0Schema>;
export type RecipeV1 = z.infer<typeof recipeV1Schema>;
export type BallHopperRecipe = LegacyRecipeV0 | RecipeV1;

export const isStagedRecipe = (r: BallHopperRecipe): r is RecipeV1 => r.recipeVersion === 1;

export function stageFractionsValid(r: Pick<RecipeV1, "practiceFraction" | "championshipFraction" | "exhibitionFraction">): boolean {
  const fs = [r.practiceFraction, r.championshipFraction, r.exhibitionFraction];
  return fs.every((f) => Number.isFinite(f) && f > 0 && f < 1) && Math.abs(fs[0]! + fs[1]! + fs[2]! - 1) <= SUM_TOLERANCE;
}

/** New BallHoppers: recipe v1, 70/15/15. */
export function defaultRecipe(valueColumn: string): RecipeV1 {
  return {
    recipeVersion: 1, sortColumn: null, sortDirection: "asc", sortAs: "number", groupByColumn: null,
    valueColumn, missingStrategy: "drop", transform: "none", windowSize: BALL_SIZE, stride: 1,
    ...DEFAULT_STAGE_FRACTIONS, boundaryPolicy: BOUNDARY_POLICY,
  };
}

/** LEGACY v0 recipe — for tests / compatibility only. */
export function legacyDefaultRecipe(valueColumn: string): LegacyRecipeV0 {
  return {
    recipeVersion: 0, sortColumn: null, sortDirection: "asc", sortAs: "number", groupByColumn: null,
    valueColumn, missingStrategy: "drop", transform: "none", windowSize: BALL_SIZE,
    stride: 1, holdoutFraction: 0.2, purgeOverlap: true,
  };
}

/** Column references must exist in the parsed dataset. Returns problems, empty when valid. */
export function checkRecipeColumns(recipe: BallHopperRecipe, columns: string[]): string[] {
  const has = new Set(columns);
  const out: string[] = [];
  const ref = (label: string, c: string | null) => { if (c !== null && !has.has(c)) out.push(`${label} column "${c}" is not in the data.`); };
  ref("Value", recipe.valueColumn);
  ref("Sort", recipe.sortColumn);
  ref("Group", recipe.groupByColumn);
  return out;
}

export const pct = (f: number) => `${Math.round(f * 1000) / 10}%`;

/** Readable form of what the engine executes. Display only. */
export function recipeToCode(r: BallHopperRecipe): string {
  const base = {
    sort: r.sortColumn ? { column: r.sortColumn, direction: r.sortDirection, as: r.sortAs } : null,
    groupBy: r.groupByColumn, value: r.valueColumn, missing: r.missingStrategy, transform: r.transform,
    window: r.windowSize, stride: r.stride,
  };
  const opts = isStagedRecipe(r)
    ? { ...base, stages: { practice: r.practiceFraction, championship: r.championshipFraction, exhibition: r.exhibitionFraction, boundary: r.boundaryPolicy } }
    : { ...base, holdout: { finalFraction: r.holdoutFraction, purgeOverlap: r.purgeOverlap } };
  return `// BallHopper recipe v${r.recipeVersion}${isStagedRecipe(r) ? "" : " (legacy)"}\nconst hopper = createBallHopper(rows, ${JSON.stringify(opts, null, 2)});`;
}
