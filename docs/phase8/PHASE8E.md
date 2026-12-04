# Phase 8E — Scientific and Security Verification

Completed December 4, 2026 on Windows x64, 16 logical processors, Rust 1.100.0,
Node 22.19.0. Implementation: `433a600`, branch `codex/phase8e-verification`,
following accepted Phase 8D refinement `4139bbc` / implementation `5b5df34`.
**Ready for owner review before Phase 8F.** Nothing published, released or installed;
the installed preview and existing research were not modified. All runtime tests
used unique test endpoints and new temporary workspaces.

## Results

- Existing full release science gate passed: **54 Rust checks, 165 reference tests
  and 15 preparation-worker checks**. Frozen reference sources and expectations
  are unchanged. Two normally ignored tennis checks were then explicitly run:
  the private 160,751-shot regression, with/without allocation instrumentation,
  and paired ordinary-match timing. The private fixture was not added to public source.
- Added the missing native Exhibition numeric gate using the existing parity
  executable and hash-pinned reference evaluator: **36 complete summaries match
  exactly**, with five references, paired metrics, archived Gen-0 initialization,
  frozen Players, zero denominators, float32 saturation/subnormals; four malformed
  inputs are refused. This check now belongs to `test:science`.
- **66 normal host checks**, **10 archive/process fixtures**, all **six batch
  fixtures**, two 1,000-cycle allocation checks, **eight native-client/control
  checks**, heavy initialization/reproduction interruption, and both native child
  entry-point containment checks passed. The last corrected batch case was rerun
  separately after the other five passed; failed logs are retained.
- **Eight offline acquisition checks** and the explicit live-network gate passed.
  Normal TLS rejected reachable self-signed, expired and wrong-host certificates;
  proxy environment variables were ignored; real public HTTPS, redirect bounds,
  private DNS refusal, mixed DNS/peer checks and loop refusal passed.
- Actual MCP completed public download → preparation → Leagues → sealed whole-cohort
  Exhibition → archive verification. Native/MCP/standalone League results and full
  Players matched, excluding only `elapsedMs`; retrieved artifact hashes were
  independently recomputed. Optional Decision association changed no scientific result.
- All **21 MCP tools**, strict fields/annotations, metadata cursors, four-batch and
  256-job bounds, atomic overflow refusal, durable replay, stop/retry, paused
  restart and read/discovery without runtime launch passed. Immutable Decision
  recording/retrieval/restart persistence passed. Official TypeScript SDKs
  **1.32.2 and 2.4.0** each made real calls and reconnected to the same runtime.
- Normal host/CLI/MCP builds, native Control Panel check, TypeScript and existing
  frontend/bridge checks passed. No Control Panel redesign or technology change.

## Corrections and simplification

1. A missing snapshot format marker could bypass the later-download format check.
   Current-workspace malformed manifests now fail closed without relabelling bytes
   or claiming a ready snapshot. No old-data compatibility reader was added.
2. Direct conditional idle shutdown and the nonresident shutdown path now persist
   pause, matching the primary owner shutdown path. An actual settings-store restart
   regression verifies the saved pause.
3. Worker containment was attached after suspended process creation, leaving a
   narrow orphan window if the parent died first. Existing limits/job ownership
   now exist before creation and Windows attaches the job atomically through
   [`PROC_THREAD_ATTRIBUTE_JOB_LIST`](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-updateprocthreadattribute).
   Affinity is still set before execution. There is no fallback without containment.

Updated stale harness assertions for paused startup, absent authority tables,
asynchronous stopping, current descriptors and automatic archival. Removed two
superseded graphical preset/batch integration files (624 lines); historical source
remains in Git. Their scientific parity, cancellation, framing, reconnect, full
result/Player and queue invariants are exercised through current native/MCP and
host fixtures. Earlier-host compatibility and manual unload assertions were not
retained. No frozen numeric expectation was changed.

## Acceptance coverage

| Criteria | Evidence and scope |
| --- | --- |
| 8E-01 | Full science/preparation parity, added Exhibition comparison, complete native/MCP results and Players. |
| 8E-02–03 | Invalid partitions, lookahead, target filtering/aliases, role changes after disclosure, overlap/subset/reformat/revised targets, unknown/external history, exploratory qualification, immutable cohort seals and unavailable partial/failed output. |
| 8E-04–05 | Removed pointer/pagination/auth/import fields refused; body/header/counter canaries absent from public metadata; raw/provenance/sealed artifact reads denied; bounded HTTPS/DNS/peer/TLS/redirect checks. |
| 8E-06 | Corruption, orphans, duplicate/lost acknowledgements, transactional cancellation/publication races, injected disk-full failures, five process-crash boundaries and verified backup/restore. |
| 8E-07–08 | Shared CPU leases/draining, actual affinity and job memory enforcement, worker file/network/process/thread restrictions, same-user local IPC/path checks, bounded frames/parsers/queues/free-space reservations and truthful MCP annotations. |
| 8E-09 | Owner acknowledgement <1 s; ordinary stop/emergency <5 s; shutdown <15 s including actual ten-second unresponsive-runtime fallback. Heavy initialization, inheritance/mutation, mid-rally stop, real suspended preparation child, native acquisition/Exhibition input waits, queued work and publication boundaries exercised. |
| 8E-10 | Persistent pause, clean shutdown/unclean exit, fresh original-spec retries and never-started versus interrupted state across actual runtime/client restarts. Physical Windows reboot/sign-in remains 8G. |
| 8E-11 | Normal dependency graphs exclude retired acquisition-v1/credential/authority mechanisms. Normal protocol rejects obsolete upload/authority variants; current MCP has no owner controls or grants. Four graphical commands serve machine controls only; scientific detail views/cache/polling are absent. No new runtime dependency or lockfile/license change. |

Observed suspended preparation child exit plus durable-state verification took
**131–213 ms** across cancel/shutdown/emergency cases. Native acquisition/Exhibition
input-waiting child cleanup took under **2 ms**. The private rally's live/peak heap
remained **2,109,288 / 2,279,063 bytes** at 1k/100k/160,751 shots. Two 1,000-cycle
host checks retained no history and added about 20 KiB peak live heap. These are
bounded engineering observations on this host, not extended-operation evidence.

## Evidence, reproduction and remaining gates

[Evidence manifest](evidence/8e-verification.json) records exact binary/log hashes,
commands, corrections and source identity. Raw passing and failed logs remain
locally in `target/phase8e`; normal verification executables are in
`target/phase8e/bin-final`, separate from accepted payloads and installed files.
They were built from the implementation working tree based on `4139bbc`; executable
hashes, rather than an inferred release/version identity, identify them.

Reuse `npm run test:science`, `npm run test:runtime`, the current
[MCP harness](../../tools/production-mcp/tests/README.md), native host
archive/lifecycle/batch fixtures (`verification-fixtures,durability-test`),
allocation checks (`alloc-count`) and native operational controls. Explicit network,
private-rally/performance and native worker-entry checks require their documented
environment/`--ignored` invocation; they were executed in this stage.

Initial network runs hit an unavailable reachability control and a public fixture
server's refusal to issue an off-site redirect. Only verification setup was corrected:
bounded reachability retries and production redirect-parser + actual private-DNS
checks. TLS verification and network restrictions were never weakened in production.
Test-only insecure TLS confirms the bad-certificate fixtures are reachable.

No significant unresolved Phase 8E defect or product decision remains. Python SDK
interoperability was not configured; actual AI/client/provider behavior remains 8F.
Clean-machine installation, physical tray/window/sign-in/reboot, real first-user
acceptance and power-loss/storage-device behavior remain their 8G/release gates.
The two 72-hour runtime/AI investigations and sustained resource/fault sampling remain
8H. Fault injection does not claim real power-loss durability, and a passing workflow
does not establish scientific predictive merit or source truth. No migration,
previous-user-data compatibility or historical evidence re-audit was performed.
