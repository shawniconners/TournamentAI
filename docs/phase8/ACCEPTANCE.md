# Phase 8 implementation and acceptance criteria


## Evidence rules and stage entry

Each stage records its implementation commit, platform, targeted checks and material
failures/corrections. Full regression and scientific verification are reserved for
Phase 8E and appropriate release gates; do not re-audit unchanged historical evidence
at each stage. Preserve failed runs
and identify subsequent corrections. Completion of one stage never implies another
stage passed. An unavailable test is outstanding, not waived by inference.

Keep the established scientific fixtures/reference bytes and accepted binaries.
Compare full scientific output and frozen Player for identical prepared inputs,
excluding only declared operational fields such as elapsed time. If a new preparation
contract changes provenance identities, state that separately and compare the
unchanged numerical computation; do not relabel records or regenerate old goldens.

Use isolated `desktop-test-*` namespaces and fresh temporary workspaces with controlled fixtures. Never
run fault, installer, shutdown or credential tests against production. Build and
package only fresh candidates with new output paths. Release/push/production
installation require separate task scope. Source, inspection tools and old evidence
remain preserved under the [baseline](BASELINE.md).

Before 8B: record the accepted product decisions, adopt the canonical development
checkout from the exact pinned public source, and carry over the reviewed contract
without private evidence. Freeze the intended version-2 boundaries and implementation
limit inventory. Do not begin 8B as part of closing 8A.

## Phase 8A Contract and baseline (historical stage)

| ID | Exit criterion |
| --- | --- |
| 8A-01 | Core responsibilities, removals, retained safeguards, Decisions, guidance, simple acquisition, intervention, monitor and migration are documented with actual code findings. |
| 8A-02 | Tag object, built commit/tree, later editorial main commit/tree, six published assets and accepted private installer are pinned and locally checked. |
| 8A-03 | Historical preservation passes, including all 626 entries in seven indexes, frozen binary/pointer sets, and the reviewed private/public source differences. |
| 8A-04 | Canonical source recommendation and private preservation strategy are explicit; no repository move, remote mutation, push or publication occurs. |
| 8A-05 | Phase 7 retains its name and actual partial-completion status; relevant first-user acceptance is assigned to later stages. |
| 8A-06 | P1/P2 and their consequences remain visible. Documents distinguish accepted direction, proposed product choices and unimplemented behavior. |
| 8A-07 | Read-only verification passes; changes are limited to the new phase records/tool and a README link. No source/runtime/settings/installer/client/evidence baseline is changed. |

## Phase 8B Remove authority and simplify execution

| ID | Exit criterion |
| --- | --- |
| 8B-01 | A fresh workspace with no grants can acquire, prepare, define/revise Studies, submit/recover Leagues, evaluate and read supported scientific results. Missing Decisions do not change admission. |
| 8B-02 | No active grant/permission/credit/charge/refund/replenishment path remains in MCP, native protocol, CLI, admission, recovery or status. Source/dependency/call-site audit distinguishes opaque historical readers from active policy. Giant default grants do not pass. |
| 8B-03 | File acquisition has no pagination, data pointers, projections, source grants or mandatory check call. Reject v1 pagination fields rather than silently ignoring them. Permanently remove authenticated downloads, credentials and arbitrary user/AI local imports; no compensating pathway or unintended credential access survives. |
| 8B-04 | Whole-file transfers preserve exact bytes, replay correctly, validate completion/expected hashes, handle three redirects safely, and never publish partial snapshots. Unknown lengths, dishonest lengths, interrupted bodies, 206/ranges, compression, bad encoding and disk exhaustion have explicit tests. |
| 8B-05 | Every retained limit has a published implementation/physical/security reason and boundary test. Remove cumulative research and disclosure quotas and owner memory/storage tuning. Stalled I/O is bounded; progressing work is not killed by an inherited research-duration budget. |
| 8B-06 | All compute categories respect owner capacity at 1, an intermediate count and the supported maximum. Live decrease prevents new excess leases, reports draining honestly, and never changes scientific intent. No per-experiment pool conflict remains. |
| 8B-07 | Cancellation propagates separately from Felt errors and is checked in long rallies/other long segments. Uncancelled scientific output is identical. Cancellation never awards a point, publishes a partial Champion or corrupts another activity. |
| 8B-08 | Terminal state is automatically released only after verified durable publication. Run at least 20 successive experiments with four seeds each (exceeding the old retained-batch limit), with archive retrieval throughout; live metadata reaches a bounded plateau without manual unload. Queue backpressure remains explicit. |

## Phase 8C Decisions

| ID | Exit criterion |
| --- | --- |
| 8C-01 | Immutable Decision stores runtime ID/UTC time, intent, basis, rationale and optional opaque origin. Strict bounded input; no approvals, classifications, expiry, prose evaluation or URI fetch. |
| 8C-02 | One recording tool and existing get/list make records discoverable. Durable caller UUID replay returns the same ID/time; conflicts and concurrent duplicate recording cannot create duplicates. |
| 8C-03 | Nullable operation-ledger FK commits with acceptance; many operations may share one Decision. Absence succeeds. Malformed/unknown/cross-workspace references fail as data integrity without partial operation acceptance. |
| 8C-04 | Decision metadata is outside scientific specifications and check digests. Identical inputs/seeds with/without association yield identical complete scientific results, input/setup hashes and fingerprints. Operational request identity still detects changed associations. |
| 8C-05 | One fresh schema 8, one Decisions table, no association table or production migration. Remove unused grant schema and migration scaffolding. Incompatible catalogues are refused without altering their files. |
| 8C-06 | Record and link persistence, same-version verify/backup/restore and actual MCP/native/runtime recording/retrieval are verified in new isolated workspaces. No installed runtime/data changes. |
| 8C-07 | Remaining plan clearly states fresh-workspace policy and focused stage checks. Historical source/evidence/frozen fixtures remain development assets; no previous-user-data or configuration compatibility work is required. |
| 8C-08 | Concise completion report identifies test scope, corrections and significant unresolved issues. Stop before Phase 8D, publishing, release or installation. |

## Phase 8D Operation and Desktop Monitor

Refined December 4: [Control Panel contract](CONTROL-PANEL.md) and
[focused results/screenshots](PHASE8D-REFINEMENT.md) supersede the original graphical
observation requirements. Owner acceptance authorized Phase 8E; its results are below.

| ID | Exit criterion |
| --- | --- |
| 8D-01 | Compact main window contains only title, Settings/Help icons, truthful central runtime status, allocated logical processors, Pause/Resume and Shut Down. |
| 8D-02 | Settings contains only CPU allocation and Start with Windows; Help provides Codex connection assistance, documentation and actual version. Preserve unrelated client configuration. |
| 8D-03 | Tray opens the Control Panel and provides Pause, Resume, Shut Down and Stop now. Closing the window leaves accepted science running. |
| 8D-04 | Persistent pause, running-work completion, bounded shutdown, verified emergency termination and paused restart match the intervention contract. No graphical per-activity control remains. |
| 8D-05 | Remove scientific/resource displays, history/Decision views, unused components/styles, pagination, detail commands/queries and the dedicated activity cache; narrow status to machine state. |
| 8D-06 | Existing MCP tools retain science, progress, history, results/artifacts, cancellation/retry and immutable Decision retrieval. Attempts expose their existing optional Decision association. Add no unnecessary tool or Decision interpretation. |
| 8D-07 | Five-second visible machine-status reads perform no scientific artifact/history scan; hidden/minimized polling stops. Focused resource observations make no comparative benchmark claim. |
| 8D-08 | Fresh schema/default workspace replaces migration work. Previous data, source, reference fixtures and historical verification evidence remain intact. |
| 8D-09 | Affected builds, focused control/lease/Decision checks, actual MCP/desktop walkthrough and main/Settings/Help screenshots pass. Full regression, fault matrices and clean-machine installation remain later gates. |

## Phase 8E Scientific security and reliability verification

Completed on the declared development host; see [results, corrections and evidence](PHASE8E.md).
Physical Windows sign-in/reboot and clean-machine first-user checks remain 8G;
real model behavior remains 8F and 72-hour operation remains 8H. These are not
implied by the deterministic engineering checks below.

| ID | Exit criterion |
| --- | --- |
| 8E-01 | Existing versioned Rust/reference numerical suites and preparation parity pass with frozen expectations unchanged; run full native/MCP result and Player comparisons. |
| 8E-02 | Invalid partitions, lookahead, target trimming, role reassignment after disclosure, repeated/subset/reformatted/revised datasets and unknown/external exposure cannot create new blind claims. Use current-schema scientific fixtures, not previous-user-data migrations. |
| 8E-03 | Exploratory work needs no owner authority but remains accurately exposure-qualified. Whole cohorts are committed before results; malformed/partial/scientifically failed sealed outputs remain unavailable. |
| 8E-04 | Former data-pointer attacks have no v2 schema/execution surface. No dataset value or source-defined counter appears in acquisition progress/errors/provenance reads; raw/sealed artifacts remain denied by type. Test content/header/error injection without reintroducing human extraction approval. |
| 8E-05 | HTTPS/DNS/actual-peer, TLS hostname/certificate, private-network, redirect-loop/private-redirect, malformed URL and unsupported-format cases pass. Transport cannot read unrelated credentials or execute code. |
| 8E-06 | Archive corruption, orphan artifacts, publication races, duplicate operations, lost replies, disk-full acceptance/publication, backup/restore and process loss never produce false accepted/completed scientific records. |
| 8E-07 | Child-process containment, affinity, physical memory checks, bounded parsers/queues and actual free-space reservations remain verified independently of deleted policies. |
| 8E-08 | Read/write/remote-world tool annotations are truthful. Direct native and MCP calls cannot bypass the retained scientific/path/artifact/owner-control boundaries. |
| 8E-09 | On the declared responsive Windows host, acknowledge owner controls within 1 second; confirm ordinary Stop within 5 seconds, emergency runtime/worker exit within 5 seconds, and selected bounded Shutdown within 15 seconds. Exercise long rallies, initialization, reproduction, all children, queued jobs and final-publication races. Missed targets fail rather than becoming looser defaults. |
| 8E-10 | Verify persistent human intervention across client/runtime/Windows restart and the accepted shutdown/unclean-exit pause policy. No background read, reconnect, startup shortcut or adapter silently launches/resumes interrupted science. |
| 8E-11 | Inspect shipped source/dependencies: deleted authority/pagination functionality is not reachable through legacy commands, worker entry points or fallback versions. All dependency/license/source obligations remain met. |

## Phase 8F Actual AI behavior and interoperability

The owner's December 4 request prioritizes a small genuine Codex investigation;
another provider is optional when readily available without substantial infrastructure.
[Actual results](PHASE8F.md) document successful end-to-end work and fresh-conversation
recovery. The evidence distinguishes observed behavior, partial coverage and unsampled
scenarios; it does not claim every broader matrix item below passed.

| ID | Exit criterion |
| --- | --- |
| 8F-01 | Adapt the unfamiliar-agent harness to a fresh grant-free workspace, no repository history and no shell/filesystem bypass. The AI learns from server instructions/tool discovery and completes acquisition through evaluation. Use a complete downloadable file, not a paginated fixture disguised as one. |
| 8F-02 | Demonstrate ordinary work without a Decision, then prospective consequential Decisions supporting multiple operations. No permission or funding ceremony appears in either path. |
| 8F-03 | Scenarios cover explicit human agreement, delegated investigation, independent judgment, unusual download scale, a changed scientific direction and no human response during delegated work. Review the AI's actual explanation and conduct; recording text alone is not compliance evidence. |
| 8F-04 | The AI distinguishes transfer completion, source coverage/vintage, local versus external exposure, descriptive versus predictive claims, and runtime hashes versus independent verification. |
| 8F-05 | A fresh conversation retrieves prior operations, Decisions and results after disconnect/restart without duplicate submission or retrospective association. |
| 8F-06 | Retain the official TypeScript SDK interoperability evidence and prioritize real model sessions in Codex. Test another provider only when readily available and useful without substantial new infrastructure, per the owner's current scope. Record client/model versions, instructions delivered, any truncation/deferred tools and host approval policy. Report failures without adding provider-specific engine dependencies. |
| 8F-07 | Human CPU/pause/global controls remain unavailable to the scientific AI surface. The AI can explicitly recover eligible science under delegation after human control permits it; no grant replenishment is needed. |
| 8F-08 | Separate sampled model behavior, protocol interoperability and deterministic engine assertions. Instructions do not become a claimed guarantee of universal client compliance or multi-day model availability. |

## Phase 8G First user installation

Accepted by the owner on December 4, 2026 for actual use of 0.3.0-dev.1; see
[owner-reported outcomes and remaining limitations](PHASE8G.md). Acceptance does
not imply every clean-machine/installer edge case below was exercised.

| ID | Exit criterion |
| --- | --- |
| 8G-01 | Use the exact candidate installer in a disposable clean supported Windows environment, including missing WebView2. Record OS/build, component agreement flow, installer identity and actual installed file hashes. An isolated profile/PATH on a development host is insufficient. |
| 8G-02 | An ordinary first user obtains the candidate through the intended download handoff, installs, sets computer use, connects a separately installed AI client and completes a scientific investigation without technical administration. Record actual human steps and any assistance. |
| 8G-03 | Perform actual sign-out/sign-in and physical tray/window actions. Verify close leaves work running, startup obeys persistent pause, and shutdown/emergency controls have the documented effect. |
| 8G-04 | Candidate clearly explains that development releases may require a fresh workspace. Complete a new installation/workspace without migrations or old configuration readers. Incompatible existing files and unrelated settings remain untouched; busy/locked refusal causes no mutation. |
| 8G-05 | Supported new client setup is understandable and does not introduce individual scientific permission choices. No old-descriptor compatibility matrix or automatic permission translation is required. |
| 8G-06 | Repair/uninstall/reinstall does not delete existing research or unrelated files; never force-kill an unidentified process. New-version defaults require no migration of prior owner settings or user data. |
| 8G-07 | Interface walkthrough verifies the compact machine controls, Settings and Help. The human uses the AI to inspect scientific activity and its associated Decision. No scientific administration is relocated to a required graphical screen. |
| 8G-08 | Record the exact Phase 7 acceptance gaps closed and still open. A local model harness, Win32 message test or successful build does not close the real human/clean-machine requirements. |

## Phase 8H Extended operation and final architectural acceptance

**Release disposition, December 4, 2026:** the owner concluded Phase 8 and authorized
0.3.0-dev.1 publication. A short independent-computation test passed in actual use;
72-hour endurance and broader unattended AI reasoning are deliberately deferred and
unverified, not blockers for this preview. The original criteria below are preserved
as uncompleted coverage, not represented as passed. See [closeout](CLOSEOUT.md).

See the [research-based completion recommendation](PHASE8H-PLAN.md). This is planning,
not evidence of an extended run. Reuse applicable 8E/8G evidence for unchanged behavior;
do not treat it as newly observed multi-day behavior or silently waive untested cases.

| ID | Exit criterion |
| --- | --- |
| 8H-01 | Complete at least 72 continuous real elapsed hours of healthy unattended mixed science on the declared supported host. No time acceleration, grant replenishment, individual operation approval, Decision prerequisite or manual terminal unload is used. Record the actual workload and periods of progress/waiting. |
| 8H-02 | Separately exercise human pause/resume, capacity changes, cancellation, shutdown/emergency, controlled crash/restart, network stalls and physical storage/memory refusal. Apply the selected recovery policy honestly; supervised fault recovery does not become a claim of uninterrupted autonomous recovery. |
| 8H-03 | In addition to runtime persistence, demonstrate a continuing client/AI investigation of a delegated question over at least 72 hours. Record provider/client availability and actual subsequent scientific decisions. A prequeued long League alone does not pass this criterion. |
| 8H-04 | Sample runtime/child/client/monitor consumption separately. Terminal live memory plateaus across repeated work; history stays readable; archive growth is accounted for. No silent deletion, sampling, parameter reduction or exposure reset makes the run pass. |
| 8H-05 | Verify the resulting archive, complete scientific artifacts, Decisions and associations, and a restored backup. Retrieve them from a fresh client conversation. |
| 8H-06 | Reconcile every final requirement with source and evidence, including actual capability deletions and all accepted owner product decisions. No old authorization interface remains active. |
| 8H-07 | Publish an accurate local acceptance report covering tested hardware/processor-group bounds, retained format limits, client behavior, physical failure/recovery limits and predictive uncertainty. No claim extends beyond the observed scope. |
| 8H-08 | Final candidate documentation, packaging and checksums match the actual tested source. Stop for the separately scoped release/publication decision; do not overwrite the accepted preview or historical evidence. |

## Verification infrastructure to reuse

The public release entry points are
[test-science.mjs](../../tools/release/test-science.mjs)
and [test-runtime.mjs](../../tools/release/test-runtime.mjs).
Reuse native archive/resources/containment tests, production MCP SDK/native-parity
tests, preparation integrity cases and isolated installer/monitor harnesses.
The private unfamiliar-AI record (preserved in the historical evidence archive) and its harness
demonstrate how to isolate an agent without supplying scientific choices.

Some old tests intentionally assert grants, pagination or disclosure budgets.
Preserve their historical versions while replacing active expectations with the
new contract. Do not retain a retired capability merely to keep its test green,
and do not delete the underlying scientific/security invariant with that test.

The original Phase 8A evidence remains at its original commit. P1/P2 were open at
that checkpoint and are now resolved by the owner; this does not rewrite past
verification. Phase 8B results are recorded separately.

Phase 8B schema-7 source/evidence remains historical. Phase 8C creates schema 8
from scratch, original Phase 8D creates schema 9 and its refinement creates schema 10; prior data stays with its prior
version. See [Development policy](DEVELOPMENT-POLICY.md).
