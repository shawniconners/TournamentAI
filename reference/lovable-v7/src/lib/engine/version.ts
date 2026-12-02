import { RANDOM_VERSION } from "./random";
/**
 * Reproducibility contract: ENGINE_VERSION + Universe spec + League setup + League seed
 * => the exact same original Players. Bump ENGINE_VERSION whenever Player generation,
 * Felt semantics, stream paths, reproduction or mutation behaviour changes.
 */
/**
 * v7 (current): tennis v8 uses TRUE Deuce #33, 33–33 set coin, first to two sets.
 * v6 (historical): Engine v5 + tai-tennis-v7: a 100–100 tiebreak deadlock awards the set by seeded
 * tiebreak-deadlock-coin-v1 (no shootout Balls, no Felt). Everything else unchanged from v5.
 * v5 (historical): Engine v4 + random-point-v1 competitive point Ball selection (tai-tennis-v6).
 * v4 (historical): Engine v3 runtime semantics unchanged (persistent Variables, tai-tennis-v5, game
 * deadlock, Championship freeze, isolated Exhibition) + multi-scale-v1 Practice-derived initialization:
 * gen0-v2 births and tai-reproduction-v2 REPLACE sample per-position stored bands.
 * v3 (historical, read-only): v2 persistent-Variable semantics unchanged, plus tai-tennis-v5's game deadlock at
 * TRUE Deuce #100 (seeded game coin). Reproduction keys embed this id, so v3 histories are distinct.
 * v2 (historical, read-only): persistent Variables, no game deadlock (tai-tennis-v4).
 * v2 semantics: Variables are persistent mutable Player state — every successful Felt shot in
 * Practice, Qualifier, deadlock shootout and Championship replaces the Player's current
 * racket.variables (no point/match reset). Birth, RNG, Felt operators and reproduction math are
 * unchanged; v2 changes the parent state reproduction reads and every key that embeds this id.
 * v1 (historical, read-only): Variables reset to the birth values at the start of every point.
 */
export const ENGINE_VERSION = "tai-engine-v7" as const;
export const HISTORICAL_ENGINE_VERSIONS = ["tai-engine-v1", "tai-engine-v2", "tai-engine-v3", "tai-engine-v4", "tai-engine-v5", "tai-engine-v6"] as const;
/**
 * Immutable per-League profile: which historical/current artifact versions a League of this Engine
 * version reads. Only ENGINE_VERSION Leagues may execute; v1 Leagues are read-only history.
 */
export const ENGINE_PROFILES = {
  "tai-engine-v7": { tournament: "tai-tennis-v8", ballSchedule: "random-point-v1", champion: "champion-v2", exhibition: "exhibition-v2", population: "gen0-v2", reproduction: "tai-reproduction-v2", initialization: "multi-scale-v1" },
  "tai-engine-v6": { tournament: "tai-tennis-v7", ballSchedule: "random-point-v1", champion: "champion-v2", exhibition: "exhibition-v2", population: "gen0-v2", reproduction: "tai-reproduction-v2", initialization: "multi-scale-v1" },
  "tai-engine-v5": { tournament: "tai-tennis-v6", ballSchedule: "random-point-v1", champion: "champion-v2", exhibition: "exhibition-v2", population: "gen0-v2", reproduction: "tai-reproduction-v2", initialization: "multi-scale-v1" },
  "tai-engine-v4": { tournament: "tai-tennis-v5", ballSchedule: "balanced-round-robin-v1", champion: "champion-v2", exhibition: "exhibition-v2", population: "gen0-v2", reproduction: "tai-reproduction-v2", initialization: "multi-scale-v1" },
  "tai-engine-v3": { tournament: "tai-tennis-v5", ballSchedule: "balanced-round-robin-v1", champion: "champion-v2", exhibition: "exhibition-v2", population: "gen0-v1", reproduction: "tai-reproduction-v1", initialization: null },
  "tai-engine-v2": { tournament: "tai-tennis-v4", ballSchedule: "balanced-round-robin-v1", champion: "champion-v2", exhibition: "exhibition-v2", population: "gen0-v1", reproduction: "tai-reproduction-v1", initialization: null },
  "tai-engine-v1": { tournament: "tai-tennis-v3", ballSchedule: "balanced-round-robin-v1", champion: "champion-v1", exhibition: "exhibition-v1", population: "gen0-v1", reproduction: "tai-reproduction-v1", initialization: null },
} as const;
export function engineProfile(v: unknown) {
  const p = typeof v === "string" ? (ENGINE_PROFILES as Record<string, (typeof ENGINE_PROFILES)[keyof typeof ENGINE_PROFILES]>)[v] : undefined;
  if (!p) throw new Error("Unsupported Engine version.");
  return p;
}
export type EngineVersion = typeof ENGINE_VERSION | (typeof HISTORICAL_ENGINE_VERSIONS)[number];
export const REPRODUCIBILITY_RANDOM_VERSION = RANDOM_VERSION;
