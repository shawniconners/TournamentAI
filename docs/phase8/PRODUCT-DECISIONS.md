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
No publication/release is authorized. Phase 8B alone is authorized for implementation.
