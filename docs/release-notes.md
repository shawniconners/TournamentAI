# TournamentAI 0.2.2-dev.2

Proposed initial early developer preview; local owner-review candidate, not published.
Created by [Shawn Conners](https://shawnconners.com). Original materials use MIT;
third-party components retain their terms.

Includes the independent local scientific runtime/archive, native tray, small owner
monitor, CLI, permissioned MCP adapter and pinned preparation worker. Desktop Codex
is the first supported AI client. Owner worker allocation and advisory acquisition
size are separate from finite research/source grants.

This candidate adds a clean-checkout build, exact source commit/tree provenance,
compiler path remapping, readable dependency notices and included MPL source.
Installer compression uses NSIS zlib; no NSIS/LZMA source module is modified.
The internal accepted 0.2.1 installer is preserved separately.

This revision retains the exact Evergreen WebView2 agreement, adds its required
SmartScreen/privacy notice and requires Microsoft component agreement before
installation. Silent setup requires prior recipient agreement and the explicit
`/ACCEPTMICROSOFT=1` assertion; otherwise it exits 10 without changing installed
files. Original TournamentAI materials remain MIT licensed. Release builds select
and record a stable Visual Studio compiler/linker and matching release CRT.

The installer is unsigned. Windows/browser security warnings or blocks are possible.
No scientific effectiveness, arbitrary hardware scaling or long-duration unattended
reliability is established. Full clean-machine/missing-WebView2 installation, actual
OS sign-in, physical tray interaction and the first Desktop Codex GUI/model research
journey remain unverified. See limitations.md for established operational constraints.

The matching installer manifest identifies source commit/tree and SHA-256. Verify
the downloaded asset against SHA256SUMS.txt. Local verification is recorded separately;
no test using an installed developer machine is described as clean-machine acceptance.
The final website-to-published-download first-user journey remains a publication step.
