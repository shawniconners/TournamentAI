# TournamentAI

**An open-source scientific laboratory that AI agents can operate.**

This unreleased development branch records [Phase 8F actual AI behavior](docs/phase8/PHASE8F.md),
following [Phase 8E verification](docs/phase8/PHASE8E.md).
The owner has [accepted actual first-user use of 0.3.0-dev.1](docs/phase8/PHASE8G.md).
**Development releases may require a new empty workspace.** Previous user-data,
archive and configuration compatibility is not supported; existing data is never
deleted to initialize a new version. See [development policy](docs/phase8/DEVELOPMENT-POLICY.md).
New acquisition uses complete public HTTPS files only. Scientific grants,
credentials and arbitrary local imports are removed. The published installer below
remains the earlier baseline. The compact Control Panel, persistent pause and bounded
shutdown are implemented and verified locally. A small real Codex investigation and
fresh-conversation recovery are documented with their limitations. Clean-machine
installation scenarios remain known limitations; extended operation remains the Phase 8H gate.

Created by [Shawn Conners](https://shawnconners.com).

## Imagine having your own research laboratory

Suppose you wanted to investigate whether electricity demand, agricultural production, financial markets or some other measurable phenomenon could be predicted more accurately.

Instead of collecting the data, configuring machine-learning software and conducting every experiment yourself, what if you could simply discuss the problem with an AI?

The AI could investigate data sources, develop a scientific methodology, direct experiments and help interpret the results.

Meanwhile, an independent computational environment on your computer could perform the actual scientific work, accumulating research over time.

TournamentAI is an attempt to make that possible.

## A different kind of evolutionary computation

At the heart of TournamentAI is an experimental evolutionary computation engine.

Rather than prescribing the structure of a predictive model, TournamentAI evolves executable programs through competition, reproduction and mutation.

The competitive mechanism is inspired by tennis. Programs compete over sequential data, with successful programs surviving and producing descendants.

TournamentAI's Micro Leagues explore evolutionary depth rather than large populations. Each maintains just two competing programs, potentially evolving through millions of generations of competition and reproduction.

The resulting Champions are executable programs that can be preserved, examined and evaluated against held-out data.

Whether this approach offers meaningful advantages over established machine-learning methods remains an open scientific question.

## Designed for AI to operate and humans to govern

TournamentAI separates three responsibilities:

- **The human** establishes research objectives, delegation and CPU allocation.
- **The AI** contributes reasoning, investigation, experimental design and interpretation.
- **TournamentAI** acquires public scientific data and prepares it, executes experiments and preserves scientific results.

AI agents communicate with TournamentAI through the Model Context Protocol (MCP).

The scientific runtime operates independently of the AI and does not require ongoing language-model inference to conduct evolutionary experiments.

Close your AI conversation. Close the Control Panel. Accepted computational work can continue.

Your research archives remain on your computer.

## What you can do today

The current implementation supports:

- Complete public-file scientific acquisition (CSV, TSV and flat JSON records).
- AI-directed, deterministic data preparation.
- Independently evolving computational Leagues.
- Preservation of complete Champion programs.
- Held-out scientific evaluation.
- Persistent local research archives.
- Owner-controlled computational capacity.
- Independent machine control through a compact Control Panel.

TournamentAI is intended to become an environment for sustained scientific investigation rather than simply a tool for running isolated experiments.

## Getting started

TournamentAI is free and open source. No TournamentAI account is required.

The initial release targets Windows, with Desktop Codex as the first supported AI client. Desktop Codex must be installed and authenticated separately.

1. [Download TournamentAI 0.2.2-dev.2 for Windows x64](https://github.com/shawniconners/TournamentAI/releases/download/v0.2.2-dev.2/TournamentAI-0.2.2-dev.2-windows-x64-setup.exe) and install it.
2. Establish your computational preferences and permissions in the Desktop Monitor.
3. Follow the Monitor's instructions to connect Desktop Codex.
4. Start a conversation about something you would like to investigate.

[Installation and connection instructions](docs/installation.md)

## Development status

TournamentAI is an **early developer preview**.

Its scientific engine and operational architecture have undergone extensive development testing. However, predictive effectiveness, full clean-machine installation, the first-user experience, extended unattended operation and larger hardware configurations require further investigation.

The Windows installer is currently unsigned.

Feedback, independent verification and thoughtful criticism are welcome.

## Documentation

- [Architecture](docs/architecture.md)
- [Scientific methodology and verification](docs/science.md)
- [Build and development instructions](docs/development.md)
- [Installation and Desktop Codex integration](docs/installation.md)
- [Known limitations](docs/limitations.md)
- [Release notes](docs/release-notes.md)
- [Contributing](CONTRIBUTING.md)
- [Security reporting](SECURITY.md)

## Follow the research

I'm documenting TournamentAI's development, experiments and architectural decisions in [Fieldnotes](https://shawnconners.com/fieldnotes).

I'm particularly interested in connecting with people working in evolutionary computation, scientific computing, local-first software and AI-agent architectures.

## License

TournamentAI's original materials are released under the [MIT license](LICENSE).

Copyright (c) 2026 Shawn Conners.

[Third-party licenses and notices](THIRD-PARTY-NOTICES.md) and [reference provenance](docs/ownership.md) are documented separately.
