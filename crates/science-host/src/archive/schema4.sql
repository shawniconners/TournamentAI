CREATE TABLE preparation_grants(id TEXT PRIMARY KEY, policy TEXT NOT NULL, attempts_used INTEGER NOT NULL DEFAULT 0, definitions_used INTEGER NOT NULL DEFAULT 0);
CREATE TABLE preparation_owner(singleton INTEGER PRIMARY KEY CHECK(singleton=1), grant_id TEXT NOT NULL REFERENCES preparation_grants(id));
CREATE TABLE raw_snapshots(id TEXT PRIMARY KEY, manifest_hash TEXT NOT NULL REFERENCES artifacts(hash), bytes INTEGER NOT NULL, filename TEXT NOT NULL,
 created_at TEXT NOT NULL DEFAULT(strftime('%Y-%m-%dT%H:%M:%fZ','now')));
CREATE TABLE preparation_studies(id TEXT PRIMARY KEY, snapshot_id TEXT NOT NULL REFERENCES raw_snapshots(id), revision INTEGER NOT NULL,
 state TEXT NOT NULL, head_hash TEXT NOT NULL REFERENCES artifacts(hash), partition_hash TEXT REFERENCES artifacts(hash),
 structure_hash TEXT REFERENCES artifacts(hash), finalization_hash TEXT REFERENCES artifacts(hash),
 created_at TEXT NOT NULL DEFAULT(strftime('%Y-%m-%dT%H:%M:%fZ','now')));
CREATE TABLE preparation_revisions(study_id TEXT NOT NULL REFERENCES preparation_studies(id), revision INTEGER NOT NULL, definition_hash TEXT NOT NULL REFERENCES artifacts(hash), PRIMARY KEY(study_id,revision));
CREATE TABLE preparation_attempts(id TEXT PRIMARY KEY, study_id TEXT REFERENCES preparation_studies(id), task TEXT NOT NULL,
 operation_key TEXT NOT NULL UNIQUE REFERENCES operations(id), retry_of TEXT REFERENCES preparation_attempts(id),
 grant_id TEXT REFERENCES preparation_grants(id), policy TEXT NOT NULL, arguments TEXT NOT NULL, state TEXT NOT NULL,
 error_class TEXT, error TEXT, result TEXT, measurement TEXT, implementation_id TEXT REFERENCES implementations(id), reserved_bytes INTEGER NOT NULL, temporary_reserved_bytes INTEGER NOT NULL DEFAULT 0,
 created_at TEXT NOT NULL DEFAULT(strftime('%Y-%m-%dT%H:%M:%fZ','now')));
CREATE INDEX preparation_attempt_state ON preparation_attempts(state);
CREATE INDEX preparation_attempt_study ON preparation_attempts(study_id,task,state);
CREATE INDEX preparation_study_snapshot ON preparation_studies(snapshot_id);
CREATE TABLE preparation_disclosures(study_id TEXT PRIMARY KEY REFERENCES preparation_studies(id), snapshot_id TEXT NOT NULL REFERENCES raw_snapshots(id), partition_hash TEXT NOT NULL REFERENCES artifacts(hash), sample_cells INTEGER NOT NULL DEFAULT 0, views TEXT NOT NULL DEFAULT '[]');
CREATE INDEX preparation_disclosure_snapshot ON preparation_disclosures(snapshot_id);
CREATE TABLE preparation_exposure_state(snapshot_id TEXT PRIMARY KEY REFERENCES raw_snapshots(id), roles TEXT NOT NULL, source_rows INTEGER NOT NULL, identity_contract TEXT NOT NULL, ranges_hash TEXT NOT NULL REFERENCES artifacts(hash), sample_cells INTEGER NOT NULL DEFAULT 0, views TEXT NOT NULL DEFAULT '[]');
CREATE TABLE preparation_seals(snapshot_id TEXT PRIMARY KEY REFERENCES raw_snapshots(id), study_id TEXT NOT NULL REFERENCES preparation_studies(id), commitment TEXT NOT NULL, verdict TEXT);
CREATE TABLE preparation_hoppers(id TEXT PRIMARY KEY REFERENCES artifacts(hash), study_id TEXT NOT NULL REFERENCES preparation_studies(id), dataset_version_id TEXT REFERENCES dataset_versions(id), implementation_id TEXT NOT NULL REFERENCES implementations(id));
PRAGMA user_version=4;
