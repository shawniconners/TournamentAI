# Retained execution safeguards

These are implementation, security and physical boundaries, not research grants.
They do not accumulate across completed research. The owner configures CPU slots;
the runtime enforces shared leases across League, preparation, Exhibition and
acquisition. A decrease drains existing holders and prevents new excess leases.

| Boundary | Current implementation and reason | Verification |
| --- | --- | --- |
| CPU slots | Positive integer through the supported processor-group affinity; no fixed worker ceiling. Slots describe concurrent computation, not CPU percentage. | Resource suite: capacity one, intermediate/high capacities, mixed categories, waiting cancellation, live decrease/increase and draining. |
| Pending work | 256 live League jobs / four live batches; four pending preparation and Exhibition tasks; eight pending acquisitions; one download at a time. Bounds simultaneous retained state and category implementations. | Admission/queue tests; 20 successive four-seed experiments release terminal state automatically and preserve all results. Acquisition ninth admission fails until a pending slot is released. |
| Native/MCP frames | Native control 64 KiB; research request/reply 24 KiB; bounded artifact/history reads. Protects IPC and client memory. | Native framing, schema, artifact integrity and MCP workflow checks. Retired upload and authority variants fail as unknown variants in normal builds. |
| Native scientific packages | 20 MiB package/artifact and 16 MiB League result envelopes; scientific shape/seed/version bounds remain. No automatic parameter reduction. | Native input/parity, malformed package, publication, result verification and scientific fixture tests. |
| Preparation memory/materialization | 1 GiB contained worker, 64 MiB materialized input, 128 MiB temporary envelope, 256 MiB physical headroom; 200,000 rows, 200 columns, two million input cells; 64 million materialized cells. This is a materialized processor. | Containment/parent-drop tests; worker exact/one-below input, row, column, cell and expansion boundaries; no silent truncation. |
| Preparation expansion | 100,000 generated rows, 200,000 periods, 128 series, 25,000 Balls, 64 KiB cell, 20 MiB individual output artifact. Limits finite expansion and allocation. | Existing transformation/parity and worker Ball, cell-byte, output-artifact and sealed-stage checks. Larger workload and fault matrices continue in 8E/8H. |
| Exhibition | 16 candidates, 25,000 Balls, 20 MiB stage, 64 MiB input, 1 GiB contained process and 256 MiB physical headroom. Bounds a complete cohort in this implementation. | Complete cohort publication, malformed/partial output rejection, seal preservation, operational recovery and real MCP evaluation. |
| Public network | HTTPS domain / port 443, all DNS answers public, pinned and verified actual peer, normal TLS verification, no proxy/authentication/cookies/custom headers. Up to three validated redirects. | URL/private-address/auth-field rejection, redirect boundary tests and real HTTPS acquisition. No private-network test bypass exists in production. |
| Download liveness | DNS/connect 15 seconds; header/read inactivity 60 seconds; parent worker inactivity 90 seconds. Preparation/Exhibition stop if neither CPU nor protocol activity progresses for 90 seconds. Progressing computation has no inherited research-duration allowance. | Stream/worker failure and cancellation tests; CPU accounting and contained-process checks. Timeouts are liveness safeguards, not spending credits. |
| Acquisition representation | URL 8,192 bytes; headers 64 KiB; selected provenance header values 1 KiB each; private manifest 128 KiB; progress frame 8 KiB; 200,000 raw chunks of 4 MiB. Protects bounded metadata/manifests. | URL, stream, manifest overflow, checksum, encoding and header/status boundary tests. Larger raw snapshots can be archived even when materialized preparation is unsupported. |
| Physical storage | Actual free space, real pending output/temporary reservations and headroom (at least 16 MiB; larger category headroom applies). Reservation release is limited to the publishing attempt's own reservation. No owner storage quota remains. | Disk-full/fault publication, orphan registration, partial transfer, cancellation, backup/restore and archive verification tests. |
| Scientific exposure | Chronological role locks, boundary purging, conservative origin overlap, immutable seals, full cohorts and nonadaptive sealed failures. Practice-only reads remain bounded per response, without cumulative disclosure credits. | Exposure/reformat/subset/revised-target tests, preparation parity, failed-seal tests and public-data workflow. |

Unsupported formats, expansion or physical conditions fail explicitly. Acquisition
completion proves receipt of a complete validated response; it does not prove
population coverage, historical availability, source truth or global blindness.
Headers, complete URLs and bodies remain private; ordinary acquisition metadata
exposes measured bytes, hashes, timestamps, constant errors and source origin.

Scientific, hostile-network, archive and intervention checks are recorded in
[Phase 8E](PHASE8E.md). Clean-machine installation and extended operation remain
8G/8H gates. These bounds do not claim support beyond the tested Windows host or
processor group.

A new snapshot's declared public-file format is immutable manifest metadata. A later
retrieval cannot change interpretation of the same bytes; conflicting format labels
fail explicitly. Missing format markers in a current workspace are corrupt and
cannot be relabelled or reported ready. Historical datasets remain with their
historical versions; no compatibility reader or migration is provided. Native
provenance regression tests cover both format conflicts and missing markers.
