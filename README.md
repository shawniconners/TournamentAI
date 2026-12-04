# TournamentAI

**A local scientific laboratory operated through AI conversation.**

TournamentAI combines a deterministic evolutionary computation engine, a persistent
scientific archive and a minimal human Control Panel. Describe a scientific question
to your AI; it can acquire public data, prepare experiments, run evolutionary Leagues
and interpret the resulting programs and held-out comparisons.

Created by [Shawn Conners](https://shawnconners.com). Original materials are [MIT licensed](LICENSE).

## Download and start

**[Download 0.3.0-dev.1 for Windows x64](https://github.com/shawniconners/TournamentAI/releases/download/v0.3.0-dev.1/TournamentAI-0.3.0-dev.1-windows-x64-setup.exe)**

[Release notes and checksums](https://github.com/shawniconners/TournamentAI/releases/tag/v0.3.0-dev.1)

1. If an older TournamentAI is running, shut it down through its tray menu and fully quit Codex and other connected AI apps.
2. Run setup, review the Microsoft runtime terms, and open **TournamentAI Control Panel**.
3. In **Settings**, choose CPU allocation and save. Select **Resume** when ready.
4. In **Help**, select **Connect Codex**. Install and sign in to Codex separately if needed.
5. Open/restart Codex and begin a **new conversation**. Describe a small investigation and ask it to use TournamentAI.

No TournamentAI account, scientific permissions, grants, JSON or command-line setup
is required. Codex access and usage are separate. Setup includes the Microsoft WebView2
prerequisite. [Installation details](docs/installation.md).

For example:

> Use TournamentAI to investigate whether daily minimum temperature can be predicted
> from recent readings better than simple baselines. Keep the first investigation tiny.
> Find suitable public data, discuss consequential choices with me, and explain what
> the results do and do not establish.

## How it works

TournamentAI evolves executable programs through deterministic competition,
reproduction and mutation. Micro Leagues maintain two competing Players, exploring
evolutionary depth. The scientific versions, inputs, seeded choices, complete
Champion programs and results are preserved for reproducibility and scrutiny.
Whether this approach offers predictive advantages remains an open scientific question.

The AI is the interface to the science. Through MCP it can:

- Acquire complete public HTTPS datasets in CSV, TSV or flat JSON-record format.
- Prepare data deterministically with separate chronological scientific roles.
- Run Leagues and compare complete Champion cohorts on held-out data.
- Retrieve persistent scientific records, results and programs across conversations.
- Record optional **Decisions** preserving intent, basis and rationale behind work.

Decisions are immutable AI-recorded explanations, not permissions or verified human
consent. One Decision can support many operations. A later AI conversation can recover
both scientific records and their documented reasoning without relying on chat history.

The human sets objectives, delegates discretion and controls computer use. The AI is
expected to coordinate consequential choices professionally. The engine enforces
scientific integrity, CPU allocation, essential security and physical resource safeguards.

## Independent execution and machine control

Accepted scientific computation belongs to the local runtime and can continue after
Codex ends its turn or disconnects. Closing the Control Panel also leaves work running.
This independence does **not** imply that the AI keeps reasoning or making new choices.

The Control Panel provides status, CPU allocation, Pause/Resume and Shut Down, with
Settings and Help. The tray provides machine controls and emergency Stop now.
Pause prevents new starts while active work can finish. Shutdown stops work and exits;
a later launch starts paused. Interrupted experiments require fresh attempts.

Scientific records stay on your computer. Information retrieved by a cloud AI can
enter that provider's context; local storage does not make the AI conversation local.

## Developer-preview status

**0.3.0-dev.1 is an unsigned Windows 10/11 x64 developer preview.** Windows reputation
warnings or organizational policy blocks are possible; do not disable security protections.
Development releases may require a **fresh workspace**. Previous user-data/configuration
compatibility and production migrations are not provided; existing research is preserved.

Scientific/security checks, an unfamiliar Codex model investigation and actual owner
use support this release. The owner successfully installed, connected Codex, conducted
multiple experiments, used six Decisions and reconstructed an investigation in a fresh
conversation using MCP records. Physical Control Panel/tray controls worked, and a short
independent-computation test passed after Codex ended its turn.

The **72-hour endurance investigation and broader unattended AI reasoning remain
unverified and are deliberately deferred**. Clean-machine/missing-WebView2 installation
and other unsampled installer scenarios remain limitations. Codex is the verified AI
client; universal client/model compatibility, predictive superiority and fully autonomous
multi-day AI reasoning are not claimed. See [known limitations](docs/limitations.md).

## Documentation and participation

- [Installation and Codex connection](docs/installation.md)
- [Architecture](docs/architecture.md)
- [Scientific methodology and verification](docs/science.md)
- [Development and building](docs/development.md)
- [Release notes and provenance](docs/release-notes.md)
- [Contributing](CONTRIBUTING.md) · [Security reporting](SECURITY.md)
- [Third-party notices](THIRD-PARTY-NOTICES.md) · [Reference provenance](docs/ownership.md)

Feedback, independent verification and thoughtful criticism are welcome. Please keep
private datasets, credentials and unrelated logs out of public issues. Follow the
research and development in [Fieldnotes](https://shawnconners.com/fieldnotes).

Copyright (c) 2026 Shawn Conners. Third-party components retain their own licenses.
