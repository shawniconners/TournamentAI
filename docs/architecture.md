# Architecture

```text
Any compatible AI client -> stdio MCP adapter --+
Owner CLI and desktop monitor ------+-> same-user Windows named pipe
                                        -> independent Rust runtime
                                           -> local SQLite catalog and immutable artifacts
                                           -> League threads sharing immutable inputs
                                           -> contained preparation, acquisition and Exhibition children
```

The runtime admits and owns accepted work, verifies scientific inputs/results,
enforces CPU leases and essential safeguards, and publishes durable research.
Clients validate responses but do not own scheduling or authoritative scientific state.
The disposable MCP adapter attaches to an explicitly launched runtime; disconnecting
it does not cancel work. Closing the Tauri/WebView2 monitor leaves runtime/tray alive.
The native tray's background path creates no WebView.

`crates/science-host` implements runtime/archive/transport; `science-desktop-client`
and `application-api` provide native client/application operations and the CLI.
`tools/production-mcp` is the supported MCP adapter. Versioned scientific crates
implement Felt, randomness, initialization, reproduction and Micro Leagues. The pinned
`tools/preparation-worker` transforms acquired public files and preserved historical snapshots in a contained child.
`src` and `src-tauri` implement the monitor, owner controls, launcher and tray.

Owner worker capacity is the primary configured resource constraint. Scientific
grants, cumulative work/disclosure allowances and engine acquisition credentials
are removed in Phase 8B.
Reducing capacity drains current holders; queued work waits. Preferred acquisition
bytes are advisory and do not prompt for approval. One acquisition can overlap
another computational category within capacity; League, preparation and Exhibition
remain mutually exclusive. Capacity follows available CPUs in the current Windows
processor-group affinity boundary, not a fixed eight-worker ceiling.

The explicit version-2 MCP connection exposes supported scientific capabilities.
It cannot change owner CPU allocation or pause. Routine monitor observation reads bounded process-local metadata,
does not scan research artifacts and stops while hidden/minimized.

Durable acceptance is distinct from completion. Reuse an operation identity when
an acknowledgement is uncertain; inspect existing research before retrying. Recovery
is explicit. The existing shutdown still refuses accepted running/queued work in 8B. The accepted
ten-second graceful shutdown/forced fallback and persistent pause contract are
later 8C/8D implementation, described in [Phase 8 migration](phase8/MIGRATION.md). No automatic scientific
retry, checkpoint continuation or distributed execution is implemented.
