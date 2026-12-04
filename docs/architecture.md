# Architecture

A conversational AI connects through the stdio MCP adapter to an independent local
Rust runtime. The runtime owns accepted work, shares CPU leases across scientific
operations, and publishes durable records into a SQLite catalog and immutable artifacts.
The adapter can disconnect without cancelling accepted computation.

The Control Panel is the interface to the machine: status, CPU allocation, persistent
pause, shutdown, Settings and Help. Scientific interaction, results and Decisions are
accessed through AI conversation. Closing the window leaves runtime/tray work alive;
hidden/minimized status polling stops and the tray creates no WebView.

Scientific operations include public-file acquisition, deterministic preparation,
Micro Leagues and whole-cohort Exhibition evaluation. Contained children enforce
memory, process and affinity boundaries. CPU allocation is the primary owner setting;
parser/queue/storage limits remain safeguards, not cumulative scientific budgets.

Decisions are immutable explanatory records with runtime identity/time, intent, basis,
rationale and optional conversation reference. Operations may reference a Decision;
one Decision may support many operations. The engine does not interpret the text,
and Decision presence has no effect on scientific execution or scientific identity.

Pause prevents new starts while active work can finish. Shutdown persists pause,
requests termination, and allows ten seconds before forced fallback. Shutdown or
unclean exit leads to paused restart. Completed records remain; interrupted experiments
require new attempts with their original scientific specifications, not checkpoints.

Scientific grants, permission switches, cumulative allowances, acquisition credentials,
local dataset imports and graphical scientific administration are absent from the active
product. Acquisition accepts complete public HTTPS files only, with exact-byte retention,
provenance, timestamps and network/exposure protections. No pagination or extraction pointers.

Core code: crates/science-host, versioned scientific crates, tools/production-mcp,
tools/preparation-worker, crates/science-desktop-client and application-api. The src and
src-tauri directories implement the Control Panel, connection assistance and tray.
The interface remains provider-neutral; verified automatic connection assistance targets Codex.
