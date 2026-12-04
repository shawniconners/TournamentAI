# Desktop Monitor contract

Implemented in [Phase 8D](PHASE8D.md), with actual desktop screenshots and focused
verification. Automatic one-time setup supports Codex in this preview; other
client/provider interoperability remains Phase 8F work.

## An ordinary human experience

The monitor answers three questions: **How much of my computer can this use? What
is it doing? Why is it doing it?** There is one everyday surface. Technical
administration is removed from the product's normal flow, not moved to another
screen, onboarding questionnaire or advanced panel.

| Purpose | Content and controls |
| --- | --- |
| Control | One computational worker setting with a plain explanation; current use and any draining target; Pause/Resume; per-activity Stop; Shutdown; a reachable emergency Stop now; simple sign-in startup preference. |
| Observation | Clear running/paused/stopped/unavailable condition, named activities, data/investigation labels, waiting reason, actual elapsed/transfer/work progress where known, and recent completed or interrupted activity. |
| Understanding | A Why action showing the associated AI-recorded Intent, Basis, Rationale, record time and related activities; or exactly “No Decision recorded.” |

Use labels such as **Computer use**, **Activity**, **Why this is running**, **Pause
new activity**, **Stop**, and **Shut down TournamentAI**. Explain that workers count
concurrent computation, not an exact CPU percentage. Current work can temporarily
exceed a newly lowered target while it finishes; show that plainly. Do not display
fake percentages, estimated completion times for natural rallies, or a connected-AI
claim inferred from configuration alone.

Closing the window leaves background work running. A short static sentence explains
that fact. There is no close confirmation. Shutdown has its own explicit control
and consequence text. While stopping, show requested versus confirmed outcomes and
keep emergency intervention reachable without technical commands.

## Whole interface disposition

The implementation is [src/main.ts](../../src/main.ts),
[monitor-model.ts](../../src/monitor-model.ts),
[native monitor commands](../../src-tauri/src/monitor.rs),
[runtime monitor controls](../../crates/science-host/src/monitor.rs). Historical installed screenshots remain in the private evidence archive.

| Existing content | Target disposition |
| --- | --- |
| Runtime health and activity | Keep, with ordinary wording and honest stale/offline state. |
| Owner-authorized/occupied/available slots and protocol details | Show a compact understandable worker/use statement. Put useful support identifiers in copied diagnostics rather than primary rows. |
| World column | Remove. The implementation supplies null and has no implemented Worlds model. |
| Grant JSON editor, permissions report, finite authority explanations and CLI reference | Remove UI, handlers, Tauri exposure and native grant actions. |
| Acquisition preference with exact bytes/MiB conversion | Remove setting and form complexity. Significant download judgment belongs in collaboration. |
| Connect an AI TOML/config-file instructions | Replace with one-time connection setup using verified supported client mechanisms. No raw MCP configuration or capability choices in everyday use. |
| AI setup status | Distinguish configuration readiness from a currently observed client/active investigation. An idle disconnected AI does not stop accepted work. |
| Startup checkbox | Keep one plain preference. Sign-in obeys persistent pause and does not imply retry/recovery. |
| Raw error strings/problem IDs | Map to useful human descriptions; preserve technical detail in support diagnostics. Never show raw network bodies, secret URLs or stack traces as explanations. |
| Scientific setup/result-analysis pages | Keep outside the monitor. AI collaboration remains the scientific interface. |

User-facing and AI local dataset import is removed. Internal archive restoration
and controlled verification fixtures do not constitute acquisition pathways.

One-time client connection must preserve unrelated configuration and explicitly
establish the new connection contract. A supported helper can perform the necessary
work after the human chooses to connect. A TOML-copy exercise moved to a required
setup screen fails the simplicity criterion. If a client has no supported integration
path, disclose that specific gap before claiming it supported; do not weaken host
policy or make TournamentAI depend on one provider.

## Accountability presentation

Activity names and scope come from recorded metadata and are rendered as untrusted
text. Decisions appear under **AI explanation**, not “approved by you.” Put the
actual recording time beside the explanation. Display unassociated work honestly;
never synthesize a basis from the current chat, a later Decision or a nearby activity.

Use a bounded activity detail/recent-history view within the same surface. It should
remain useful after an operation ends, memory is released or the runtime restarts.
Related activities may share one Decision. This is a small research read, not an
approval dashboard, decision editor or activity-management hierarchy.

Keep routine observation lightweight and based on cached runtime metadata. Include
only labels and Decision references in that cache; fetch explanation/history on
demand. Suspend hidden/minimized polling, preserve explicit stale state, use bounded
pagination and avoid artifact scans. Verify the complete WebView process tree and
runtime overhead. Phase 8D records focused visible/minimized measurements; extended
sampling and large-history stress remain Phase 8E/8H verification.
