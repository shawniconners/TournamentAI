import { BALL_VISIBLE, OPS, previousShotAddress, type FeltInstruction, type FeltShape } from "../racket/felt";
import { createInitialPlayer, type BirthSpec, type Player } from "./player";

/**
 * Original (Generation 0) population. Players are never stored: each is regenerated exactly by
 * index with createInitialPlayer. A population fingerprint is a SHA-256 chain over index-ordered
 * canonical Players, so it is independent of chunking/progress reporting.
 */
/** gen0-v2 (current, Engine v4): per-position multi-scale bands. gen0-v1: historical global ranges (Engine v1-v3). */
export const POPULATION_VERSION = "gen0-v2";
export const POPULATION_VERSION_V1 = "gen0-v1";
export type PopulationVersion = typeof POPULATION_VERSION | typeof POPULATION_VERSION_V1;
/** The population version is a function of the birth spec, so historical fingerprints recompute exactly. */
export const populationVersionFor = (birth: BirthSpec): PopulationVersion => (birth.initialization ? POPULATION_VERSION : POPULATION_VERSION_V1);
export const FINGERPRINT_RE = /^[0-9a-f]{64}$/;
export interface PopulationSpec { shape: FeltShape; birth: BirthSpec; seed: string; playerCount: number }

/** Canonical Player serialization. JSON numbers round-trip exactly for float32-normalized values. */
export function canonicalPlayer(p: Player): string {
  const r = p.racket;
  return JSON.stringify([r.instructions.map((i) => [i.op, i.dst, i.a, i.b]), r.constants, r.variables, p.dna, p.mutation.racketSwap, p.mutation.racketReplace, p.mutation.dnaRedistribute]);
}
const enc = new TextEncoder();
const hex = (b: ArrayBuffer) => Array.from(new Uint8Array(b), (x) => x.toString(16).padStart(2, "0")).join("");
const sha = async (s: string) => hex(await crypto.subtle.digest("SHA-256", enc.encode(s)));

export const fingerprintStart = (spec: PopulationSpec) => sha(`${populationVersionFor(spec.birth)}|${spec.seed}|${spec.playerCount}|${spec.shape.codeLines},${spec.shape.constants},${spec.shape.variables}`);
export const fingerprintStep = (prev: string, index: number, p: Player) => sha(`${prev}|${index}|${canonicalPlayer(p)}`);

/** Generate + validate every original Player (createInitialPlayer asserts validity) and return the fingerprint. */
export async function populationFingerprint(spec: PopulationSpec, onProgress?: (done: number, total: number) => void, players?: (i: number) => Player): Promise<string> {
  let h = await fingerprintStart(spec);
  for (let i = 0; i < spec.playerCount; i++) {
    const p = players ? players(i) : createInitialPlayer(spec.shape, spec.birth, spec.seed, i);
    h = await fingerprintStep(h, i, p);
    onProgress?.(i + 1, spec.playerCount);
  }
  return h;
}

/** 1-based page helpers for large Player/position lists. */
export const pageCount = (total: number, size: number) => Math.max(1, Math.ceil(total / size));
export function pageRange(total: number, size: number, page: number): [number, number] {
  const p = Math.min(Math.max(1, Math.floor(page)), pageCount(total, size));
  return [(p - 1) * size, Math.min(total, p * size)];
}

/** Human-readable Felt instruction: B = visible Ball value, C = Constant, V = Variable, Prev = PreviousShot. */
export function feltAddress(shape: FeltShape, a: number): string {
  if (a < BALL_VISIBLE) return `B${a + 1}`;
  if (a < BALL_VISIBLE + shape.constants) return `C${a - BALL_VISIBLE + 1}`;
  if (a < previousShotAddress(shape)) return `V${a - BALL_VISIBLE - shape.constants + 1}`;
  return "Prev";
}
export const formatInstruction = (shape: FeltShape, i: FeltInstruction) => `V${i.dst + 1} = ${OPS[i.op]}(${feltAddress(shape, i.a)}, ${feltAddress(shape, i.b)})`;
