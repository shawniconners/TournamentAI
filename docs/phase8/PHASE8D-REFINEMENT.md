# Phase 8D — Control Panel refinement

Completed December 4, 2026. Windows x64, 16 logical processors, Rust 1.100.0,
Node 22.19.0. Branch `codex/phase8d-control-panel`, based on `0cdf061`.
Implementation commit: `5b5df34`.
This refines Phase 8D; Phase 8E has not begun. No publishing, packaging, installation
or existing-user-data changes.

The AI is the interface to the science. The **TournamentAI Control Panel** is the
interface to the machine. The compact 540 × 500 window contains only the title,
Settings/Help icons, central runtime status, processor allocation, Pause/Resume and
Shut Down. Settings has CPU allocation and Start with Windows. Help has working
Codex assistance, documentation access and the actual application version.

Removed graphical scientific activity, download/experiment progress, history,
individual cancellation and Decision explanations; their markup, models and styles;
the native detail command and permissions; the 248-line activity tracker/cache;
the 55-line graphical archive-query module; per-operation observation hooks;
paging; and unused archive labels/indexes. Machine status is now a small in-memory
read every five seconds while visible, suspended when hidden/minimized. The
existing Tauri/WebView2 stack is retained.

The tray offers Open Control Panel, Pause, Resume, Shut Down and Stop now. Existing
pause persistence, active-work completion, identity-pinned ten-second shutdown,
emergency termination, contained children and paused restart semantics are retained.
Closing the window leaves the runtime and tray running. There are no graphical
scientific controls or new configurable policies.

## Scientific access and Decisions

No MCP tools were added. Existing tools retain acquisition, preparation, experiments,
evaluation, progress, history, provenance, results/Players, individual cancellation
and retries. Decisions' schema, immutability, contents and scientific independence
are unchanged. One access gap was corrected: existing attempt detail responses now
include their nullable `decisionId` for League, preparation, acquisition and
evaluation attempts. The AI can follow that link with existing `research_get`.
This exposes an existing association without changing the Decision model.

Fresh schema **10** removes the unused graphical fields. The new default workspace
and Control Panel preferences/cache use `preview-10`. Owner settings remain version
2. No previous-data migration or old-interface fallback was added; earlier data and
historical evidence/screenshots remain untouched.

## Targeted verification

- Affected native targets and optimized host/CLI/MCP/Control Panel builds passed;
  TypeScript, frontend build and CPU-bound/native-bridge checks passed.
- **22 Rust checks passed:** four owner-state/archive checks, eight lease tests,
  six Decision tests and four actual native intervention tests. These cover
  draining/category exclusion, persistent pause, completed-result preservation,
  never-started versus interrupted work, Decision identity/immutability,
  stale/wrong/unrelated identities, ten-second fallback and concurrent emergency
  intervention. Two older lease fixtures initially waited indefinitely because
  they assumed unpaused startup; explicitly resuming those fixtures fixed the
  tests without changing runtime policy.
- Actual native execution matched a standalone V8 run's complete result hash and
  Champion/provenance fingerprints for the controlled input. Frozen reference
  code/fixtures were unchanged; comprehensive regression was not rerun.
- Actual MCP discovery confirmed all 19 existing scientific tool categories used
  by the check, with no owner-control tools. It retrieved history, complete-result
  summaries, Player artifact bytes and attempts with/without associated Decisions; cancelled
  an individual attempt; and retrieved live progress at 132,930 of 1,000,000 rounds
  while the Control Panel was paused.
- Actual desktop checks passed for allocation changes/persistence, Pause/Resume,
  shutdown, Codex setup in a temporary client profile preserving unrelated keys,
  documentation handoff and all three views. After window close, all seven UI/
  WebView processes exited and the same scientific attempt advanced from 179,202
  to 201,554 rounds. Its isolated runtime was then shut down.

Two focused 15-second samples of the eight-process launcher/Control Panel/WebView
tree, excluding the scientific runtime and children, measured **0.208% / 0.415% of
one logical core** visible/minimized and **187.8 / 184.0 MiB private memory**.
These are short observations, including normal Windows variability, not a
comparative benchmark. WebView2's fixed memory cost remains. An initial sample that
included a launcher-owned runtime was corrected by excluding that entire subtree.

The automation helper did not expose a targetable Windows tray surface. Menu
wiring was reviewed and its underlying native actions tested; physical tray clicks,
actual Windows sign-in and clean-machine installation remain Phase 8G acceptance.
No significant implementation issue or new product decision remains. Stop before
Phase 8E for owner review.

Reproduce with the [focused harness](../../tools/phase8d/README.md).

## Actual screenshots

Controlled verification workspace and client profile only.

![Main Control Panel](screenshots/control-panel-main.png)

![Settings](screenshots/control-panel-settings.png)

![Help](screenshots/control-panel-help.png)
