/**
 * TournamentAI Engine randomness (pure, deterministic, Worker-safe). Never Math.random.
 *
 * RANDOM_VERSION "cyrb128-xoshiro128ss-v1":
 *  - A stream is identified by (League seed, path label). Its 128-bit state is
 *    cyrb128(`${seed}|${path}`) (all-zero state replaced by a fixed constant).
 *  - Output: xoshiro128** 32-bit words.
 *  - uniformInt(n): unbiased rejection sampling on 32-bit words (never modulo bias).
 *  - unit53(): two words -> 53-bit fraction in [0, 1).
 * Independent paths never share state, so adding draws to one purpose cannot
 * perturb another purpose or another Player.
 */
export const RANDOM_VERSION = "cyrb128-xoshiro128ss-v1" as const;
export const SEED_PATTERN = /^[0-9a-f]{32}$/;
const TWO32 = 4294967296;

export function cyrb128(str: string): [number, number, number, number] {
  let h1 = 1779033703, h2 = 3144134277, h3 = 1013904242, h4 = 2773480762;
  for (let i = 0; i < str.length; i++) {
    const k = str.charCodeAt(i);
    h1 = h2 ^ Math.imul(h1 ^ k, 597399067);
    h2 = h3 ^ Math.imul(h2 ^ k, 2869860233);
    h3 = h4 ^ Math.imul(h3 ^ k, 951274213);
    h4 = h1 ^ Math.imul(h4 ^ k, 2716044179);
  }
  h1 = Math.imul(h3 ^ (h1 >>> 18), 597399067);
  h2 = Math.imul(h4 ^ (h2 >>> 22), 2869860233);
  h3 = Math.imul(h1 ^ (h3 >>> 17), 951274213);
  h4 = Math.imul(h2 ^ (h4 >>> 19), 2716044179);
  h1 ^= h2 ^ h3 ^ h4; h2 ^= h1; h3 ^= h1; h4 ^= h1;
  return [h1 >>> 0, h2 >>> 0, h3 >>> 0, h4 >>> 0];
}

const rotl = (x: number, k: number) => ((x << k) | (x >>> (32 - k))) >>> 0;

export class Rng {
  private s: [number, number, number, number];
  constructor(state: [number, number, number, number]) {
    this.s = state.every((x) => x === 0) ? [0x9e3779b9, 0x243f6a88, 0xb7e15162, 0x6a09e667] : [...state];
  }
  /** Next unsigned 32-bit word (xoshiro128**). */
  next(): number {
    const s = this.s;
    const result = Math.imul(rotl(Math.imul(s[1], 5) >>> 0, 7), 9) >>> 0;
    const t = (s[1] << 9) >>> 0;
    s[2] = (s[2] ^ s[0]) >>> 0; s[3] = (s[3] ^ s[1]) >>> 0;
    s[1] = (s[1] ^ s[2]) >>> 0; s[0] = (s[0] ^ s[3]) >>> 0;
    s[2] = (s[2] ^ t) >>> 0; s[3] = rotl(s[3], 11);
    return result;
  }
  /** Unbiased integer in [0, n), 1 <= n <= 2^32, via rejection sampling. */
  uniformInt(n: number): number {
    if (!Number.isInteger(n) || n < 1 || n > TWO32) throw new Error(`uniformInt bound must be an integer in 1..2^32, got ${n}.`);
    if (n === 1) return 0;
    const limit = TWO32 - (TWO32 % n);
    for (;;) { const x = this.next(); if (x < limit) return x % n; }
  }
  /** Uniform 53-bit fraction in [0, 1). */
  unit53(): number { const a = this.next() >>> 5, b = this.next() >>> 6; return (a * 67108864 + b) / 9007199254740992; }
}

/** Independent deterministic stream for (seed, path). */
export function stream(seed: string, path: string): Rng {
  if (typeof seed !== "string" || seed.length === 0) throw new Error("A stream seed/key is required.");
  return new Rng(cyrb128(`${seed}|${path}`));
}

/** Engine-generated permanent League seed: 128 bits of CSPRNG entropy, lowercase hex. */
export function newLeagueSeed(bytes: Uint8Array = crypto.getRandomValues(new Uint8Array(16))): string {
  if (bytes.length !== 16) throw new Error("A League seed is exactly 16 bytes.");
  return Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
}
