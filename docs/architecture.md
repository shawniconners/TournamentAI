# Architecture

```text
Desktop Codex -> stdio MCP adapter --+
Owner CLI and desktop monitor ------+-> same-user Windows named pipe
                                        -> independent Rust runtime
                                           -> local SQLite catalog and immutable artifacts
                                           -> League threads sharing immutable inputs
                                           -> contained preparation, acquisition and Exhibition children
```

The runtime admits and owns accepted work, verifies scientific inputs/results,
accounts for finite grants and computational leases, and publishes durable research.
Clients validate responses but do not own scheduling or authoritative scientific state.
The disposable MCP adapter attaches to an explicitly launched runtime; disconnecting
it does not cancel work. Closing the Tauri/WebView2 monitor leaves runtime/tray alive.
The native tray's background path creates no WebView.

`crates/science-host` implements runtime/archive/transport; `science-desktop-client`
and `application-api` provide native client/application operations and the CLI.
`tools/production-mcp` is the supported MCP adapter. Versioned scientific crates
implement Felt, randomness, initialization, reproduction and Micro Leagues. The pinned
`tools/preparation-worker` transforms approved raw inputs in a contained child.
`src` and `src-tauri` implement the monitor, owner controls, launcher and tray.

Owner worker capacity is enforced independently of finite scientific/source grants.
Reducing capacity drains current holders; queued work waits. Preferred acquisition
bytes are advisory and do not prompt for approval. One acquisition can overlap
another computational category within capacity; League, preparation and Exhibition
remain mutually exclusive. Capacity follows available CPUs in the current Windows
processor-group affinity boundary, not a fixed eight-worker ceiling.

MCP permissions separately gate operation, artifact access, Practice disclosure,
evaluation results and remote acquisition. They cannot change owner capacity or
replenish grants. Routine monitor observation reads bounded process-local metadata,
does not scan research artifacts and stops while hidden/minimized.

Durable acceptance is distinct from completion. Reuse an operation identity when
an acknowledgement is uncertain; inspect existing research before retrying. Recovery
is explicit. Shutdown refuses accepted running/queued work. No automatic scientific
retry, checkpoint continuation or distributed execution is implemented.
