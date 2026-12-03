# Installation and Desktop Codex

This page describes the published `v0.2.2-dev.2` baseline, including its superseded
grant-based setup. It is retained for that installer. Development releases may require a **new empty workspace** and do not migrate
previous user data or settings. Existing files must remain intact. The Phase 8C development
checkout has no installation/upgrade release; its [new contract](phase8/README.md)
removes that setup. Do not apply old grants or permission flags to the v2 adapter.

Use the versioned Windows x64 installer supplied with the approved release. Verify
its SHA-256 against that release's SHA256SUMS.txt using `Get-FileHash -Algorithm SHA256`.
The developer preview is unsigned; Windows/browser reputation warnings or policy
blocks are possible. Do not disable system security protections to install it.

Setup presents the separate Microsoft runtime terms and requires agreement before
installation. WebView2 includes Microsoft Defender SmartScreen and collects/sends
the end user's information to Microsoft as described in the
[Microsoft Privacy Statement](https://aka.ms/privacy) and
[Edge Privacy Whitepaper](https://learn.microsoft.com/en-us/microsoft-edge/privacy-whitepaper#smartscreen).
WebView2 is serviced separately and may download/install updates. Original
TournamentAI materials remain MIT licensed; see `licenses/Microsoft` in the source
or installed folder for the component agreements and notices. Managed silent setup
requires `/ACCEPTMICROSOFT=1` after actual recipient agreement has been obtained;
without it setup exits 10 before changing installed software.

The installer defaults to `%LOCALAPPDATA%\Programs\TournamentAI` for the current
user, includes its preparation runtime and an offline Microsoft WebView2 prerequisite,
and offers optional Windows sign-in startup. Sign-in startup opens runtime/tray only.
Open the monitor through the shortcut or tray. Closing it releases the UI while work
continues. The tray offers Open Monitor and orderly shutdown, which refuses busy work.

Research defaults to `%LOCALAPPDATA%\TournamentAI\research\default`; owner settings
are separate from replaceable software. Updates/removal preserve research/settings.
Back up and verify important research before manual updates. Close clients and finish
or explicitly cancel accepted work before updating; the installer refuses busy/locked
files. No automatic TournamentAI updater is included.

Install and authenticate Desktop Codex separately under its own terms/access plan.
TournamentAI needs no TournamentAI account, subscription or API key.

1. Start the runtime and open **Connect an AI** in the monitor.
2. Copy its generated MCP TOML into your existing `%USERPROFILE%\.codex\config.toml`
   (or custom Codex home's config). Preserve unrelated settings; replace an existing
   `mcp_servers.tournamentai` table rather than duplicating it.
3. Restart/reconnect the MCP server or Desktop Codex. In a new chat ask:
   “Use TournamentAI to report runtime health, authorized workers, occupied slots
   and preferred acquisition size. Do not change anything.”
4. Inspect capabilities and remaining authority. Configure finite owner grants in
   advanced owner controls/CLI before conducting a small explicitly scoped experiment.
   The AI should check an operation before submission and record its durable identity.

The copied configuration enables research/artifact/Practice/evaluation/acquisition
permissions, bounded by owner grants. Owner capacity remains owner-controlled.
Review returned data before using a cloud AI: local storage does not prevent disclosed
results entering that provider's context. Other AI clients are not acceptance-tested.

The exact ordinary clean-machine, missing-WebView2, OS sign-in and GUI/model first-user
journey remain outstanding. See the release's actual verification record rather than
treating local isolated-profile tests as clean-machine certification.
