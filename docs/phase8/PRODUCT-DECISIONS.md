# Phase 8 accepted product decisions

Accepted December 3, 2026. P1 and P2 are resolved. Publicly accessible scientific
data is a deliberate permanent product principle. Remove authenticated acquisition,
engine-managed credentials, arbitrary user/AI local dataset imports, pagination,
JSON pointers and page assembly. Do not add substitute acquisition paths. Preserve
exact acquired bytes, timestamps, provenance, exposure history and network safeguards.
Historical data remains historical; restore and controlled test fixtures are internal.

Shutdown has ten seconds for graceful stopping, then safely terminates the verified
runtime and its contained children. Close leaves science running; pause prevents
new execution and allows active work to continue. Start paused after shutdown or
an unclean exit. Preserve completed records. Retry interrupted work from original
scientific inputs in a fresh attempt; never-started work remains unstarted.

Use published GitHub source for development, preserving the private archive.
No publication, release or installation is authorized. The owner accepted Phase
8C and authorized Phase 8D. Its [results](PHASE8D.md) are ready for review;
stop before Phase 8E pending owner authorization.

The owner has superseded the earlier migration requirements: this remains an
early preview until explicitly designated stable. Development releases may
require an empty workspace. Do not implement production migrations or retain
previous user-data, archive/configuration or interface compatibility. Existing
user data must remain untouched. Historical source, scientific reference evidence
and frozen fixtures remain development assets.

Phase 8C uses one Decisions table and an optional operation-ledger foreign key.
Decisions are immutable explanations with runtime ID/time, intent, basis,
rationale and optional opaque conversation reference. They are never interpreted
as authority or included in scientific identity. Use focused stage checks;
comprehensive regression/scientific verification belongs to Phase 8E and release
gates. See [Development policy](DEVELOPMENT-POLICY.md).

On December 4 the owner refined Phase 8D: the AI is the scientific interface and
the TournamentAI Control Panel controls the machine. Remove graphical science and
Decision views; retain scientific MCP access and unchanged Decisions. See the
[Control Panel contract](CONTROL-PANEL.md). This authorizes no Phase 8E work.
