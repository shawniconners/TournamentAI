import { isStagedBall, type Ball, type Stage, type StagedBall } from "./types";

/**
 * Stage access boundary for future tournament code. Pure.
 *
 * - Practice tournaments / evolution request ONLY "practice".
 * - The Championship Tournament requests ONLY "championship".
 * - The Exhibition evaluator requests "exhibition" ONLY after a champion is
 *   frozen; Exhibition must never influence selection, mutation or tuning.
 * - Any future learned scaling/feature fitting is fitted on Practice only and
 *   applied unchanged to later stages.
 *
 * Legacy (train/holdout) Balls are never returned.
 */
export const STAGE_LABEL: Record<Stage, string> = { practice: "Practice", championship: "Championship", exhibition: "Exhibition" };

export function getBallsForStage(balls: Ball[], stage: Stage): StagedBall[] {
  return balls.filter((b): b is StagedBall => isStagedBall(b) && b.stage === stage);
}

/** Stages whose contents the UI may show before the tournament engine exists. */
export const PREVIEWABLE_STAGES: readonly Stage[] = ["practice"];
