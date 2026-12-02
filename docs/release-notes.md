# TournamentAI 0.2.2-dev.2 — early developer preview

TournamentAI is an experimental local scientific laboratory for Windows x64,
operated through MCP with Desktop Codex as the first supported AI client.
Created by [Shawn Conners](https://shawnconners.com). Original TournamentAI materials
are MIT licensed; third-party components retain their own terms.

This prerelease includes the independent scientific runtime and archive, native
tray and Desktop Monitor, CLI, permissioned MCP adapter and pinned preparation
worker. Accepted computational work can continue after the monitor or AI client
closes. Owner capacity, finite research/source grants and AI-client permissions
remain separate controls.

## Installation and Microsoft components

The installer is unsigned. Windows or browser reputation warnings and policy blocks
are possible; do not disable security protections to install it. Desktop Codex must
be installed and authenticated separately. No TournamentAI account is required.

Setup presents separate Microsoft runtime terms and the required WebView2
SmartScreen/privacy notice before installation. Silent setup requires actual prior
recipient agreement and /ACCEPTMICROSOFT=1; without that assertion it exits 10 before
changing installed software. Full Microsoft terms, dependency notices and the
covered MPL sources are included. Original MIT rights remain separate.

## Exact source and artifact identity

Release tag: v0.2.2-dev.2.

Tested implementation/source commit:
1d7732ea43be2f80a0aa1a6a8e7d8b7b7d5a0439

Source tree: b0aff8f5161d59bb7366015e1aeed1288d53a797.

Windows installer: TournamentAI-0.2.2-dev.2-windows-x64-setup.exe
(347,942,879 bytes), SHA-256:
8f7f7f303b142ff112f2b2ff374b41673ac6819dda2a915359433e03e27f640b

Matching committed-source asset: TournamentAI-0.2.2-dev.2-source.zip, SHA-256:
a69bd660f6870d93d712868466df0fd776b27d82b4b63a9e97e2e35427a06dcb

The tag and source asset identify the exact committed source used for this installer.
The default branch has subsequent README/security/release-documentation changes;
those editorial changes were not rebuilt into the application. The tested installer
and original source ZIP are preserved byte-for-byte. SHA256SUMS.txt covers these
assets and the accompanying publication notes and metadata.

VERIFICATION.json is the original local verification record. Its local-review /
publication-not-yet-authorized status describes when verification was recorded;
the owner subsequently accepted this candidate and authorized this public prerelease.
No historical verification record or build identity was rewritten to imply otherwise.

## Verification and limitations

Local verification passed 165 TypeScript reference tests, 45 native scientific tests,
74 host/archive tests, 17 acquisition tests, 13 preparation parity checks, MCP/SDK
checks and ten actual isolated installer lifecycle checks. All 724 payload identities
and the original Microsoft prerequisite/CRT identities were checked. Complete
scientific output and frozen Player matched the accepted internal reference on the
tested seeded case, excluding timing. This is not evidence of predictive usefulness.

Predictive effectiveness and generalization remain unestablished. Full clean-machine
and missing-WebView2 installation, actual OS sign-in, physical tray gestures, the
real Desktop Codex GUI/model first-user journey, extended unattended operation and
larger/multiple-processor-group hardware remain unverified. Natural rallies can run
for a long time. Optional Python SDK testing was not performed.

The website-to-published-download first-user experience will be conducted separately.
See the repository's installation, scientific methodology and limitations documents.
