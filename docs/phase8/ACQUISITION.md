# Complete file acquisition


## Selected direction

Replace paginated source acquisition with **one complete downloadable file per
accepted acquisition**. A fixed, bounded redirect chain may locate the file; it
does not assemble additional data responses. The raw snapshot is the exact final
response-body bytes. Preparation, rather than acquisition, interprets its records.

Support UTF-8 CSV, TSV and a complete JSON array of record objects. JSON support
does not require a JSON pointer, records selector, object-envelope discovery or
page parser. A provider response containing a records array and pagination metadata
is outside the new remote contract. Existing historical JSON inputs remain readable.
New-file preparation must validate the declared narrow format privately before
exposing even structural results.

Publicly accessible scientific data is a permanent principle. TournamentAI attaches
no authentication, manages no acquisition credentials, and offers no arbitrary
user/AI local file import. No replacement import or conversion pathway is provided.

## Why removing pagination helps

The current [contract](../../crates/acquisition-v1/src/contract.rs) defines page,
offset, cursor, JSON-next and HTTP-Link pagination, arbitrary JSON records/metadata
pointers, source routes, query constraints, response contracts and owner grants.
The [worker](../../crates/acquisition-v1/src/worker.rs) parses response JSON,
extracts records, assembles a projection, interprets totals/cursors, rewrites queries
and reconciles page counts. The
[archive](../../crates/science-host/src/archive/acquisition.rs) validates and retains
multi-response manifests, projection identity, charges and credential generations.

The [historical baseline regression](https://github.com/shawniconners/TournamentAI/blob/3c3020de45e1cdcbf1c31dd6c5e0c7431543845c/crates/science-host/src/archive/acquisition/tests.rs)
`owner_response_shape_rejects_omitted_pages_and_data_pointers_without_admission`
shows the coupling: a client-selected pointer could substitute a held-out value
for a public pagination count. Removing every data-selected pointer and every
data-derived acquisition counter removes that particular interpretation mechanism.
Replacing an owner-pinned contract with an AI-pinned equivalent would preserve much
of its complexity and is unnecessary for the selected file workflow.

This does not establish universal blindness. Response lengths, timing, labels,
external knowledge and a publisher's behavior can still convey information. The
claim is that acquisition does not intentionally parse or disclose dataset values,
selected arrays or source-defined numeric counters before partitioning.

## Small scientific interface

The submission carries a durable `operationId`, a definition `version`, a complete
static HTTPS `url`, declared `format`, optional short title, optional independently
supplied expected SHA-256, and optional `decisionId` outside scientific content.
Record retrieval time automatically. Source vintage remains unknown unless
explicitly declared in subsequent scientific provenance. There is no required
Decision, source registration, source grant, query-building DSL, response extraction
contract or preliminary check digest.

Submission validates the definition and commits it before network work. Discovery,
bounded status/history and cancel/explicit retry remain available. An unchanged
operation ID resolves an uncertain acknowledgement; it does not start a second
transfer. Another attempted retrieval has a new attempt identity and preserves the
earlier attempt. The engine does not schedule recurring refreshes or automatic retries.

A URL may contain an ordinary fixed query for a complete export or explicit selection.
The downloader does not synthesize page/cursor parameters or follow `rel=next`.
Repeated manual page requests are not an engine-supported assembly workflow. Each
accepted file retains its own provenance; the instrument cannot infer from URL
syntax that the human's scientific population has been covered.

## Download and publication rules

1. Use a fixed native HTTPS GET to a public domain on port 443. Reject userinfo,
   local/private/reserved addresses, unsupported schemes and ambiguous URL forms.
   Validate DNS answers, pin resolved peers and verify the actual peer; retain
   normal certificate and hostname verification. No proxy, inherited credentials,
   browser session, arbitrary headers, request body or insecure override is exposed.
2. Permit at most **three** redirects, revalidating each destination. Disable
   automatic library redirect following. Redirect locations remain private. Do not
   parse/download redirect bodies as datasets or follow data pagination links.
3. Require final status 200 and identity content encoding. Reject partial/range
   responses, non-identity compression, archive containers and streaming/event
   protocols. ZIP/gzip extraction, resumable ranges and decompression are omitted.
4. Stream through bounded buffers into private staging and content-addressed chunks.
   Check actual storage availability and headroom during transfer, including when
   Content-Length is absent or false. Keep real temporary/output accounting; remove
   cumulative source credits and owner byte quotas. Reject implementation-format
   overflow explicitly rather than truncating or registering a partial snapshot.
5. Apply bounded connection/header/inactivity deadlines so a stalled peer cannot
   hold a worker indefinitely. A continuously progressing finite file has no
   research-duration or cumulative request budget. Publish actual implementation
   limits; do not retain the old whole-download wall allowance under a new name.
6. Validate HTTP message completion and Content-Length when present, finish the
   streaming UTF-8 check, hash all bytes and validate an expected checksum if supplied.
   Atomically register the snapshot only after complete successful transfer and
   storage publication. The snapshot digest equals the final entity-body digest.
7. A failed, cancelled or interrupted transfer creates no preparation-ready snapshot.
   Retain bounded private failure/provenance information and explicitly identify any
   retained partial bytes. Retries begin the whole file again, without mixing byte
   ranges, revisions or partial representations.

The three-redirect limit and protocol/parser bounds are fixed implementation
envelopes with negative tests, not owner policies or scientific spending credits.
The published limits must distinguish acquisition capacity from the smaller
materialized preparation envelope. A large raw file may be stored successfully
and still be unsupported by current preparation; acquisition must not imply otherwise.

## Public observations and private provenance

Public progress is restricted to runtime-measured transferred/staged byte counts,
elapsed time, state and constant diagnostic codes. Acquisition exposes no record
counts, page totals, selected JSON values, raw headers, body excerpts, redirect
locations, continuation tokens or response-derived diagnostic strings.

Keep exact request/final URLs, response metadata needed for provenance, body hashes,
retrieval interval and implementation identity privately. Ordinary monitor labels
omit URL queries. Error messages do not reproduce URLs or response text. Server
labels and downloaded bytes are untrusted data. Dataset bodies never enter the AI
context through acquisition or the generic artifact reader.

Credential-free transport means TournamentAI attaches no credentials. It cannot
prove that a caller-supplied URL has no bearer-like query value or that a remote GET
is harmless. Secret-bearing URLs are outside the supported input contract; private
provenance and safe display/error handling remain necessary even without a Vault.

## Scientific completeness and exposure

**Complete transfer** means that the complete accepted response was received and
archived. It does not mean the publisher returned every requested observation,
an entire population, a historically correct vintage or an atomic provider snapshot.
An endpoint can return a successful, internally truncated file. Hashes and TLS do
not resolve that scientific question.

The AI should prefer documented full exports, retain selection/vintage assumptions
in its Study, and reconcile observation coverage during preparation. Silent sampling,
target-based trimming, private manual concatenation or claiming a single API page
is a complete dataset are not legitimate workarounds. No human validates extraction
contracts, and no source-authorization interface returns under another name.

Retain Practice-only development, precommitted chronological roles/partitions,
boundary purging, immutable finalization, whole evaluation cohorts and conservative
origin/content overlap detection. Identical bytes through another URL do not create
a fresh holdout. Reformatting, revised targets or subsets do not erase known exposure.
External exposure and unauthenticated vintage remain unknown. Scientific failures
after sealed processing do not reopen choices or reveal target diagnostics.

## Removed capabilities and consequences

| Capability | Disposition and consequence |
| --- | --- |
| Page/offset/cursor/next/Link pagination | Remove from new execution. APIs requiring multiple data responses are unsupported; use a documented complete export or another source. |
| JSON pointer extraction and object-envelope discovery | Remove. A whole JSON record array remains supported; nested API envelopes are unsupported. |
| Projection/concatenation and source page reconciliation | Remove acquisition code, manifests and status concepts. Keep exact single-file bytes and scientific preparation reconciliation. |
| Owner source/route/query/response grants and hints | Remove active management and admission. Source justification belongs to scientific provenance and professional judgment. |
| Request/byte/attempt credits and refunds | Remove. Record actual consumption and protect physical resources. |
| Authenticated downloads and engine-managed credentials | Remove permanently. Protected/paid sources and secret-bearing capability URLs are unsupported. |
| Arbitrary user/AI local dataset import | Remove. No file picker, path import, raw upload or compensating handoff. |
| Compression, container extraction, byte resume and recurring retrieval | Omit rather than generalize. No new conversion service or scheduler is introduced. |

Internal storage, controlled test fixtures and verified archive restoration are not
new acquisition pathways. Preserve existing historical datasets under their actual
provenance, including records from sources no longer supported for new retrieval.

## Historical compatibility

Completed v1 acquisitions, original multi-response bodies, projection manifests,
grants and credential-generation metadata remain readable and verifiable. They
are never relabeled as one-file v2 retrievals. A valid existing raw snapshot can
enter supported preparation without redownloading it.

New code must not retain the v1 pagination/credential worker just to execute old
paused requests. Old incomplete paginated acquisitions require a new supported
file acquisition, chosen by the AI under the current objective. Preserve their
attempts and partials as historical incomplete research. See [Migration](MIGRATION.md).
