# Development release policy

Accepted December 3, 2026, superseding the Phase 8A/8B migration plan.

Until the owner explicitly designates TournamentAI stable, a development release
may require a **new empty workspace**. No production migrations, previous archive
schema readers, old configuration translation or compatibility interfaces are
required. An incompatible workspace must be refused clearly and left intact.
Do not reset it, delete it or silently reinterpret its schema. New workspace
selection must be understandable in the Phase 8D/8G first-user experience.

Phase 8C creates schema 8 directly. It removes the unused grant tables, grant
links, artifact quota and acquisition credential-generation column, the old schema
scripts, migration stub and launcher shim. Historical versions remain in Git and
the private evidence archive. They need no migration into current storage.
Existing installed data and credentials are not modified by this development work;
the new runtime has no credential acquisition pathway. Do not build an installed
credential/configuration migration or cleanup service.

The original Phase 8D created schema 9 with graphical activity labels/indexes.
The Control Panel refinement removes those unused fields and creates schema 10
directly, using `research/preview-10` and Control Panel preferences/cache `preview-10`.
Decisions and their scientific associations are unchanged.
Owner settings remain version 2. Previous locations remain untouched. No prior-schema
migration, old settings reader or client descriptor translator is added.

Same-version persistence, archive verification, backup/restore, operation replay
and interrupted-work semantics remain reliability requirements. They do not imply
cross-version compatibility. Internal storage, controlled fixtures and restoration
are not local dataset import interfaces. Scientific reference bytes and frozen
fixtures remain unchanged, with current scientific correctness verified normally.

For each implementation stage, compile affected targets and verify changed
behavior and affected science. Reuse earlier evidence without repeatedly auditing
unchanged components or historical indexes. Keep the implementation report concise.
Full scientific/security/regression verification belongs to Phase 8E and release
gates. Preserve failed test findings and their corrections in the stage report.

## Work eliminated from the remaining plan

- Schema 1–7 migration matrices, backup/transaction/header migration fault
  injection, downgrade/rollback transformation and old research remapping.
- Historical grant readers, old receipt translation, retired acquisition recovery,
  legacy raw parser fallback and obsolete protocol/command compatibility shims.
- Translation of old CPU/pause/settings and prior client connection descriptors.
  Current supported setup must still preserve unrelated client settings.
- Upgrade/install acceptance that depends on carrying prior user data forward.
  Test a fresh workspace and prove existing files are untouched instead.
- Repeating full science parity and historical evidence audits at every stage.

Phase 8D removed the remaining obsolete monitor/settings/client dependencies and
legacy raw metadata/parser fallback. Focused visible/minimized measurements replace
repeated historical-baseline benchmarking at this stage; broader resource and fault
matrices remain later verification work. Phase 8E
still verifies deterministic science, exposure safeguards, network/security
boundaries, archive integrity and runtime containment comprehensively. Phase 8F
still tests actual AI interoperability; Phase 8G covers real first-user installation;
Phase 8H retains extended operation. None is closed by Phase 8D.
