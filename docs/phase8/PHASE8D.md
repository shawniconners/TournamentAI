# Phase 8D — Desktop Monitor and operational controls

Historical completion record. The [December 4 Control Panel refinement](PHASE8D-REFINEMENT.md) supersedes its graphical design; these screenshots preserve the earlier evidence.

Completed December 3, 2026, on Windows x64, Rust 1.100.0 and Node 22.19.0
(shipped preparation worker: Node 26.13.1; 16 logical CPUs).
Local branch: `codex/phase8d-monitor-controls`, based on accepted Phase 8C
`4c59c68`. Implementation commit: `85546dd`.
No publication, release, installation or Phase 8E work.

## Result

The Monitor now presents computer use, named scientific activities and an on-demand
Why view. One concurrency setting controls actual computational leases. Current
use, draining, waiting, real round/transfer progress, stale observations and stop
requests are distinguished. Recent completed/stopped/interrupted activity remains
readable after live state is released and after restart. Decisions appear as
**AI explanations**, with their actual recording times and separate runtime facts.
Unassociated work says **No Decision recorded.** Prose and origin references are
untrusted text; the origin is never opened or fetched.

Removed the everyday administrative interface and handlers, acquisition-size
preference, null World column, raw configuration-copy workflow, unused local-cache
CLI commands and legacy raw-format parser fallback. Controlled fixtures and archive
restoration remain internal scientific/development facilities. No alternative
dataset acquisition pathway was added. Frozen scientific references were unchanged.

Pause is saved before acknowledgement, blocks new computation and lets active work
finish. Closing the Monitor releases its WebView processes and leaves science
running. Individual Stop reports the request separately from its eventual archived
outcome. Shutdown blocks acceptance, cancels unfinished work, allows ten seconds
and then forces verified termination if needed. Its client and runtime deadlines
survive a stuck handler or a closing requesting window. Stop now bypasses pending
control IPC. Termination pins process creation identity, workspace/instance, image
path/hash and the actual pipe server; contained child job handles retain their
existing kill-on-close protection. No executable-name killing is used.

Explicit shutdown, emergency termination, unclean exit and missing/corrupt current
owner state start paused. Corrupt current settings are preserved before safe
replacement. Queued work stopped before starting is recorded as stopped;
in-progress work interrupted by process loss remains interrupted. Completed results
are kept. Retrying interrupted science creates a fresh attempt under the original
specifications; nothing resumes a checkpoint.

The optional connection helper uses Codex's supported `mcp add/get` commands and
preserves unrelated client settings. It reports configuration readiness, not an
active AI investigation. **Automatic setup supports Codex in this preview.** The
engine and scientific interface remain provider-neutral. MCP instructions emphasize
professional coordination, respect for pause, and optional consequential Decisions
without turning them into execution prerequisites.

## Focused verification

- Release host/CLI/MCP and actual Tauri Monitor builds, affected Rust target checks,
  TypeScript checking, frontend build and Monitor model/bridge checks passed.
- Twelve targeted Rust cases passed: four owner-state/archive cases, four real
  native control integration cases, three lease/observation cases and one shipped
  Node containment/permission/memory case. Native tests cover pause persistence,
  unclean restart, wrong workspace, stale instance/creation identity, unrelated
  processes, suspended runtime shutdown (10–15 seconds), and emergency intervention
  during pending shutdown (under five seconds). Responsive control acknowledgement
  was under one second in the tested case.
- Fifteen preparation worker checks passed, including explicit supported formats
  and rejection of the retired parser fallback.
- Actual scientific execution through the native public interface matched complete
  standalone V8 result bytes by hash, Champion and provenance fingerprints for the
  controlled input. Associated and unassociated submissions stayed queued while
  paused. Archived completed results and explanation/history associations survived
  restart; never-started work was not reclassified as interrupted.
- Actual desktop checks passed for Why, No Decision, recent activity, Pause/Resume,
  stopping a waiting activity and isolated Codex setup. Active work progressed
  through Pause while later work waited. After closing the Monitor, all seven
  UI/WebView processes exited; the same runtime continued from round 0 to 184,994.
  The isolated runtime and launcher were then shut down.

| Complete launcher/Monitor/WebView tree, 15.05-second sample | Visible | Minimized |
| --- | ---: | ---: |
| Processes | 8 | 8 |
| CPU, percent of one logical core | 1.142% | 0.104% |
| Summed private memory | 205.6 MiB | 208.0 MiB |
| Summed working set (includes shared pages) | 358.3 MiB | 360.4 MiB |

These are focused observations, not a comparative benchmark or a runtime CPU
measurement. WebView2 has a material fixed memory cost. Polling is cached, bounded,
two seconds while visible and suspended while hidden/minimized; scientific artifact
reads are absent from normal polling. Broader sampling remains 8E/8H.

The actual UI initially exposed a missing Tauri detail-command permission that
native-only checks had missed. The bridge manifest/allowlist was corrected,
an automated cross-layer consistency check added, and the desktop retested.
The failed capture remains under ignored `target/phase8d/why-bridge-failure.png`.
The restricted test identity also could not initialize an interactive WebView;
running the isolated runtime and UI together under the desktop identity resolved
this without changing security boundaries. Vite's default config bundler hit a
sandbox ancestor-read restriction; the same frontend built with `--configLoader
runner`. No scientific expectation was changed to obtain a pass.

Reproduction: [focused harness](../../tools/phase8d/README.md),
[native controls tests](../../crates/science-desktop-client/tests/operational_controls.rs).
The helper follows the [supported Codex MCP command](https://learn.chatgpt.com/docs/extend/mcp?surface=cli).

## Boundaries

Fresh schema **9**, owner settings **2** and preview-specific workspace/preferences
replace compatibility work. Development releases may require an empty workspace;
older data/configurations and installed software were left untouched. No migration
or cleanup service was added. The accepted stage-efficiency policy is reflected in
[acceptance](ACCEPTANCE.md): broad fault matrices, comparative benchmarking,
cross-provider/model sessions, and actual clean-machine/sign-in installation remain
8E/8F/8G/8H gates. Full scientific regression was not rerun.

No significant unresolved Phase 8D defect or new product decision was identified.
The limited automatic-setup coverage and WebView memory cost are explicit preview
limitations. Stop here for owner review before Phase 8E.

## Actual Monitor screenshots

Controlled synthetic verification data only.

![Monitor activity](screenshots/monitor-activity.png)

![Associated AI explanation](screenshots/monitor-decision.png)

![Activity without a Decision](screenshots/monitor-no-decision.png)
