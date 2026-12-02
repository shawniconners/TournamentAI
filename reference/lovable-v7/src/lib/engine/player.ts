import { feltNum, generateInstruction, isFeltNum, isValidInstruction, type FeltRacket, type FeltShape } from "../racket/felt";
import { stream, type Rng } from "./random";
import { bandIndex, type InitializationProfile } from "./initialization";
import { applyDiversityPasses, neutralWeights, validateWeights } from "./weights";

/**
 * Player = Racket + DNA + three Mutation arrays. Pure.
 * Structural positions (N = L + C + V), fixed mapping:
 *   [0, L) Felt instructions · [L, L+C) Constants · [L+C, N) Variable starting values.
 * DNA and each Mutation array: N nonnegative integers totaling exactly N.
 */
export const MUTATION_ARRAYS = ["racketSwap", "racketReplace", "dnaRedistribute"] as const;
export type MutationArray = (typeof MUTATION_ARRAYS)[number];
export interface Player { racket: FeltRacket; dna: number[]; mutation: Record<MutationArray, number[]> }
/**
 * Birth specification. Historical (gen0-v1, Engine v1-v3): one global [min,max] per kind.
 * gen0-v2 (Engine v4): `initialization` (multi-scale-v1) is present and is the ONLY range source;
 * the legacy min/max then hold the compatibility envelope ±workingCeiling and are never sampled.
 * The key is omitted (never undefined) for historical specs so their canonical hashes are unchanged.
 */
export interface BirthSpec { constantMin: number; constantMax: number; variableMin: number; variableMax: number; diversityPasses: number; initialization?: InitializationProfile }
export type PositionKind = "instruction" | "constant" | "variable";

export const structuralCount = (s: FeltShape) => s.codeLines + s.constants + s.variables;
export function positionKind(s: FeltShape, i: number): { kind: PositionKind; offset: number; groupStart: number; groupSize: number } {
  if (i < s.codeLines) return { kind: "instruction", offset: i, groupStart: 0, groupSize: s.codeLines };
  if (i < s.codeLines + s.constants) return { kind: "constant", offset: i - s.codeLines, groupStart: s.codeLines, groupSize: s.constants };
  return { kind: "variable", offset: i - s.codeLines - s.constants, groupStart: s.codeLines + s.constants, groupSize: s.variables };
}

/** Uniform value in [feltNum(min), feltNum(max)], returned as a normalized float32. */
export function uniformFelt(min: number, max: number, rng: Rng): number {
  const lo = feltNum(min), hi = feltNum(max);
  if (lo > hi) throw new Error("Range minimum must be ≤ maximum.");
  const x = lo + rng.unit53() * (hi - lo);
  return feltNum(Math.min(hi, Math.max(lo, x)));
}

/** Stable stream paths for an initial Player; each purpose is independent. */
export const initialPath = (playerIndex: number, purpose: string) => `initial/player/${playerIndex}/${purpose}`;

export function createInitialPlayer(shape: FeltShape, birth: BirthSpec, leagueSeed: string, playerIndex: number): Player {
  if (!Number.isInteger(playerIndex) || playerIndex < 0) throw new Error("playerIndex must be a nonnegative integer.");
  const r = (purpose: string) => stream(leagueSeed, initialPath(playerIndex, purpose));
  const ri = r("instructions"), rc = r("constants"), rv = r("variables"), n = structuralCount(shape);
  // gen0-v2: same streams and draw order; each position draws from its own stored band.
  const init = birth.initialization, cb = init ? bandIndex(init.constants, shape.constants) : null, vb = init ? bandIndex(init.variables, shape.variables) : null;
  const p: Player = {
    racket: {
      instructions: Array.from({ length: shape.codeLines }, () => generateInstruction(shape, ri)),
      constants: cb ? cb.map((b) => uniformFelt(b.min, b.max, rc)) : Array.from({ length: shape.constants }, () => uniformFelt(birth.constantMin, birth.constantMax, rc)),
      variables: vb ? vb.map((b) => uniformFelt(b.min, b.max, rv)) : Array.from({ length: shape.variables }, () => uniformFelt(birth.variableMin, birth.variableMax, rv)),
    },
    dna: applyDiversityPasses(neutralWeights(n), birth.diversityPasses, r("diversity/dna")),
    mutation: {
      racketSwap: applyDiversityPasses(neutralWeights(n), birth.diversityPasses, r("diversity/mutation/racketSwap")),
      racketReplace: applyDiversityPasses(neutralWeights(n), birth.diversityPasses, r("diversity/mutation/racketReplace")),
      dnaRedistribute: applyDiversityPasses(neutralWeights(n), birth.diversityPasses, r("diversity/mutation/dnaRedistribute")),
    },
  };
  assertPlayer(p, shape);
  return p;
}

export function validatePlayer(p: unknown, shape: FeltShape): string[] {
  const errs: string[] = [], n = structuralCount(shape);
  const pl = p as Partial<Player> | null;
  const r = pl?.racket;
  if (!r || !Array.isArray(r.instructions) || !Array.isArray(r.constants) || !Array.isArray(r.variables)) return ["Player has no valid Racket."];
  if (r.instructions.length !== shape.codeLines) errs.push(`Racket must have ${shape.codeLines} instructions.`);
  if (r.constants.length !== shape.constants) errs.push(`Racket must have ${shape.constants} Constants.`);
  if (r.variables.length !== shape.variables) errs.push(`Racket must have ${shape.variables} Variable starts.`);
  if (r.instructions.some((i) => !isValidInstruction(i, shape))) errs.push("Racket has an invalid Felt instruction.");
  if (r.constants.some((x) => !isFeltNum(x))) errs.push("Constants must be normalized Felt float32 numbers.");
  if (r.variables.some((x) => !isFeltNum(x))) errs.push("Variable starts must be normalized Felt float32 numbers.");
  const d = validateWeights(pl?.dna, n, "DNA"); if (d) errs.push(d);
  for (const m of MUTATION_ARRAYS) { const e = validateWeights(pl?.mutation?.[m], n, `Mutation.${m}`); if (e) errs.push(e); }
  return errs;
}
export function assertPlayer(p: Player, shape: FeltShape): Player {
  const e = validatePlayer(p, shape);
  if (e.length) throw new Error(`Invalid Player: ${e.join(" ")}`);
  return p;
}
