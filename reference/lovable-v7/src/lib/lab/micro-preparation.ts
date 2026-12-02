import type { LabStore } from './workflow';
import { stageFilesSchema, verifyStageBody, PUBLIC_STAGE_BUCKET } from './stage-files';
import { buildInitializationProfile } from '../engine/initialization';
import type { PracticeProfileV1 } from '../ballhopper/practice-profile';
import { microConfigSchema, MICRO_VERSION, type MicroInput, type MicroConfig } from '../micro-league/config';

/** Explicit owner Runner exception; never reads Exhibition or combined originals. No writes. */
export async function prepareMicro(store: Pick<LabStore, 'get' | 'getBlob'>, ownerId: string, config: MicroConfig): Promise<MicroInput> {
  microConfigSchema.parse(config);
  const row = await store.get('lab_ballhoppers', config.hopperId);
  if (!row || row['owner_id'] !== ownerId) throw new Error('Micro data source unavailable.');
  const files = stageFilesSchema.parse(row['stage_files']);
  const validation = row['validation'] as Record<string, unknown> | null;
  if (!validation || validation['reportVersion'] !== 1 || validation['ok'] !== true || files.practice.count !== validation['practiceBalls'] || files.championship.count !== validation['championshipBalls'] || files.exhibition.count !== validation['exhibitionBalls'] || files.practice.count + files.championship.count + files.exhibition.count !== validation['totalBalls']) throw new Error('Micro stage counts do not match.');
  // Conservative first-slice server response/memory bound; refuse, never truncate.
  if (files.practice.bytes + files.championship.bytes > 16 * 1024 * 1024) throw new Error('Micro snapshots exceed the 16 MiB first-slice limit.');
  const profile = buildInitializationProfile([{ id: config.hopperId, practiceProfile: row['practice_profile'] as PracticeProfileV1 | null }], config.shape);
  const practice = await verifyStageBody(await store.getBlob(files.practice.path, PUBLIC_STAGE_BUCKET), 'practice', files.practice);
  const championship = await verifyStageBody(await store.getBlob(files.championship.path, PUBLIC_STAGE_BUCKET), 'championship', files.championship);
  const minimal = (balls: typeof practice) => balls.map(({ id, stage, values }) => ({ id, stage: stage as 'practice' | 'championship', values }));
  return { version: MICRO_VERSION, config, birth: { constantMin: -profile.workingCeiling, constantMax: profile.workingCeiling, variableMin: -profile.workingCeiling, variableMax: profile.workingCeiling, diversityPasses: config.diversityPasses, initialization: profile }, source: { hopperId: config.hopperId, name: String(row['name']), sourceSha256: files.sourceSha256, practiceSha256: files.practice.sha256, championshipSha256: files.championship.sha256 }, practice: { id: config.hopperId, balls: minimal(practice) }, championship: { id: config.hopperId, balls: minimal(championship) } };
}