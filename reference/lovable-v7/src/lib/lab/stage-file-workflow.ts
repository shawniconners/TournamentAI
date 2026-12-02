import { STAGES } from "../ballhopper/types";
import { prepareStageFiles, stageBucket, stageFilesSchema, verifyStageBody, type StageFiles } from "./stage-files";
import type { LabCtx } from "./workflow";

export async function removeStageFiles(ctx: LabCtx, files: StageFiles) {
  for (const stage of STAGES) await ctx.store.removeBlobs([files[stage].path], stageBucket(stage));
}

/** Upload without overwrite and verify exact readback before any row advertises readiness. */
export async function writeStageFiles(ctx: LabCtx, source: string, validation: Record<string, unknown>): Promise<StageFiles> {
  const { bodies, files } = await prepareStageFiles(source, validation);
  const attempted: typeof STAGES[number][] = [];
  try {
    for (const stage of STAGES) {
      attempted.push(stage);
      await ctx.store.putBlob(files[stage].path, bodies[stage], "application/json", stageBucket(stage));
      await verifyStageBody(await ctx.store.getBlob(files[stage].path, stageBucket(stage)), stage, files[stage]);
    }
    return files;
  } catch {
    // Includes an upload whose response was lost; ownership-scoped cleanup is idempotent.
    for (const stage of attempted) await ctx.store.removeBlobs([files[stage].path], stageBucket(stage));
    throw new Error("Could not store verified stage files. No BallHopper was committed.");
  }
}

/** Explicit owner action, one Hopper at a time. Never called on page load or during League play. */
export async function convertHopperStageFiles(ctx: LabCtx, id: string): Promise<{ id: string; status: "ready" | "unsupported" }> {
  const { mustGet } = await import("./workflow");
  const h = await mustGet(ctx, "lab_ballhoppers", id);
  if (h["stage_files"] != null) {
    const files = stageFilesSchema.parse(h["stage_files"]);
    for (const stage of STAGES) await verifyStageBody(await ctx.store.getBlob(files[stage].path, stageBucket(stage)), stage, files[stage]);
    return { id, status: "ready" };
  }
  const validation = h["validation"] as Record<string, unknown>;
  if (validation["reportVersion"] !== 1) return { id, status: "unsupported" };
  const source = await ctx.store.getBlob(h["balls_storage_path"] as string);
  if (source === null) throw new Error("Could not load the original BallHopper artifact.");
  const files = await writeStageFiles(ctx, source, validation);
  try {
    await ctx.store.update("lab_ballhoppers", id, { stage_files: files });
  } catch {
    // Concurrent conversion or ambiguous transport: inspect the durable row before cleanup.
    const current = await mustGet(ctx, "lab_ballhoppers", id);
    const committed = current["stage_files"] == null ? null : stageFilesSchema.parse(current["stage_files"]);
    if (committed?.practice.path !== files.practice.path) await removeStageFiles(ctx, files);
    if (!committed) throw new Error("Could not commit stage metadata. Retry conversion.");
  }
  // Re-read and verify all three committed objects, not just successful HTTP upload responses.
  return convertHopperStageFiles(ctx, id);
}