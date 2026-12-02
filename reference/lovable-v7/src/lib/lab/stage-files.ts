import { z } from "zod";
import { STAGES, type Ball, type Stage, type StagedBall } from "../ballhopper/types";

export const PUBLIC_STAGE_BUCKET = "tournamentai-stage-capabilities";
export const PRIVATE_STAGE_BUCKET = "tournamentai-exhibition-private";
export const STAGE_FILE_VERSION = "ballhopper-stage-v1";
export const MAX_STAGE_BYTES = 50 * 1024 * 1024;
// Canonical externally reachable Storage origin; never use the sandbox backend or preview proxy.
export const STAGE_STORAGE_ORIGIN = "https://foiusuyyhneiwggqiffe.supabase.co";
const hex = z.string().regex(/^[0-9a-f]{64}$/);
const file = z.object({ path: z.string().regex(/^[0-9a-f]{64}\.json$/), sha256: hex,
  bytes: z.number().int().min(1).max(MAX_STAGE_BYTES), count: z.number().int().positive().safe() }).strict();
export const stageFilesSchema = z.object({ version: z.literal(STAGE_FILE_VERSION), format: z.literal("json"),
  sourceSha256: hex, practice: file, championship: file, exhibition: file }).strict();
export type StageFiles = z.infer<typeof stageFilesSchema>;
export const stageBucket = (stage: Stage) => stage === "exhibition" ? PRIVATE_STAGE_BUCKET : PUBLIC_STAGE_BUCKET;
export const publicStageUrl = (path: string) => {
  if (!/^[0-9a-f]{64}\.json$/.test(path)) throw new Error("Invalid stage metadata.");
  return `${STAGE_STORAGE_ORIGIN}/storage/v1/object/public/${PUBLIC_STAGE_BUCKET}/${path}`;
};
export async function fileSha256(text: string): Promise<string> {
  return Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text))), b => b.toString(16).padStart(2, "0")).join("");
}
export function randomStagePath(): string {
  return Array.from(crypto.getRandomValues(new Uint8Array(32)), b => b.toString(16).padStart(2, "0")).join("") + ".json";
}
export function parseStageBody(body: string, stage: Stage): StagedBall[] {
  const balls: unknown = JSON.parse(body);
  if (!Array.isArray(balls) || !balls.length || balls.some(b => !b || typeof b !== "object" || b.stage !== stage ||
    typeof b.id !== "string" || !Array.isArray(b.values) || b.values.length !== 100 || b.values.some((n: unknown) => typeof n !== "number" || !Number.isFinite(n)))) {
    throw new Error("Stage file integrity check failed.");
  }
  return balls as StagedBall[];
}
/** Partition the stored final Balls, never regenerate, normalize or reorder them. */
export async function prepareStageFiles(source: string, validation: Record<string, unknown>) {
  const balls: Ball[] = JSON.parse(source);
  if (!Array.isArray(balls) || balls.some(b => !STAGES.includes(b.stage as Stage))) throw new Error("Legacy BallHopper format is unsupported.");
  const bodies = {} as Record<Stage, string>;
  const entries = {} as Record<Stage, StageFiles[Stage]>;
  for (const stage of STAGES) {
    const body = JSON.stringify(balls.filter(b => b.stage === stage));
    const selected = parseStageBody(body, stage), bytes = new TextEncoder().encode(body).length;
    if (selected.length !== validation[`${stage}Balls`] || bytes > MAX_STAGE_BYTES) throw new Error("Stage file integrity check failed.");
    bodies[stage] = body;
    entries[stage] = { path: randomStagePath(), sha256: await fileSha256(body), bytes, count: selected.length };
  }
  if (balls.length !== validation["totalBalls"]) throw new Error("Stage file integrity check failed.");
  const files = stageFilesSchema.parse({ version: STAGE_FILE_VERSION, format: "json", sourceSha256: await fileSha256(source), ...entries });
  if (new Set(STAGES.map(stage => files[stage].path)).size !== 3) throw new Error("Stage identifier collision.");
  return { bodies, files };
}
export async function verifyStageBody(body: string | null, stage: Stage, metadata: StageFiles[Stage]): Promise<StagedBall[]> {
  if (body === null || new TextEncoder().encode(body).length !== metadata.bytes || await fileSha256(body) !== metadata.sha256) throw new Error("Stage file integrity check failed.");
  const balls = parseStageBody(body, stage);
  if (balls.length !== metadata.count) throw new Error("Stage file integrity check failed.");
  return balls;
}