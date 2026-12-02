/**
 * Felt v1 — the Racket language. Pure; reusable by the Engine in a Worker/server.
 *
 * Program = L instructions executed in order (no loops/branches/jumps/functions/indirection).
 * Each instruction: Variable[dst] = OP(srcA, srcB); writes take effect immediately.
 * OPS (index order is part of the contract): ADD SUB MUL DIV MIN MAX LT EQ.
 * Source address (flat integer, uniform over ALL individual addresses):
 *   [0, 99)            visible Ball values B00..B98
 *   [99, 99+C)         Constants
 *   [99+C, 99+C+V)     Variables (current value)
 *   99+C+V             PreviousShot (Engine input, 0 on the first shot)
 * There is NO Shot register / start value / structural slot / DNA / Mutation position.
 *
 * Numeric contract (feltNum): float32 semantics via Math.fround after every operation and
 * at every boundary (Ball inputs, PreviousShot, Constants, Variable starts, results):
 *   NaN -> +0; ±Infinity / float32 overflow -> ±FLOAT32_MAX; subnormal/underflow -> +0; -0 -> +0.
 *   DIV by zero -> +0. LT / EQ -> exactly 1 or 0.
 * Final Shot = ordered JS-number sum of all final Variables (index order) / V, then feltNum.
 * (Using a double accumulator over ~V float32 values avoids artificial float32 overflow.)
 */
export const FELT_LANGUAGE_ID = "felt-v1" as const;
export const FIRST_PREVIOUS_SHOT = 0;
export const BALL_VISIBLE = 99;
export const FLOAT32_MAX = 3.4028234663852886e38;
export const FLOAT32_MIN_NORMAL = 1.1754943508222875e-38;
export const OPS = ["ADD", "SUB", "MUL", "DIV", "MIN", "MAX", "LT", "EQ"] as const;
export type FeltOp = (typeof OPS)[number];
/** op = index into OPS; dst = Variable index; a/b = flat source addresses. */
export interface FeltInstruction { op: number; dst: number; a: number; b: number }
export interface FeltShape { codeLines: number; constants: number; variables: number }
export interface FeltRacket { instructions: FeltInstruction[]; constants: number[]; variables: number[] }

export function feltNum(x: number): number {
  if (Number.isNaN(x)) return 0;
  const f = Math.fround(x);
  if (f === Infinity || f >= FLOAT32_MAX) return FLOAT32_MAX;
  if (f === -Infinity || f <= -FLOAT32_MAX) return -FLOAT32_MAX;
  if (Math.abs(f) < FLOAT32_MIN_NORMAL) return 0; // subnormal, underflow and -0 -> +0
  return f;
}
export const isFeltNum = (x: unknown): x is number => typeof x === "number" && Object.is(feltNum(x), x);

export function applyOp(op: number, x: number, y: number): number {
  switch (op) {
    case 0: return feltNum(x + y);
    case 1: return feltNum(x - y);
    case 2: return feltNum(x * y);
    case 3: return y === 0 ? 0 : feltNum(x / y);
    case 4: return feltNum(Math.min(x, y));
    case 5: return feltNum(Math.max(x, y));
    case 6: return x < y ? 1 : 0;
    case 7: return x === y ? 1 : 0;
    default: throw new Error(`Unknown Felt op ${op}.`);
  }
}

export const sourceCount = (s: FeltShape) => BALL_VISIBLE + s.constants + s.variables + 1;
export const previousShotAddress = (s: FeltShape) => BALL_VISIBLE + s.constants + s.variables;

/** Uniform valid instruction: dst over Variables, op over the 8 OPS, each source over all addresses. */
export function generateInstruction(s: FeltShape, rng: { uniformInt(n: number): number }): FeltInstruction {
  const dst = rng.uniformInt(s.variables), op = rng.uniformInt(OPS.length);
  const a = rng.uniformInt(sourceCount(s)), b = rng.uniformInt(sourceCount(s));
  return { op, dst, a, b };
}
export function isValidInstruction(i: unknown, s: FeltShape): i is FeltInstruction {
  if (!i || typeof i !== "object") return false;
  const { op, dst, a, b } = i as Record<string, unknown>;
  const int = (v: unknown, n: number) => Number.isInteger(v) && (v as number) >= 0 && (v as number) < n;
  return int(op, OPS.length) && int(dst, s.variables) && int(a, sourceCount(s)) && int(b, sourceCount(s));
}

function assertRacket(r: FeltRacket, s: FeltShape) {
  if (r.instructions.length !== s.codeLines || r.constants.length !== s.constants || r.variables.length !== s.variables)
    throw new Error("Racket shape does not match the Universe.");
  r.instructions.forEach((ins, k) => { if (!isValidInstruction(ins, s)) throw new Error(`Instruction ${k} is invalid for this Universe.`); });
}

/** Fresh-point convenience API; Player birth/Felt semantics are unchanged. */
export function executeFelt(racket: FeltRacket, shape: FeltShape, visibleBall: readonly number[], previousShot: number = FIRST_PREVIOUS_SHOT) {
  return executeFeltShot(racket, shape, visibleBall.map(feltNum), feltNum(previousShot), racket.variables.map(feltNum));
}

/** One shot with caller-owned point state. Never mutates heritable starts or the supplied state. */
export function executeFeltShot(racket: FeltRacket, shape: FeltShape, visibleBall: readonly number[], previousShot: number, currentVariables: readonly number[]) {
  if (visibleBall.length !== BALL_VISIBLE) throw new Error(`A Ball has exactly ${BALL_VISIBLE} visible values, got ${visibleBall.length}.`);
  assertRacket(racket, shape);
  if (currentVariables.length !== shape.variables || currentVariables.some((v) => !Number.isFinite(v))) throw new Error("Invalid point Variable state.");
  if (visibleBall.some((v) => !Number.isFinite(v)) || !Number.isFinite(previousShot) || racket.constants.some((v) => !Number.isFinite(v)) || racket.variables.some((v) => !Number.isFinite(v))) throw new Error("Felt inputs must be finite.");
  const ball = visibleBall.map(feltNum), consts = racket.constants.map(feltNum), vars = currentVariables.map(feltNum);
  const prev = feltNum(previousShot), cBase = BALL_VISIBLE, vBase = BALL_VISIBLE + shape.constants, pAddr = previousShotAddress(shape);
  const read = (addr: number) => addr < cBase ? ball[addr] ?? 0 : addr < vBase ? consts[addr - cBase] ?? 0 : addr < pAddr ? vars[addr - vBase] ?? 0 : prev;
  for (const ins of racket.instructions) vars[ins.dst] = applyOp(ins.op, read(ins.a), read(ins.b));
  return { variables: vars, shot: finalShot(vars, shape.variables) };
}

export function finalShot(variables: readonly number[], expectedCount: number): number {
  if (!Number.isInteger(expectedCount) || expectedCount < 1) throw new Error("expectedCount must be a positive integer.");
  if (variables.length !== expectedCount) throw new Error(`Expected ${expectedCount} Variables, got ${variables.length}.`);
  let sum = 0;
  for (let i = 0; i < variables.length; i++) {
    const v = variables[i];
    if (v === undefined) throw new Error(`Variable ${i} is missing.`);
    if (!Number.isFinite(v)) throw new Error(`Variable ${i} is not finite.`);
    sum += v; // fixed index order => deterministic
  }
  return feltNum(sum / expectedCount);
}

/**
 * Initial Diversity pass (League count, 0..MAX). Applied independently to DNA and each of the
 * three Mutation arrays of every new Player, from the neutral [1..1] start: Fisher-Yates shuffle
 * all N positions, pair consecutive shuffled positions, REDISTRIBUTE each pair. With odd N the
 * final shuffled position sits out that pass; fresh shuffles each pass make this fair.
 */
export const MAX_DIVERSITY_PASSES = 100_000;
