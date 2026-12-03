# Phase 8C — Decisions

Completed December 3, 2026, on Windows x64 using Rust 1.100.0 and Node 22.19.0.
Local development only; no publishing, release or installation.
Implementation commit: `de3e852` on `codex/phase8c-decisions`.

## Changes

One `decisions` table stores runtime-assigned ID/UTC time, intent, basis, rationale
and optional opaque conversation reference. Update/delete triggers enforce
immutability. There is no approval state or prose interpreter.

`tournamentai_decision_record` uses the existing durable UUID ledger for replay
and conflict detection. Existing research get/list tools retrieve full Decisions
and bounded summaries. Scientific mutations accept optional `decisionId`; a
nullable ledger foreign key commits the association atomically. One Decision may
explain many operations. The association affects operational replay identity only,
never scientific specifications, check digests, inputs, RNG or results.

Schema 8 is created directly. Removed the old incremental schema scripts,
migration stub/launcher, unused grant tables/links, retired artifact quota and
acquisition credential-generation column. Removed the MCP unload compatibility
tool and its runtime branches. The [development policy](DEVELOPMENT-POLICY.md)
supersedes production migrations and prior user-data/configuration compatibility.
The remaining 8D–8H criteria now use fresh workspaces and focused stage checks,
with comprehensive regression/scientific verification retained for 8E/release gates.

## Verification

- Six focused Decision tests pass: strict bounded fields and opaque text;
  concurrent replay/conflict; immutability and restart persistence; optional,
  shared and cross-workspace associations; transactional invalid-reference
  rejection; same-version verify/backup/restore; preparation admission/retry;
  identical complete seeded result bytes, input/setup hashes and scientific
  fingerprints, including safe cancellation of completed science.
- Targeted evaluation recovery and tool-schema checks pass.
- Actual MCP → native client → runtime verification passes: discovery, recording,
  strict fields, workspace binding, durable receipts, replay/conflict, optional
  schema, bounded listing and retrieval after a runtime restart. Reproduce with
  `$env:TOURNAMENTAI_BIN = (Resolve-Path target/native/release).Path`, then
  `node tools/phase8c/decisions.mjs` in PowerShell.
- Release runtime, CLI and MCP builds and host test-target compilation pass.
  Full regression, reference parity and historical evidence audits were not rerun.

The first scientific comparison incorrectly compared workspace-specific catalogue
IDs across independent workspaces. Full scientific result bytes already matched;
the corrected test compares scientific input/setup hashes and full results instead.
Scientific reference code and frozen fixtures were unchanged.

## Boundary and remaining work

**Development releases may require a new empty workspace.** An incompatible
catalogue is refused with an explicit message; tests confirm its catalogue/header
bytes remain unchanged. Actual existing user data and installed software were not
modified. Historical source/evidence remains in Git and the private archive.

No significant unresolved Phase 8C issue or new product decision. Monitor
explanations, remaining obsolete monitor/settings dependencies, persistent pause
and shutdown/restart controls remain Phase 8D work. No Phase 8D work was started.
