# Current MCP verification

Use `TOURNAMENTAI_BIN` to select a normal optimized host/CLI/MCP directory with its
verified `preparation` package. Build the internal `monitor_fixture` example with
`verification-fixtures` separately; optionally select it with
`TOURNAMENTAI_FIXTURE_EXE`. It seeds generated verification data into a new temporary
workspace before launch. It adds no user-facing import or production endpoint.

Run `runtime.mjs`, `parity.mjs` and `clients.mjs` from the repository root. Reports
go to `TOURNAMENTAI_PHASE8E_EVIDENCE_DIR` or `target/phase8e`. The SDK test uses the
locked dependencies in this directory. These are deterministic engineering checks,
not evidence of an actual model's scientific judgment (Phase 8F).

`runtime.mjs` checks discovery, annotations, strict schemas, operation replay,
queue/response bounds, CPU leases, stop/retry, archival, restart and offline reads.
`parity.mjs` compares complete standalone/native/MCP results and Players, independently
rehashes artifacts and verifies that an optional Decision has no scientific effect.
`clients.mjs` exercises both locked official TypeScript SDK generations and reconnects.
The complete real public-data workflow remains `tools/phase8b/workflow.mjs`; Decision
recording/persistence is `tools/phase8c/decisions.mjs`.

Superseded permission/import and graphical preset/batch harnesses remain in Git
history. Their scientific invariants are covered by the unchanged reference suites,
host lifecycle/archive/batch fixtures and current native/MCP comparisons; current
owner controls have dedicated native integration tests. No earlier-host compatibility,
manual terminal unload or graphical scientific workflow is an acceptance requirement.
