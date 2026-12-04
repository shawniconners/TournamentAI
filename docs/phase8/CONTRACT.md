# Phase 8 architectural contract


## Status and responsibilities

This is the target contract established in Phase 8A on December 3, 2026. It
supersedes Phase 6 policy choices for future Phase 8 development, while preserving
the old implementation and verification records as historical facts. The owner resolved the product choices on December 3, 2026; see
[Product decisions](PRODUCT-DECISIONS.md).

The human sets scientific objectives, delegates investigations, controls the use
of their computer, observes activity and intervenes. The AI designs and conducts
routine scientific work, exercises judgment, coordinates consequential choices
and explains its evidence and uncertainty. TournamentAI performs supported
operations, protects scientific and system integrity, and preserves research and
the AI's recorded explanations.

Publicly accessible scientific data is a permanent product principle. New data
enters only through complete public HTTPS files. Authenticated downloads,
engine-managed credentials and arbitrary user/AI local dataset imports are removed,
with no compensating pathway. Historical datasets, internal storage, archive
restoration and controlled verification fixtures remain distinct.

Broad autonomy covers acquisition, raw snapshot preparation, Studies, Leagues,
evaluations, investigation of results and subsequent work. It does not provide a
shell, arbitrary executable programs, arbitrary filesystem access, credential
discovery, account management or publication to unrelated external systems.

## Development release policy

TournamentAI remains an early developer preview until the owner explicitly
designates it stable. Development releases may require a new empty workspace.
There are no production data migrations or compatibility requirements for prior
catalogues, archives, configurations or user data. Never delete existing user data
to make a new build work. Preserve historical source, scientific reference evidence
and frozen fixtures as development assets. See [Development policy](DEVELOPMENT-POLICY.md).

## Runtime ownership and resource control

The independent Rust runtime remains the owner of accepted scientific work.
MCP, the native client, CLI and Control Panel use that runtime. Closing the Control Panel or AI
connection leaves accepted work running. Observation never starts, upgrades or
restarts the runtime. There is no new service, watchdog or embedded AI scheduler.

The owner configures a positive computational worker count bounded by supported
hardware. This is a hard admission constraint on concurrent computational leases,
not a CPU-percentage, memory, storage or completion-time promise. A reduction
prevents new excess leases and drains existing holders as their activities finish;
the interface shows current use and the lower target until then. Lowering capacity
does not silently cancel accepted science.

The existing conservative category exclusions and one-download concurrency remain
unless verification establishes a concrete reason to change them. A new scheduler
or concurrency framework is outside Phase 8. Human pause is persistent and cannot
be lifted through MCP. [Intervention](INTERVENTION.md) defines the controls.

Remove the acquisition-size preference as an operational setting. The AI should
consider significant downloads in the context of the human's objectives and
delegation. That judgment does not require a configured byte threshold. Startup
preference and human pause remain simple operational controls. There are no
owner-configured memory or storage policies.

## Mechanisms to remove

| Mechanism | Target disposition |
| --- | --- |
| MCP and native operate/artifact/Practice/evaluation/acquisition switches | Remove scientific permission structures, flags, filtering and repeated checks. Connecting the new scientific interface exposes its supported capabilities. |
| League authority and attempt/cycle funding | Remove active policy, grant mutation, admission charges, replenishment and refund logic. Keep planned-work quantities as observations. |
| Preparation allowances | Remove execution/definition credits, cumulative Practice-view/sample budgets and owner-enabled exploratory authority. |
| Evaluation allowances | Remove credits and separate result permission. Preserve exposure qualification, fixed cohorts and complete publication. |
| Acquisition authorization | Remove source grants, approved routes/query declarations, response-pointer contracts, cumulative request/byte credits and pagination. See the narrower file contract. |
| Resource policy objects | Replace mixed owner policy with the few necessary implementation envelopes, physical availability checks and containment. Do not retain the whole object as hidden settings. |
| Per-experiment shared pool workers | Remove the required pool request and busy-time worker conflicts. Scheduling follows owner capacity. |
| Administrative interfaces | Remove grant/permission/budget commands, native action variants, monitor editors and associated status fields, rather than hiding them. |
| Routine terminal unload | Release safely archived terminal live state automatically; the archive remains available without it. |
| Legacy execution compatibility | No previous user-data readers or execution endpoints are required. Preserve historical source/evidence and scientific fixtures outside the current user-data contract. |

Some existing modules combine useful operations with policy. For example,
[the baseline authority module](https://github.com/shawniconners/TournamentAI/blob/3c3020de45e1cdcbf1c31dd6c5e0c7431543845c/crates/science-host/src/archive/authority.rs) also
contains durable operation helpers, and
[preparation/runtime.rs](../../crates/science-host/src/preparation/runtime.rs)
mixes ingestion and credentials with owner policy. Phase 8B retains durable operation helpers in [operations.rs](../../crates/science-host/src/archive/operations.rs) and removes the authority handlers.

## Mechanisms to retain

Retain strict scientific version and shape validation, exact seeds, deterministic
RNG/numeric semantics, immutable prepared inputs and Players, chronological
partitioning, boundary purging, role locks, exposure history, first-use seals,
whole evaluation cohorts and safe scientific failure handling. Exploratory work
is an ordinary capability, with an accurate scientific description of its exposure.

Retain durable operation identity, replay/conflict detection, transactional
acceptance, result verification, atomic publication, archive ownership, backup,
restore, implementation preservation, bounded requests/replies and cancellation.
Validation/check digests for mutable scientific definitions prevent ambiguity;
they do not represent human authorization. Simple file acquisition has no
mandatory preliminary check round trip.

Retain bounded queues, parser/materialization envelopes, overflow checks, physical
memory availability checks, output and temporary reservations, disk headroom,
timeouts for stalled I/O and contained child processes. Their errors identify an
unsupported workload or physical failure without requesting a grant. They never
silently sample, truncate or change scientific parameters to fit.

A safeguard must have a stated scientific, security, physical or implementation
reason and a verification case. Unexplained inherited ceilings and cumulative
credits fail this requirement. Increasing all old grants to enormous values is
not an implementation of this contract.

## Implementation boundaries

The canonical public source has the same authority/monitor interfaces discussed
here. Preserve its publication path fixes identified in the baseline when changing
these areas. The removal audit must cover both normal calls and recovery paths.

| Source area | Required separation |
| --- | --- |
| [MCP adapter](../../tools/production-mcp/src/main.rs), [tool schema](../../crates/science-host/src/research/schema.rs), [native research client](../../crates/science-desktop-client/src/research.rs) | Remove flag parsing, capability filtering, ResearchPermissions/Access booleans and their guide/status language. Keep workspace binding, server instructions, annotations, bounded transport and durable operations. |
| [Operation ledger](../../crates/science-host/src/archive/operations.rs) | Remove authority lookup/set/check, funding checks and charges. Move public_lookup/public_commit/public_get/control_commit into the retained operation ledger. |
| [Preparation archive](../../crates/science-host/src/archive/preparation.rs) and preparation Policy/runtime | Remove policy lookup, execution/definition/disclosure charges and exploratory permission. Retain independently represented roles, exposure, revisions, seals, materialization bounds and supported execution. |
| [Evaluation archive](../../crates/science-host/src/archive/exhibition.rs) and Exhibition Policy/runtime | Remove charge and permission paths. Retain observation history, cohort commitments, exposure calculation and result verification. |
| Acquisition v1 contract/worker, runtime supervisor, archive, and host worker entry point | Replace active download execution with the small file contract. Keep historical decoding separate from execution; no legacy retry route may reach pagination or grants. |
| [Resources](../../crates/science-host/src/resources.rs), owner settings and Manager | Preserve owner leases and category exclusion; add durable pause, remove authority-derived pool limits and worker conflicts, and release verified terminal live state automatically. |
| Protocol/transport, application API/CLI and native monitor commands | Delete grant and research-permission variants; split ingestion from the mixed PreparationOwner dispatcher. Keep identity-pinned owner intervention and supported diagnostic/archive operations. |
| Archive schema/backup | Use one current fresh schema without grant scaffolding or production migrations. Preserve same-version backup/restore and scientific integrity. Preserve old source and evidence in their historical repositories. |
| Control Panel and installation helper | Machine status, CPU allocation, persistent pause, shutdown, tray controls, simple startup and Help only. Science and Decisions stay in MCP; remove graphical observation, detail queries and their cache. See [Control Panel](CONTROL-PANEL.md). |

## Decisions

A Decision contains runtime-assigned `decisionId` and `createdAt`, the three bounded
natural-language strings `intent`, `basis`, `rationale`, and an optional opaque
`originReference`. There are no required classifications or other substantive
fields. Bounds prevent oversized transport/storage objects; they are not a
research allowance.

Use one `decisions` table and a nullable foreign key `operations.decision_id`.
At most one Decision explains each durable operation; many operations can share
one Decision. There is no association table, migration or metadata in scientific
tables. Runtime-assigned recording time uses UTC. Each prose field permits
1–2000 UTF-8 bytes, the optional origin 1–1000; encoded explanation is capped at
10000 bytes so committed records remain retrievable within bounded replies.

Use `tournamentai_decision_record`, `tournamentai_research_get` kind `decision`,
and `tournamentai_research_list` kind `decisions` (bounded summaries). A caller operation
ID makes recording replay-safe while the runtime assigns the Decision ID and time.
Records are immutable through supported interfaces. A correction is a new record
that can explain the earlier record in ordinary text; no revision workflow is added.

Scientific operations may supply `decisionId` outside their scientific specification.
Validate a supplied reference for workspace/data integrity and associate it in the
same acceptance transaction. Include that reference in durable caller-intent
identity, but exclude it and Decision text from scientific digests, RNG, Player
fingerprints and result identity. Omitting it always remains valid. There is no
global current Decision, inferred association, approval state or execution dependency.

The engine does not judge these statements. Show them as **AI-recorded explanations**,
including their actual recording time. An origin reference is client-supplied and
unverified; do not fetch it, import a transcript or infer a model/provider identity.
Render untrusted text safely and open only explicitly supported link schemes.
No record is presented as verified human consent or a tamper-proof audit.

## Professional guidance through MCP

Use the existing initialization instructions, discovery guide and relevant tool
descriptions. Keep the first 512 characters independently useful. The proposed
opening is:

> TournamentAI is a local scientific laboratory. Work as a professional scientist
> with the human: understand the objective, use delegated judgment for routine
> work, and discuss consequential choices. Record consequential Decisions when
> made, distinguishing human agreement, delegation and your own judgment.
> Decisions explain activity; they are optional and never authorize execution.

The remaining guide explains resource consideration, prospective accountability,
scientific integrity, significant findings and changes of direction, privacy,
uncertainty, operation replay, recovery and honest verification claims. Routine
work proceeds under delegation. There is no acknowledgement tool, instruction
compliance gate, mandatory Decision, provider-specific skill dependency or prompt
selection step.

Client behavior varies. Codex documents initialization guidance and a useful first
512 characters; Claude Code documents server instructions under deferred tool
discovery; Gemini CLI documents appending them to system instructions. These are
delivery mechanisms, not a compliance guarantee. Host instructions, tool policies,
context handling and availability still apply. Keep tool annotations truthful;
never label writes as read-only to avoid a client's prompts.

Primary documentation reviewed December 3, 2026:
[OpenAI MCP](https://learn.chatgpt.com/docs/extend/mcp?surface=cli),
[Claude Code MCP](https://code.claude.com/docs/en/mcp#scale-with-mcp-tool-search),
[Gemini CLI MCP](https://geminicli.com/docs/tools/mcp-server/#instructions),
[MCP lifecycle](https://modelcontextprotocol.io/specification/2025-11-25/basic/lifecycle).

## Security and scientific claims

The named pipe is restricted to the local Windows account and rejects remote
clients. This does not isolate hostile code running as that account or authenticate
a distinct human principal. Supported MCP operations do not change owner CPU/pause,
launch arbitrary programs, read arbitrary paths, return credential secrets or
expose sealed raw artifacts. The generic artifact-kind allowlist remains even
after artifact permission switches disappear.

Labels, dataset metadata, Decisions and returned content are untrusted data. Local
storage is not encryption against its owner. Cloud AI disclosure can leave the
machine. HTTPS, hashes and runtime consistency verification do not prove source
truth, historical availability, global blindness or independent caller replay.

The runtime cannot determine whether every public URL serves a scientifically
relevant dataset or whether a remote GET has business consequences. Fixed transport
operations and network checks constrain the interface; professional source choice
remains the AI's responsibility. No natural-language permission evaluator is added.

## Scope of sustained autonomy

Accepted computation can run without a connected model. Continuing scientific
reasoning across days requires a client capable of continuing that investigation.
Phase 8 removes engine administrative interruptions; it does not guarantee model
availability or implement persistent Worlds, live forecasting, external algorithm
execution, distributed science or automatic scientific retries. Preserve existing
honest limitations rather than adding those capabilities to satisfy the phrase
unattended work.
