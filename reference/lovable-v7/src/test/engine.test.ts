import { describe, expect, it } from "vitest";
import { cyrb128, newLeagueSeed, Rng, stream, RANDOM_VERSION } from "@/lib/engine/random";
import { ENGINE_VERSION } from "@/lib/engine/version";
import { applyDiversityPasses, neutralWeights, normalizeIntegerWeights, redistributePair, triggers, validateWeights } from "@/lib/engine/weights";
import { createInitialPlayer, validatePlayer, structuralCount, positionKind, type Player } from "@/lib/engine/player";
import { inherit, mutate, reproducePlayer } from "@/lib/engine/reproduction";
import { applyOp, executeFelt, feltNum, finalShot, FLOAT32_MAX, generateInstruction, OPS, sourceCount, previousShotAddress, type FeltShape } from "@/lib/racket/felt";
import { leagueSetupSchema } from "@/lib/universe/spec";

const SEED = "0123456789abcdef0123456789abcdef";
const DEF: FeltShape = { codeLines: 1000, constants: 100, variables: 100 };
const birth = { constantMin: -1, constantMax: 1, variableMin: -0.5, variableMax: 2.5, diversityPasses: 2 };
const sum = (a: number[]) => a.reduce((x, y) => x + y, 0);
const fixedRng = (vals: number[]) => { let k = 0; return { uniformInt: (n: number) => vals[k++]! % n } as unknown as Rng; };

describe("PRNG", () => {
  it("has frozen version and deterministic vectors", () => {
    expect(RANDOM_VERSION).toBe("cyrb128-xoshiro128ss-v1"); expect(ENGINE_VERSION).toBe("tai-engine-v7");
    const r = stream("00000000000000000000000000000000", "test/vector");
    expect([r.next(), r.next(), r.next(), r.next()]).toEqual([4069375948, 900803801, 969337866, 3535916229]);
    expect(cyrb128("a")).toEqual(cyrb128("a"));
  });
  it("separates streams by path; extra draws on one path don't perturb another", () => {
    const a1 = stream(SEED, "x"), b1 = stream(SEED, "y");
    const a2 = stream(SEED, "x"); a2.next(); a2.next();
    const b2 = stream(SEED, "y");
    expect(b1.next()).toBe(b2.next());
    expect(a1.next()).not.toBe(stream(SEED, "y").next());
  });
  it("uniformInt is bounded and roughly uniform; rejects bad bounds", () => {
    const r = stream(SEED, "u"), c = [0, 0, 0];
    for (let i = 0; i < 30000; i++) c[r.uniformInt(3)]!++;
    c.forEach((x) => expect(Math.abs(x - 10000)).toBeLessThan(500));
    expect(() => r.uniformInt(0)).toThrow(); expect(r.uniformInt(1)).toBe(0);
    for (let i = 0; i < 100; i++) { const u = r.unit53(); expect(u >= 0 && u < 1).toBe(true); }
  });
  it("League seed is 128-bit lowercase hex", () => {
    expect(newLeagueSeed()).toMatch(/^[0-9a-f]{32}$/);
    expect(newLeagueSeed(new Uint8Array(16).fill(255))).toBe("f".repeat(32));
  });
});

describe("Felt float32 numeric contract", () => {
  it("normalizes edge cases", () => {
    expect(Object.is(feltNum(-0), 0)).toBe(true);
    expect(feltNum(NaN)).toBe(0);
    expect(feltNum(Infinity)).toBe(FLOAT32_MAX); expect(feltNum(-Infinity)).toBe(-FLOAT32_MAX);
    expect(feltNum(1e39)).toBe(FLOAT32_MAX); expect(feltNum(-1e39)).toBe(-FLOAT32_MAX);
    expect(feltNum(1e-40)).toBe(0); expect(Object.is(feltNum(-1e-40), 0)).toBe(true);
    expect(feltNum(0.1)).toBe(Math.fround(0.1));
  });
  it("all operators", () => {
    expect(OPS).toEqual(["ADD", "SUB", "MUL", "DIV", "MIN", "MAX", "LT", "EQ"]);
    expect(applyOp(0, 2, 3)).toBe(5); expect(applyOp(1, 2, 3)).toBe(-1); expect(applyOp(2, 2, 3)).toBe(6);
    expect(applyOp(3, 3, 2)).toBe(1.5); expect(applyOp(3, 3, 0)).toBe(0); expect(applyOp(3, 0, 0)).toBe(0);
    expect(applyOp(4, 2, 3)).toBe(2); expect(applyOp(5, 2, 3)).toBe(3);
    expect(applyOp(6, 2, 3)).toBe(1); expect(applyOp(6, 3, 3)).toBe(0);
    expect(applyOp(7, 3, 3)).toBe(1); expect(applyOp(7, 3, 2)).toBe(0);
    expect(applyOp(2, FLOAT32_MAX, 2)).toBe(FLOAT32_MAX);
    expect(Object.is(applyOp(1, 1, 1), 0)).toBe(true);
  });
});

describe("Felt execution", () => {
  const s: FeltShape = { codeLines: 3, constants: 2, variables: 2 };
  const ball = Array.from({ length: 99 }, (_, i) => i);
  const C0 = 99, V0 = 101, PREV = previousShotAddress(s);
  it("resolves sources, writes immediately, uses PreviousShot, mean Shot", () => {
    const racket = { constants: [10, 0.5], variables: [1, 2], instructions: [
      { op: 0, dst: 0, a: 5, b: C0 },        // V0 = B05 + C0 = 15
      { op: 2, dst: 1, a: V0, b: C0 + 1 },   // V1 = V0(15, immediate) * 0.5 = 7.5
      { op: 0, dst: 0, a: V0, b: PREV },     // V0 = 15 + prev(4) = 19
    ] };
    const out = executeFelt(racket, s, ball, 4);
    expect(out.variables).toEqual([19, 7.5]);
    expect(out.shot).toBe(13.25);
    expect(sourceCount(s)).toBe(99 + 2 + 2 + 1);
  });
  it("validates Ball length and shape", () => {
    const racket = { constants: [0, 0], variables: [0, 0], instructions: [{ op: 0, dst: 0, a: 0, b: 0 }, { op: 0, dst: 0, a: 0, b: 0 }, { op: 0, dst: 0, a: 0, b: 0 }] };
    expect(() => executeFelt(racket, s, ball.slice(1))).toThrow(/99/);
    expect(() => executeFelt({ ...racket, variables: [0] }, s, ball)).toThrow(/shape/);
    expect(() => executeFelt({ ...racket, instructions: [{ op: 8, dst: 0, a: 0, b: 0 }, ...racket.instructions.slice(1)] }, s, ball)).toThrow(/invalid/);
  });
  it("normalizes Ball inputs and PreviousShot", () => {
    const racket = { constants: [0, 0], variables: [0, 0], instructions: [{ op: 0, dst: 0, a: 0, b: PREV }, { op: 0, dst: 1, a: 1, b: 1 }, { op: 4, dst: 1, a: V0 + 1, b: V0 + 1 }] };
    const b = [NaN, Infinity, ...ball.slice(2)];
    const out = executeFelt(racket, s, b, -0);
    expect(out.variables).toEqual([0, FLOAT32_MAX]);
  });
  it("final Shot uses double accumulator then float32", () => {
    expect(finalShot([FLOAT32_MAX, FLOAT32_MAX], 2)).toBe(FLOAT32_MAX);
    expect(finalShot([0.1, 0.2], 2)).toBe(Math.fround(0.15000000000000002));
    expect(finalShot([1, 2, 3, 6], 4)).toBe(3);
  });
  it("instruction generation samples sources uniformly over individual addresses", () => {
    const r = stream(SEED, "gen"), sh: FeltShape = { codeLines: 1, constants: 1, variables: 1 };
    let prev = 0; const N = 20000;
    for (let i = 0; i < N; i++) { const ins = generateInstruction(sh, r); if (ins.a === previousShotAddress(sh)) prev++; expect(ins.dst).toBe(0); }
    expect(prev / N).toBeGreaterThan(0.005); expect(prev / N).toBeLessThan(0.0145); // ≈1/102, not 1/4
  });
});

describe("weights", () => {
  it("REDISTRIBUTE conserves exactly and covers 0..T", () => {
    const r = stream(SEED, "rd"), seen = new Set<number>();
    for (let i = 0; i < 500; i++) { const [x, y] = redistributePair(2, 1, r); expect(x + y).toBe(3); expect(x >= 0 && y >= 0).toBe(true); seen.add(x); }
    expect([...seen].sort()).toEqual([0, 1, 2, 3]);
  });
  it("diversity passes: 0 = neutral, totals preserved, deterministic, odd N sit-out", () => {
    expect(applyDiversityPasses(neutralWeights(7), 0, stream(SEED, "d"))).toEqual(neutralWeights(7));
    const a = applyDiversityPasses(neutralWeights(7), 5, stream(SEED, "d")), b = applyDiversityPasses(neutralWeights(7), 5, stream(SEED, "d"));
    expect(a).toEqual(b); expect(sum(a)).toBe(7); expect(validateWeights(a, 7, "x")).toBeNull();
    // odd N=3, one pass: shuffle [0,1,2] fixed to identity -> pair (0,1), position 2 sits out
    const w = applyDiversityPasses([1, 1, 1], 1, fixedRng([2, 1, 0]));
    expect(w[2]).toBe(1); expect(w[0]! + w[1]!).toBe(2);
  });
  it("Hamilton normalization is exact with index tie-break", () => {
    expect(normalizeIntegerWeights([1, 1, 1], 4)).toEqual([2, 1, 1]);
    expect(normalizeIntegerWeights([2, 2, 2, 0])).toEqual([2, 1, 1, 0]);
    const r = normalizeIntegerWeights([5, 0, 3, 9, 1], 5); expect(sum(r)).toBe(5); expect(r.every(Number.isInteger)).toBe(true);
  });
  it("normalizeIntegerWeights rejects corruption instead of silently resetting to neutral", () => {
    // all-zero is never a valid Player weight array (a valid one totals N>0): it must fail loudly
    expect(() => normalizeIntegerWeights([0, 0])).toThrow(/totals 0/);
    expect(() => normalizeIntegerWeights([0, 0, 0], 3)).toThrow(/totals 0/);
    expect(() => normalizeIntegerWeights([], 3)).toThrow(/empty/);
    expect(() => normalizeIntegerWeights([1, -1])).toThrow(/weight\[1\] must be a nonnegative integer/);
    expect(() => normalizeIntegerWeights([1, 0.5])).toThrow(/nonnegative integer/);
    expect(() => normalizeIntegerWeights([1, Number.NaN])).toThrow(/nonnegative integer/);
    expect(() => normalizeIntegerWeights([1, Number.POSITIVE_INFINITY])).toThrow(/nonnegative integer/);
    expect(() => normalizeIntegerWeights([1, 1], 1.5)).toThrow(/target must be a nonnegative integer/);
    expect(() => normalizeIntegerWeights([1, 1], -1)).toThrow(/target must be a nonnegative integer/);
    // valid positive-sum arrays still normalize normally; empty is only legal for target 0
    expect(normalizeIntegerWeights([0, 0, 3])).toEqual([0, 0, 3]);
    expect(normalizeIntegerWeights([])).toEqual([]);
  });
  it("triggers: 0 never, N always, ascending", () => {
    const r = stream(SEED, "t");
    for (let k = 0; k < 50; k++) expect(triggers([0, 4, 0, 0], r)).toEqual([1]);
    expect(triggers([2, 0, 2, 0], stream(SEED, "t2")).every((x, i, a) => i === 0 || a[i - 1]! < x)).toBe(true);
  });
});

describe("initial Player", () => {
  const p = createInitialPlayer(DEF, birth, SEED, 0);
  it("default sizes 1000/100/100 and four 1200-weight arrays", () => {
    expect(structuralCount(DEF)).toBe(1200);
    expect(p.racket.instructions).toHaveLength(1000); expect(p.racket.constants).toHaveLength(100); expect(p.racket.variables).toHaveLength(100);
    for (const w of [p.dna, p.mutation.racketSwap, p.mutation.racketReplace, p.mutation.dnaRedistribute]) {
      expect(w).toHaveLength(1200); expect(w.every((x) => Number.isInteger(x) && x >= 0)).toBe(true); expect(sum(w)).toBe(1200);
    }
    expect(validatePlayer(p, DEF)).toEqual([]);
    expect(p.racket.constants.every((x) => x >= Math.fround(-1) && x <= 1 && Math.fround(x) === x)).toBe(true);
    expect(p.racket.variables.every((x) => x >= -0.5 && x <= 2.5)).toBe(true);
  });
  it("reproducible per seed + index; index/seed change it", () => {
    expect(JSON.stringify(createInitialPlayer(DEF, birth, SEED, 0))).toBe(JSON.stringify(p));
    expect(createInitialPlayer(DEF, birth, SEED, 1)).not.toEqual(p);
    expect(createInitialPlayer(DEF, birth, "f".repeat(32), 0)).not.toEqual(p);
  });
  it("arrays use independent streams; 0 passes = neutral", () => {
    expect(p.dna).not.toEqual(p.mutation.racketSwap);
    const q = createInitialPlayer(DEF, { ...birth, diversityPasses: 0 }, SEED, 0);
    expect(q.dna).toEqual(neutralWeights(1200)); expect(q.mutation.dnaRedistribute).toEqual(neutralWeights(1200));
    expect(q.racket).toEqual(p.racket); // changing passes doesn't perturb Racket streams
  });
  it("validatePlayer rejects bad shapes, totals and non-float32", () => {
    const bad = (f: (x: Player) => void) => { const c = structuredClone(p); f(c); return validatePlayer(c, DEF).length > 0; };
    expect(bad((c) => c.dna.pop())).toBe(true);
    expect(bad((c) => { c.dna[0]!++; })).toBe(true);
    expect(bad((c) => { c.mutation.racketSwap[0] = -1; c.mutation.racketSwap[1]! += 2; })).toBe(true);
    expect(bad((c) => { c.racket.constants[0] = 0.1; })).toBe(true);
    expect(bad((c) => { c.racket.variables[0] = -0; })).toBe(true);
    expect(bad((c) => { c.racket.instructions[0] = { op: 0, dst: 100, a: 0, b: 0 }; })).toBe(true);
    expect(validatePlayer(p, { ...DEF, variables: 99 }).length).toBeGreaterThan(0);
  });
  it("odd structural count works", () => {
    const s = { codeLines: 3, constants: 1, variables: 1 };
    const q = createInitialPlayer(s, { ...birth, diversityPasses: 3 }, SEED, 2);
    expect(validatePlayer(q, s)).toEqual([]);
  });
});

describe("reproduction & mutation", () => {
  const s: FeltShape = { codeLines: 4, constants: 2, variables: 2 }, N = 8;
  const base = (seed: string) => createInitialPlayer(s, { ...birth, diversityPasses: 0 }, seed, 0);
  it("higher DNA wins per position and copies that parent's element + weight; ties random", () => {
    const A = base("a".repeat(32)), B = base("b".repeat(32));
    A.dna = [8, 0, 0, 0, 0, 0, 0, 0]; B.dna = [0, 1, 1, 1, 1, 1, 1, 2];
    const c = inherit(A, B, s, "k");
    expect(c.racket.instructions[0]).toEqual(A.racket.instructions[0]);
    expect(c.racket.instructions.slice(1)).toEqual(B.racket.instructions.slice(1));
    expect(c.racket.variables[1]).toBe(B.racket.variables[1]);
    expect(sum(c.dna)).toBe(N); // inherited [8,1,1,1,1,1,1,2] normalized
    expect(c.dna).toEqual(normalizeIntegerWeights([8, 1, 1, 1, 1, 1, 1, 2], N));
    // independent multi-line inheritance: mixed parents across lines
    const T = base("c".repeat(32)); const U = base("d".repeat(32));
    const picks = new Set<string>();
    for (let k = 0; k < 20; k++) { const ch = inherit(T, U, s, `tie${k}`); picks.add(ch.racket.instructions.map((x, i) => (JSON.stringify(x) === JSON.stringify(T.racket.instructions[i]) ? "T" : "U")).join("")); }
    expect(picks.size).toBeGreaterThan(2);
  });
  it("mutation arrays inherit max independently and normalize", () => {
    const A = base("a".repeat(32)), B = base("b".repeat(32));
    A.mutation.racketSwap = [8, 0, 0, 0, 0, 0, 0, 0]; B.mutation.racketSwap = [0, 0, 0, 0, 0, 0, 0, 8];
    const c = inherit(A, B, s, "k");
    expect(c.mutation.racketSwap).toEqual([4, 0, 0, 0, 0, 0, 0, 4]);
    expect(c.mutation.racketReplace).toEqual(neutralWeights(N));
  });
  it("same key => same child; different key can differ; totals exact", () => {
    const A = createInitialPlayer(s, birth, "a".repeat(32), 0), B = createInitialPlayer(s, birth, "b".repeat(32), 0);
    const c1 = reproducePlayer(A, B, s, birth, "key-1");
    expect(reproducePlayer(A, B, s, birth, "key-1")).toEqual(c1);
    const others = Array.from({ length: 10 }, (_, k) => JSON.stringify(reproducePlayer(A, B, s, birth, `key-${k + 2}`)));
    expect(others.some((o) => o !== JSON.stringify(c1))).toBe(true);
    expect(validatePlayer(c1, s)).toEqual([]);
  });
  const zero = () => new Array(N).fill(0);
  const only = (i: number) => { const w = zero(); w[i] = N; return w; };
  it("SWAP stays within compatible groups", () => {
    const P = base("a".repeat(32));
    P.mutation = { racketSwap: only(4), racketReplace: zero(), dnaRedistribute: zero() };
    P.mutation.racketReplace[0] = N; P.mutation.dnaRedistribute[0] = N; // keep valid totals; replace/redistribute at 0 tested separately
    P.mutation.racketReplace = only(0); P.mutation.dnaRedistribute = only(0);
    const out = mutate({ ...P, mutation: { ...P.mutation } }, s, birth, "sw");
    expect(out.racket.constants).toEqual([P.racket.constants[1], P.racket.constants[0]]); // constant 0 swapped with the only other constant
    expect(out.racket.variables).toEqual(P.racket.variables);
    expect(positionKind(s, 4).kind).toBe("constant");
  });
  it("single-element group SWAP is a no-op; REPLACE uses same type and ranges; DNA conserved", () => {
    const s1: FeltShape = { codeLines: 2, constants: 1, variables: 1 }, n = 4;
    const P = createInitialPlayer(s1, { ...birth, diversityPasses: 0 }, SEED, 0);
    const o = (i: number) => { const w = new Array(n).fill(0); w[i] = n; return w; };
    P.mutation = { racketSwap: o(2), racketReplace: o(3), dnaRedistribute: o(1) };
    const out = mutate(P, s1, birth, "r");
    expect(out.racket.constants).toEqual(P.racket.constants);
    expect(out.racket.instructions).toEqual(P.racket.instructions);
    expect(out.racket.variables[0]).not.toBe(P.racket.variables[0]);
    expect(out.racket.variables[0]! >= -0.5 && out.racket.variables[0]! <= 2.5).toBe(true);
    expect(sum(out.dna)).toBe(n); expect(out.dna[0]! + out.dna[2]! + out.dna[3]!).toBe(3 - (out.dna[1]! - 1) );
  });
  it("Mutation self-redistribution uses snapshot (no recursion) and conserves totals", () => {
    const P = base("a".repeat(32));
    P.mutation = { racketSwap: only(0), racketReplace: zero(), dnaRedistribute: zero() };
    P.mutation.racketReplace = only(7); P.mutation.dnaRedistribute = only(7);
    for (let k = 0; k < 30; k++) {
      const out = mutate(P, s, birth, `self${k}`);
      for (const w of Object.values(out.mutation)) expect(sum(w)).toBe(N);
      // only position 0 fires for racketSwap (snapshot); mass moves between 0 and one other index at most
      expect(out.mutation.racketSwap.filter((x) => x > 0).length).toBeLessThanOrEqual(2);
    }
  });
  it("locked order: main DNA REDISTRIBUTE uses the INHERITED array, self-redistribution runs last", () => {
    const P = base("a".repeat(32));
    P.dna = neutralWeights(N);
    P.mutation = { racketSwap: only(0), racketReplace: only(1), dnaRedistribute: only(1) };
    let dnaMoved = 0, selfMoved = 0;
    for (let k = 0; k < 40; k++) {
      const out = mutate(P, s, birth, `order${k}`);
      // inherited dnaRedistribute has mass only at index 1, so the main pass may only move mass
      // between index 1 and one other position (or leave dna untouched when the pair splits 1/1).
      const changed = out.dna.map((x, i) => (x === P.dna[i] ? -1 : i)).filter((i) => i >= 0);
      expect(changed.length === 0 || (changed.length === 2 && changed.includes(1))).toBe(true);
      if (changed.length) dnaMoved++;
      // the self pass runs after the main passes, on that same array's own snapshot
      const m = out.mutation.dnaRedistribute;
      expect(sum(m)).toBe(N); expect(m.filter((x) => x > 0).length).toBeLessThanOrEqual(2);
      if (m[1] !== N) selfMoved++;
    }
    expect(dnaMoved).toBeGreaterThan(0); expect(selfMoved).toBeGreaterThan(0);
  });
});

describe("League Felt range validation", () => {
  const base = { name: "L", universeId: "00000000-0000-4000-8000-000000000001", players: 2, practiceTournaments: 1, ballHopperIds: ["00000000-0000-4000-8000-000000000002"], initialDiversityPasses: 1 };
  it("new-League input carries no manual ranges or client profile (server derives initialization)", () => {
    const r = leagueSetupSchema.safeParse({ ...base, initialConstantMax: 1e39, initialVariableMin: -FLOAT32_MAX, initialization: { workingCeiling: 1 } });
    expect(r.success).toBe(true);
    expect(Object.keys(r.success ? r.data : {}).sort()).toEqual(["ballHopperIds", "initialDiversityPasses", "name", "players", "practiceTournaments", "universeId"]);
  });
});
