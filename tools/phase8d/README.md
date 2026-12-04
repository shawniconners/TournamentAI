# Focused Phase 8D verification

Only controlled fixtures, unique `desktop-test-8d-*` endpoints, new temporary
workspaces and an isolated `CODEX_HOME` are used. No installed runtime is addressed.
The example seeds internal verification data; it is not a dataset import interface.
`prepared-fixture.json` contains prepared input from the existing step-28 oracle
vector, copied without changing its frozen source.

After building release host/CLI/MCP, the preparation worker, the native Control Panel
with `custom-protocol`, and the `monitor_fixture` example with
`verification-fixtures`, run from the repository root:

```powershell
node tools/phase8d/verify.mjs prepare
node tools/phase8d/verify.mjs mcp
node tools/phase8d/verify.mjs open
node tools/phase8d/verify.mjs observe
node tools/phase8d/verify.mjs connection
./tools/phase8d/resources.ps1 visible
# Minimize the test Control Panel, then:
./tools/phase8d/resources.ps1 minimized
node tools/phase8d/verify.mjs shutdown
```

`prepare` compares complete result hashes and Champion/provenance fingerprints
from actual runtime execution with a standalone V8 engine run, and checks paused
admission and optional Decision associations. `mcp` verifies the real adapter
retains scientific records/results/Player access, Decision retrieval and individual
cancellation. Use the real desktop for Settings, Help, tray controls, Pause/Resume,
shutdown and close-window checks. `enqueue [cycles]` adds one
controlled activity, `launch` restarts the same test workspace, and `control
pause|resume` supports instrumentation. The separate Control Panel session and raw observations are ignored
under `target/phase8d`; screenshots and concise results are in `docs/phase8`.

Launch runtime, UI and verification commands under the same Windows user identity:
the named pipe is deliberately SID-scoped. In Codex's restricted environment, the
interactive desktop and sandbox can use different identities. This is not an IPC
compatibility problem and must not be solved by weakening its boundary.

Additional focused checks:

```powershell
npm run test:panel
node node_modules/typescript/bin/tsc --noEmit
cargo test --manifest-path crates/science-host/Cargo.toml phase8d --offline
cargo test --manifest-path crates/science-desktop-client/Cargo.toml --test operational_controls --offline
```

Initialize the MSVC developer environment and set `CARGO_TARGET_DIR` to
`target/native` first. The native control tests use only their own isolated
runtime handles, including intentional suspension to test the ten-second fallback.
