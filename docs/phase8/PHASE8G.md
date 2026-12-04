# Phase 8G — Local first-user candidate

Prepared December 4, 2026: **0.3.0-dev.1**, Windows 10/11 x64, unsigned.
Candidate source: `f1ec735164881011bfbb3336d456aee2b143579b`.

Installer: `target/artifacts/TournamentAI-0.3.0-dev.1-windows-x64-setup.exe`
(346,834,756 bytes). SHA-256:
`8ab18fe836e1f5dee7aa27359c98de37d838a7a80a48d296e29bac33a4da6dea`.
The same directory contains checksums, source ZIP, installer identity and notes.

Use the installer, open the Control Panel, choose CPU allocation in Settings and
Resume, then use Help → Connect Codex. Open/restart Codex and start a new conversation.
Shut down older TournamentAI and fully quit connected AI apps before setup; locked
files are refused. Current instructions are bundled as GETTING-STARTED.txt and opened
from Help. Existing research is preserved; the preview uses its fresh workspace and
does not migrate previous data/settings. See [installation](../installation.md).

Two first-use obstacles were corrected: installed Codex discovery no longer needs a
PATH entry, and Help opens this candidate's bundled instructions rather than the
older published grant-based setup. Installer wording now says Control Panel; its
standard folder page permits choosing a separate installation when required.

Focused checks passed: optimized normal build and payload identity checks (725 files),
TypeScript/frontend/bridge checks, actual installed-Codex version probe with Codex
absent from PATH, and a fresh-workspace packaged CLI/MCP smoke check (21 tools, schema
10, paused start, CPU allocation, Resume/Pause and shutdown). NSIS packaging and a
read-only archive integrity check succeeded; 7-Zip reported an NSIS parser compatibility
note, so that check is not a claim of complete installer-command interpretation.
Raw logs are in `target/phase8g`; scientific regression was not repeated.

**Candidate preparation is complete; actual human acceptance is pending.** No installer
was executed, no existing research was deleted, no client connection was changed, and
nothing was published or released. Physical installation/tray/sign-in and the genuine
Codex first-user journey remain for the owner. Windows reputation/policy warnings may
apply to the unsigned installer; do not disable security protections. Codex installation,
sign-in and usage are separate prerequisites. Phase 8H has not started.
