# Phase 8B: Separate Safeguards from Authority

**Complete and verified in the development checkout. Stop for review before Phase 8C.**

Verified runtime source: `01d007729b4c0fa26edef6eb1598d74094753818`, branch
`codex/phase8b-safeguards`, based on published public commit
`3c3020de45e1cdcbf1c31dd6c5e0c7431543845c`. The public GitHub repository is the
canonical development origin. Changes are local commits; nothing was pushed,
published, packaged as a release or installed over the existing application.

The accepted [contract](CONTRACT.md), [acquisition principle](ACQUISITION.md),
[acceptance criteria](ACCEPTANCE.md), [development policy superseding migration](DEVELOPMENT-POLICY.md) and
[intervention contract](INTERVENTION.md) incorporate the owner's product decisions.

## Removed

| Mechanism | Result |
| --- | --- |
| Scientific authority and grants | No active League funding, preparation execution/definition allowances, evaluation credits, spending/refunds, replenishment or exploratory authority switches. New work needs no grant. |
| Disclosure permissions and cumulative allowances | No separate operation/artifact/Practice/evaluation/acquisition switches, tool filtering or cumulative Practice-view/sample credits. Scientific exposure protection remains independent. |
| Acquisition authorization machinery | No source grants, credentials/Vault lookup, authenticated download support, route/query authorization contracts, pagination, JSON pointers, selected records, projections or page assembly. |
| Alternate data handoff | No arbitrary local dataset import through MCP, CLI, Monitor or the normal native protocol. No replacement picker or conversion/import service. Read-only historical cache access, internal preparation and verified archive restoration remain. |
| Acquisition check ceremony | Submit a strict whole-file definition directly; no mandatory preliminary check digest. Preparation/evaluation scientific revision checks remain. |
| Administrative interfaces | Removed grant editors, permission reports, owner grant/credential commands and native authority mutation variants. They were not moved to another everyday screen. |
| Competing pool requests | Experiment and recovery specifications no longer request worker pools. Owner CPU allocation governs runtime leases. Legacy bulk/pool probes are explicit verification fixtures, unavailable in normal builds. |
| Cumulative resource budgets | Removed owner memory/storage quotas and per-attempt CPU/wall spending allowances. Progressing computation has no inherited research-duration budget. |
| Manual terminal unloading | Safely archived terminal League state is released automatically. Results remain available from the archive. |

The host dependency graph uses the smaller `file-acquisition` crate and does not
link the historical `acquisition-v1` worker or credential backend. Historical source
and verification evidence remain preserved. New grant references are null; passive
historical tables/columns do not create active authority.

## Retained, and why

Scientific versions, exact seeds, numeric/RNG order, immutable inputs, chronology,
role locks, boundary purging, exposure history, first-use seals, complete evaluation
cohorts and nonadaptive sealed failures protect scientific interpretation. Removing
authorization does not turn repeated or exploratory use into blind validation.

Operation identity, replay/conflict detection, atomic publication, independent
artifact hashing, exclusive archive ownership, backup/restore and implementation
preservation protect reproducibility and recovery. Exact download bytes, complete
source provenance and retrieval timestamps remain archived. URLs, selected raw
response headers and bodies stay private; source coverage and external exposure
remain explicitly unverified/unknown.

Shared CPU leases enforce the owner's allocation. Bounded queues, parser/output
envelopes, actual disk/RAM checks, real reservations, headroom, contained children,
strict public HTTPS/TLS/DNS/peer validation and stalled-I/O limits protect the
machine and runtime. They fail explicitly without silently changing scientific
intent. See the [limits and reasons](LIMITS.md).

Cancellation now reaches long rallies, initialization/diversity and reproduction.
It is operational interruption rather than a Felt error that awards a point.
Contained preparation, acquisition and evaluation workers retain cancellation and
child-process cleanup. Completed publication is verified before live results are
released.

## Verification

The [machine-readable evidence](evidence/8b-verification.json) records commands/log
digests, binary hashes, source identity and results:

- **60 native tests**, **7 acquisition tests**, **47 scientific/control tests** and
  **3 native-client tests** passed. Two pre-existing extended private-rally/performance
  tests remain explicitly ignored; they are not represented as newly executed.
- **165 reference parity tests** and **15 preparation-worker checks** passed,
  including exact/one-below materialization and output boundaries and the distinction
  between new flat JSON files and historical JSON parsing.
- Optimized host/CLI/MCP builds, desktop compilation, frontend type checking/build,
  monitor model checks and warnings-as-errors lint checks passed.
- A real version-2 MCP session acquired a complete public daily birth-count CSV,
  prepared and froze three stages, completed Leagues, evaluated a whole Exhibition
  cohort and verified the archive, with no grants or permission switches.
- The same session rejected old connection descriptors/switches, canceled both
  running and never-started work, then made a fresh retry with the original League,
  input and setup hashes. No checkpoint or partial Champion was published.
- **20 successive four-seed experiments (80 Leagues)** completed without manual
  unload. All results remained retrievable; live terminal jobs/results/batches
  returned to zero rather than accumulating to the old batch limit.
- Historical preservation passed: **1,238 protected files**, **210 indexed evidence
  entries**, **55 binaries**, **7 pointers**, **396 source files**, and all **626
  entries across seven historical indexes**. These sets overlap. No protected
  historical bytes changed.

Earlier verification attempts exposed an inconsistent public CSV and a sealed
scientific validation failure. Those records were preserved. The test selected a
different supported public source; no source was repaired through local import and
no failed seal was reopened. This verifies software operation, not predictive merit.

## Findings and contract adjustments

The full workflow caught and corrected an obsolete required `workers` field in
recovery, inconsistent generated Hopper UUIDs, and reservation release that could
exceed an acquisition attempt's own reservation. Acquisition publication also
rechecks cancellation inside its transaction. A later-retrieval format lookup could also reinterpret existing bytes. Format is now bound to the immutable raw manifest; conflicting new format labels are rejected and historical manifests retain their original parsing contract. Regression tests cover both cases.

These fixes preserve scientific
inputs and strengthen the intended operational contract.

Two technical assignments differ from the original 8A proposal:

1. Fresh Phase 8B catalogs use schema 7. Adding Decisions in reviewed Phase 8C must
   advance to **schema 8**, migrating schemas 1–7, rather than silently changing the
   meaning of persisted schema 7. No production migration is implemented here.
2. Scientific preparation remains **`predictive-preparation-v2`** because its
   chronology/numerical methodology is unchanged. Native/research interface v2 and
   `file-acquisition-v2` provenance distinguish the new admission/file rules, instead
   of introducing the previously proposed admission-only preparation-v3 label.

No further product authorization decision is required for the completed 8B scope.
These assignments are explicit for the owner's review before proceeding.

## Boundary for the next phase

Phase 8C has not begun. Decisions, production migration, safe retirement of existing
installation credentials/configuration, persistent pause, ten-second graceful
shutdown/forced fallback, paused restart, supported client reconnection and the
full Monitor redesign remain their assigned later work. The old advisory acquisition
preference remains pending settings/UI migration; it does not constrain acquisition.

Existing installed runtimes and research were untouched. Old catalogs are refused
without migration or scientific writes. Earlier Phase 7 distribution evidence is
preserved; its remaining ordinary-user acceptance continues in 8D and 8F–8H.
The broader hostile-network, installation and extended-operation matrices are not
claimed complete by this Phase 8B result.
