import { generateInstruction, type FeltShape } from "../racket/felt";
import { stream, type Rng } from "./random";
import { MUTATION_ARRAYS, assertPlayer, positionKind, structuralCount, uniformFelt, type BirthSpec, type Player } from "./player";
import { bandAt } from "./initialization";
import { normalizeIntegerWeights, redistributePair, triggers } from "./weights";

/**
 * Reproduction + mutation (pure). `key` is an explicit deterministic key from the future caller
 * (e.g. derived from League seed + tournament/match identity); same key => same child.
 *
 * LOCKED ORDER (part of ENGINE_VERSION): inheritance -> main SWAP / REPLACE / DNA REDISTRIBUTE
 * using the INHERITED Mutation arrays -> self-redistribution of each Mutation array.
 * Rationale: the tendencies the child actually expresses this generation are the inherited ones;
 * self-mutation only changes the tendencies the child carries forward to its own offspring.
 *
 * Inherited max-weights can never total 0 for valid parents (each parent already totals N>0),
 * so `normalizeIntegerWeights` throwing on an all-zero array is a corruption tripwire only;
 * it does not change output for valid Players and so does not bump ENGINE_VERSION.
 *
 *  1. Inheritance, per structural position i: higher DNA[i] wins (tie: stream `inherit/dna`);
 *     child copies that parent's Racket element AND DNA[i]. Multi-line dependencies inherit
 *     independently (broken combinations are by design). DNA -> Hamilton-normalized to N.
 *  2. Each Mutation array independently: higher parental weight per position (tie: stream
 *     `inherit/mutation/<array>`), Hamilton-normalized to N.
 *  3. Main passes, triggers from the child's PRE-pass snapshot of that array, ascending:
 *     Racket SWAP (compatible group only), Racket REPLACE (same-type generator; v1 League ranges, v2 destination band),
 *     DNA REDISTRIBUTE (with a uniformly random OTHER DNA position).
 *  4. Self-mutation of each Mutation array (separate streams): triggers from that array's own
 *     pre-self-mutation snapshot, ascending; REDISTRIBUTE with a random OTHER position.
 */
const otherIndex = (n: number, self: number, rng: Rng) => { const j = rng.uniformInt(n - 1); return j >= self ? j + 1 : j; };

/**
 * tai-reproduction-v2 (current, Engine v4): identical to v1 except Constant/Variable REPLACE samples
 * the DESTINATION position's stored multi-scale band (birth.initialization). Instructions, SWAP,
 * inheritance, DNA/self redistribution and every stream path are unchanged.
 * tai-reproduction-v1 (historical, Engine v1-v3): REPLACE samples the League's global ranges.
 */
export const REPRODUCTION_VERSION = "tai-reproduction-v2";
export const REPRODUCTION_VERSION_V1 = "tai-reproduction-v1";
export type ReproductionVersion = typeof REPRODUCTION_VERSION | typeof REPRODUCTION_VERSION_V1;
function replaceBands(birth: BirthSpec, version: ReproductionVersion | undefined) {
  if (version === REPRODUCTION_VERSION) { if (!birth.initialization) throw new Error("tai-reproduction-v2 requires a multi-scale initialization profile."); return birth.initialization; }
  if (birth.initialization) throw new Error("Multi-scale initialization requires tai-reproduction-v2.");
  return null;
}
const at = <T>(a: readonly T[], i: number): T => { const v = a[i]; if (v === undefined) throw new Error("Missing structural position."); return v; };

function inheritMax(a: readonly number[], b: readonly number[], rng: Rng, positionRng?: (i: number) => Rng): { values: number[]; fromA: boolean[] } {
  const values: number[] = [], fromA: boolean[] = [];
  for (let i = 0; i < a.length; i++) {
    const useA = at(a, i) > at(b, i) ? true : at(a, i) < at(b, i) ? false : (positionRng?.(i) ?? rng).uniformInt(2) === 0;
    fromA.push(useA); values.push(useA ? at(a, i) : at(b, i));
  }
  return { values, fromA };
}

function getElement(p: Player, shape: FeltShape, i: number) {
  const k = positionKind(shape, i);
  return k.kind === "instruction" ? { ...at(p.racket.instructions, k.offset) } : k.kind === "constant" ? at(p.racket.constants, k.offset) : at(p.racket.variables, k.offset);
}
function setElement(p: Player, shape: FeltShape, i: number, v: unknown) {
  const k = positionKind(shape, i);
  if (k.kind === "instruction") p.racket.instructions[k.offset] = v as Player["racket"]["instructions"][number];
  else if (k.kind === "constant") p.racket.constants[k.offset] = v as number;
  else p.racket.variables[k.offset] = v as number;
}

export function inherit(a: Player, b: Player, shape: FeltShape, key: string, version?: ReproductionVersion): Player {
  const n = structuralCount(shape);
  const dna = inheritMax(a.dna, b.dna, stream(key, "inherit/dna"), version ? i => stream(key, `inherit/dna/position/${i}`) : undefined);
  const child: Player = { racket: { instructions: [], constants: [], variables: [] }, dna: normalizeIntegerWeights(dna.values, n), mutation: { racketSwap: [], racketReplace: [], dnaRedistribute: [] } };
  for (let i = 0; i < n; i++) setElement(child, shape, i, getElement(dna.fromA[i] ? a : b, shape, i));
  for (const m of MUTATION_ARRAYS) child.mutation[m] = normalizeIntegerWeights(inheritMax(a.mutation[m], b.mutation[m], stream(key, `inherit/mutation/${m}`), version ? i => stream(key, `inherit/mutation/${m}/position/${i}`) : undefined).values, n);
  return child;
}

export function mutate(child: Player, shape: FeltShape, birth: BirthSpec, key: string, version?: ReproductionVersion): Player {
  const p: Player = structuredClone(child), n = structuralCount(shape);
  // 1) Racket SWAP
  { const rng = stream(key, "mutate/racketSwap");
    for (const i of triggers([...p.mutation.racketSwap], rng)) {
      const k = positionKind(shape, i); if (k.groupSize < 2) continue;
      const action = version ? stream(key, `mutate/racketSwap/position/${i}`) : rng;
      const j = k.groupStart + otherIndex(k.groupSize, k.offset, action);
      const ei = getElement(p, shape, i), ej = getElement(p, shape, j); setElement(p, shape, i, ej); setElement(p, shape, j, ei);
    } }
  // 2) Racket REPLACE
  { const rng = stream(key, "mutate/racketReplace"), init = replaceBands(birth, version);
    for (const i of triggers([...p.mutation.racketReplace], rng)) {
      const k = positionKind(shape, i), action = version ? stream(key, `mutate/racketReplace/position/${i}`) : rng;
      setElement(p, shape, i, k.kind === "instruction" ? generateInstruction(shape, action)
        : init ? ((b) => uniformFelt(b.min, b.max, action))(bandAt(k.kind === "constant" ? init.constants : init.variables, k.offset))
        : k.kind === "constant" ? uniformFelt(birth.constantMin, birth.constantMax, action) : uniformFelt(birth.variableMin, birth.variableMax, action));
    } }
  // 3) DNA REDISTRIBUTE
  { const rng = stream(key, "mutate/dnaRedistribute");
    if (n > 1) for (const i of triggers([...p.mutation.dnaRedistribute], rng)) {
      const action = version ? stream(key, `mutate/dnaRedistribute/position/${i}`) : rng;
      const j = otherIndex(n, i, action); [p.dna[i], p.dna[j]] = redistributePair(at(p.dna, i), at(p.dna, j), action);
    } }
  // 4) Mutation arrays self-redistribute (separate streams, own snapshots)
  for (const m of MUTATION_ARRAYS) {
    const rng = stream(key, `self/${m}`), w = p.mutation[m];
    if (n > 1) for (const i of triggers([...w], rng)) { const action = version ? stream(key, `self/${m}/position/${i}`) : rng; const j = otherIndex(n, i, action); [w[i], w[j]] = redistributePair(at(w, i), at(w, j), action); }
  }
  return assertPlayer(p, shape);
}

export function reproducePlayer(a: Player, b: Player, shape: FeltShape, birth: BirthSpec, key: string, version?: ReproductionVersion): Player {
  assertPlayer(a, shape); assertPlayer(b, shape);
  return mutate(assertPlayer(inherit(a, b, shape, key, version), shape), shape, birth, key, version);
}
