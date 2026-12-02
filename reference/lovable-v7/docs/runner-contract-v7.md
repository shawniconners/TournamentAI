# TournamentAI Runner contract v7

**Current implemented normative contract — 2026-11-15.** Latest server-backed League contract. [v6](runner-contract-v6.md) is frozen historical evidence, not the rules for newly created Leagues. Contracts/fixtures v1–v6 remain byte-identical and reproducible.

## Version identity

- Engine: `tai-engine-v7`; tournament: `tai-tennis-v8`.
- Unchanged: `felt-v1`, `cyrb128-xoshiro128ss-v1`, `random-point-v1`, `multi-scale-v1`, `gen0-v2`, `tai-reproduction-v2`, `champion-v2`, `exhibition-v2`.
- Same seed/config/version/snapshots reproduce the same results; different Engine versions deliberately carry distinct lineage/reproduction provenance. No historical artifact is upgraded in place.

## Scoring

Matches are **best of three**, first to **two sets**. Normal games remain first to four points, win by two. At 40–40 the first TRUE deuce is counted; each return to equality after Advantage counts the next deuce. After the real point creating **TRUE Deuce #33**, if unresolved, the deterministic game coin awards **that game only**. This occurs after 6 + 2 × 32 = **70 real points** in a continuously alternating game.

Sets remain first to six games by two, with the ordinary first-to-seven, win-by-two tiebreak at 6–6. After the real point creating **exactly 33–33**, if unresolved, a deterministic set coin awards **that set only**, recording 7–6 games and `[33,33]` tiebreak/trigger metadata. It is the **66th real tiebreak point**. With all service points won, there are 48 normal-game points + 66 tiebreak points = **114 points per set**. Continue the match unless the recipient now has two sets. No Ball-based shootout.

These **custom 33 caps are not real-world tennis rules**. Normal scoring, service rotation across games/sets, one-then-pairs tiebreak service and first-tiebreak-server receiving next set remain unchanged.

## Point state and deterministic coins

Each real point, including the cap-creating point, uses the same uniform-Hopper-then-uniform-Ball draw with replacement:
`stream(seed, \`${matchId}/point/${pointIndex}/random-point-v1\`)`.
Both Players use that Ball. Felt float32 normalization, full rallies and immediate successful-shot lifetime Variable commits remain unchanged; failed shots never corrupt state, Constants never mutate during play. The triggering point's successful Variable writes are retained.

Coins execute **no Ball, Felt, point or Player mutation**. Existing independent stream paths remain unchanged:
- Game: `${matchId}/set/${setNumber}/game/${gameNumber}/game-deadlock-coin-v1`.
- Set: `${matchId}/set/${setNumber}/tiebreak-deadlock-coin-v1`.

Heads maps to side 0. Game metadata records numeric `deuceCount:33`; set metadata records `kind:'tiebreak-coin'` and `triggerScore:[33,33]`. Match IDs and continuous zero-based point index remain unchanged. Correctness tripwires abort, never invent winners.

## All execution boundaries and historical replay

New server-backed creation stores Engine v7. Practice, Qualifier and Championship runners explicitly derive scorer options from the recorded tennis version. The shared scorer's omitted final options remain **100/100/first3** for historical callers. Version v8 is **33/33/first2**; v7 is **100/100/first3**. Earlier recorded versions retain their own game-coin/shootout/stateless policies.

Resume regenerates entry Players and deterministically replays committed rounds/tournaments under their persisted versions before continuing; no per-point snapshots or reinterpretation. Historical Leagues remain readable/verifiable under their original profiles; existing current-only execution authorization is unchanged. No old row versions are rewritten. Append-only migration **0031** adds mappings/integrity support without changing RLS, grants or owner guards.

Reproduction still uses current post-Practice parent state, same inheritance/mutation order and position bands. Championship freezes the actual post-Championship winner. Exhibition starts each sealed Ball from an identical frozen copy, with no cross-Ball learning; its v2 semantics are unchanged.

## Evidence

`src/test/fixtures/runner-v7-golden.json` and its generator/test freeze the new selector, coin, lineage, checkpoints, replay hashes, Championship and isolated Exhibition contract. `engine-v7-scoring.test.ts` asserts 70-point game cap, 66-point tiebreak cap, two-set victory, no coin state mutation, normal early completion and version-specific validation. Existing v1–v6 goldens remain historical; do not rewrite them to accommodate this version.