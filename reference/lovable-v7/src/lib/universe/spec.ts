import { z } from "zod";
import { FELT_LANGUAGE_ID, MAX_DIVERSITY_PASSES } from "../racket/felt";

/**
 * Universe = immutable Player architecture. Pure: no DOM, network or cloud.
 * The Ball contract (99 visible values + 1 target = 100) is Engine-fixed and
 * deliberately NOT part of a Universe. Mutation mechanics are Engine behaviour.
 */
export const UNIVERSE_SPEC_VERSION = 1;
/** Felt is the Racket language (see src/lib/racket/felt.ts). Never JavaScript. */
export const RACKET_LANGUAGES = [{ id: FELT_LANGUAGE_ID, label: "Felt v1" }] as const;
export type RacketLanguage = (typeof RACKET_LANGUAGES)[number]["id"];
export const UNIVERSE_DEFAULTS = { racketLanguage: FELT_LANGUAGE_ID as RacketLanguage, codeLines: 1000, constants: 100, variables: 100 };
export const MAX_COUNT = 1_000_000;

const count = z.number().int().min(1).max(MAX_COUNT);
const name = z.string().trim().min(1, "Name is required.").max(200);
export const universeSpecSchema = z.object({
  racketLanguage: z.enum(RACKET_LANGUAGES.map((l) => l.id) as [RacketLanguage, ...RacketLanguage[]]),
  codeLines: count, constants: count, variables: count,
});
export type UniverseSpec = z.infer<typeof universeSpecSchema>;
export const newUniverseSchema = universeSpecSchema.extend({ name });

/** Structural (heritable) elements = code lines + constants + variables — no Shot slot; DNA weights and each mutation array share this count. */
export function derivedCounts(spec: Pick<UniverseSpec, "codeLines" | "constants" | "variables">) {
  const slots = spec.codeLines + spec.constants + spec.variables;
  return { structuralSlots: slots, dnaWeights: slots, mutationWeightsPerArray: slots };
}
export const languageLabel = (id: string) => RACKET_LANGUAGES.find((l) => l.id === id)?.label ?? id;

/** League Players must be an integer power of 2 (clean brackets): 2..MAX_LEAGUE_PLAYERS. The DB enforces the same. */
export const MIN_LEAGUE_PLAYERS = 2;
export const MAX_LEAGUE_PLAYERS = 2 ** Math.floor(Math.log2(MAX_COUNT)); // 524,288
export const LEAGUE_PLAYER_OPTIONS: readonly number[] = Array.from({ length: Math.log2(MAX_LEAGUE_PLAYERS) }, (_, i) => 2 ** (i + 1));
export const isValidLeaguePlayers = (x: number) =>
  Number.isInteger(x) && x >= MIN_LEAGUE_PLAYERS && x <= MAX_LEAGUE_PLAYERS && (x & (x - 1)) === 0;
const leaguePlayers = z.number().refine(isValidLeaguePlayers, `Players must be a power of 2 from ${MIN_LEAGUE_PLAYERS} to ${MAX_LEAGUE_PLAYERS.toLocaleString("en-US")}.`);

/** League = one competition setup under a Universe. Championship and Exhibition are automatic, not counts. */
/**
 * New-League input (Engine v4): only user choices + diversity. Constant/Variable initialization is
 * NOT an input — the server derives the multi-scale-v1 profile from stored Practice profiles.
 * Unknown keys (e.g. legacy range fields or a client "profile") are stripped, never trusted.
 */
export const leagueSetupSchema = z.object({
  name,
  initialDiversityPasses: z.number().int("Diversity passes must be a whole number.").min(0).max(MAX_DIVERSITY_PASSES),
  universeId: z.string().uuid(),
  players: leaguePlayers,
  practiceTournaments: count,
  ballHopperIds: z.array(z.string().uuid()).min(1, "Choose at least one BallHopper.").max(100)
    .refine((a) => new Set(a).size === a.length, "Each BallHopper may be chosen once."),
});
export type LeagueSetup = z.infer<typeof leagueSetupSchema>;
export const progression = (practiceTournaments: number) =>
  `${practiceTournaments.toLocaleString()} Practice Tournament${practiceTournaments === 1 ? "" : "s"} → Championship → Exhibition`;
