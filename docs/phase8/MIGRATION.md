# Migration and reconnection contract

Phase 8B uses fresh isolated schema-7 development catalogs. It refuses installed
catalog migration with `phase8c_migration_required`; it never stamps a schema-6
catalog with a newer header. There is no Phase 8B deployment or release.

Phase 8C must advance the catalog to schema 8 when adding Decisions. This preserves
the distinction between the persisted Phase 8B format and the later format. Verify
copies of schemas 1–7, including schema-7 research, before any installed upgrade.

The migration must acquire exclusive ownership, verify and back up the complete
old archive, transform tables transactionally, verify preserved scientific bytes,
then atomically publish the new header. Faults at backup, transaction and header
boundaries must be recoverable. Rollback uses the old verified backup and matching
runtime, rather than downgrading a new catalog in place.

Keep historical grants, consumption, policy snapshots, acquisition responses and
credential-generation identifiers as historical facts. New attempts use no grant
or authority selector. Preserve receipt commitments, implementations, exposure
roles, unknown history gaps, seals, event order and every completed scientific
record. No historical explanation or public-data provenance is fabricated.

Completed historical datasets remain usable under their actual provenance.
Retired local imports and v1 acquisition attempts cannot execute through recovery;
incomplete bytes remain private and are not relabeled as ready snapshots. Supported
interrupted work needs a fresh linked attempt with original scientific inputs.
Queued work that never started must remain distinguishable from interruption.

Retire only engine-owned obsolete acquisition secret targets and configuration,
idempotently, after backup and preservation of nonsecret historical metadata.
Do not read/export secret values, delete unrelated credentials or restore secrets
from research backups. Cleanup failure must be reported safely and must never
reactivate the retired acquisition path. Phase 8B removes credential execution;
existing installation cleanup belongs to the explicit migration.

Native and research interfaces select version 2. Old MCP permission switches and
descriptors without `--connection-v2` must fail clearly, never silently gain broad
scientific capability. One-time supported client reconnection and installation
acceptance remain 8C/8D/8G work, including custom client homes and unrelated settings.

CPU intent is preserved and clamped honestly. Persistent pause, ten-second graceful
shutdown with identity-pinned forced fallback, associated child termination and
paused startup after shutdown/unclean exit are accepted requirements for 8C/8D.
They are not claimed as implemented by Phase 8B.

The scientific preparation methodology remains `predictive-preparation-v2` because
its chronological and numerical rules are unchanged. Changed admission is selected
by research/native interface v2; new-file requirements are selected by
`file-acquisition-v2` provenance. Historical JSON parsing is not silently narrowed.
This replaces the earlier proposed admission-only preparation-v3 label.
