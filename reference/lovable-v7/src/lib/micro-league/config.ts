import { z } from 'zod';
import type { BirthSpec, Player } from '../engine/player';
import type { TournamentHopper, SetScore, Pair } from '../tournament/types';
import type { MicroDiagnosticsSnapshot } from './diagnostics';

export const MICRO_VERSION = 'micro-league-v2' as const;
export type MicroVersion = 'micro-league-v1' | typeof MICRO_VERSION;
export const microConfigSchema = z.object({
  hopperId: z.string().uuid(),
  seed: z.string().regex(/^[0-9a-f]{32}$/, 'Seed must be 32 lowercase hexadecimal characters.'),
  cycles: z.number().int().min(1).max(1_000_000),
  shape: z.object({ codeLines: z.number().int().min(1).max(10000), constants: z.number().int().min(1).max(1000), variables: z.number().int().min(1).max(1000) }).strict(),
  diversityPasses: z.number().int().min(0).max(100000),
}).strict();
export type MicroConfig = z.infer<typeof microConfigSchema>;
export interface MicroInput {
  version: MicroVersion; config: MicroConfig; birth: BirthSpec;
  source: { hopperId: string; name: string; sourceSha256: string; practiceSha256: string; championshipSha256: string };
  practice: TournamentHopper; championship: TournamentHopper;
}
export interface MicroResult {
  version: MicroVersion; config: MicroConfig; source: MicroInput['source'];
  champion: Player; championIdentity: string; championFingerprint: string; provenanceFingerprint: string;
  completed: number; matches: number; points: number; shots: number; runtimeErrors: number;
  championship: { sets: Pair; setScores: SetScore[] }; elapsedMs: number;
}
// Temporary diagnostics are transport-only, never added to MicroResult or hashed provenance.
export type MicroEvent = { type: 'progress'; completed: number; total: number; stage?: 'Practice' | 'Championship'; diagnostics?: MicroDiagnosticsSnapshot } | { type: 'complete'; result: MicroResult; diagnostics?: MicroDiagnosticsSnapshot } | { type: 'error'; error: string; diagnostics?: MicroDiagnosticsSnapshot };