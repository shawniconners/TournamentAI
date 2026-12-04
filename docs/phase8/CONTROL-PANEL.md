# TournamentAI Control Panel

Accepted December 4, 2026, refining Phase 8D. This supersedes the earlier Desktop
Monitor design. **The AI is the interface to the science. The Control Panel is
the interface to the machine.**

The main window contains only the TournamentAI title, Settings and Help icons,
central runtime status, allocated logical-processor count, Pause/Resume and Shut
Down. Runtime uncertainty is shown honestly. Allocation is the owner's concurrency
setting, not measured utilization. Generous spacing and a compact window make this
a purposeful system utility.

Settings contains only CPU allocation and Start with Windows. Help contains AI
connection assistance, documentation access and version information. Retain the
working Codex helper and preserve unrelated client settings. Configuration readiness
never claims that an AI is working. The engine remains provider-neutral.

The system tray opens the Control Panel and provides Pause, Resume, Shut Down and
emergency Stop now. Closing the window leaves science running. The
[intervention contract](INTERVENTION.md) still governs persistent pause, graceful
shutdown, verified emergency termination, contained children and paused restart.
Individual scientific cancellation belongs to MCP.

Remove graphical activity/progress/history, individual attempt controls, Decisions,
AI explanations and resource-consumption displays, together with their frontend,
native commands, detail queries and dedicated observation cache. Machine-status
polling is a small in-memory read every five seconds while visible and stops while
hidden/minimized. Do not read scientific artifacts or histories to maintain this
window. No new technology stack or optimization project is needed.

Scientific operations, live progress, provenance, archived results, history,
artifacts, individual cancellation/retry and immutable Decisions remain available
through existing MCP tools. Existing attempt responses expose their associated
nullable `decisionId`, so a later conversation can retrieve the explanation. No
new scientific tool or Decision interpretation is required.

Use fresh development workspaces; no production migration or compatibility layer.
Preserve previous source, screenshots, scientific reference evidence and existing
user data. See [refinement results](PHASE8D-REFINEMENT.md). Phase 8E remains pending.
