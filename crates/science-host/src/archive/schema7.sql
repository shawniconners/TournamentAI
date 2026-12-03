BEGIN IMMEDIATE;
PRAGMA user_version=1;
PRAGMA application_id=1413564723;
CREATE TABLE workspace(id TEXT PRIMARY KEY, artifact_limit INTEGER NOT NULL CHECK(artifact_limit>=0));
CREATE TABLE artifacts(hash TEXT PRIMARY KEY, bytes INTEGER NOT NULL, kind TEXT NOT NULL, format INTEGER NOT NULL);
CREATE TABLE datasets(id TEXT PRIMARY KEY, origin TEXT NOT NULL UNIQUE);
CREATE TABLE dataset_versions(id TEXT PRIMARY KEY, dataset_id TEXT NOT NULL REFERENCES datasets(id), commitment TEXT NOT NULL UNIQUE,
 kind TEXT NOT NULL, manifest_hash TEXT NOT NULL REFERENCES artifacts(hash), practice_hash TEXT NOT NULL REFERENCES artifacts(hash), championship_hash TEXT NOT NULL REFERENCES artifacts(hash), legacy_snapshot TEXT);
CREATE TABLE experiments(id TEXT PRIMARY KEY, legacy_batch TEXT NOT NULL, specification_hash TEXT NOT NULL REFERENCES artifacts(hash), dataset_version_id TEXT NOT NULL REFERENCES dataset_versions(id));
CREATE TABLE leagues(id TEXT PRIMARY KEY, experiment_id TEXT NOT NULL REFERENCES experiments(id), legacy_job TEXT NOT NULL, setup_hash TEXT NOT NULL REFERENCES artifacts(hash));
CREATE TABLE attempts(seq INTEGER PRIMARY KEY AUTOINCREMENT, id TEXT NOT NULL UNIQUE, league_id TEXT NOT NULL REFERENCES leagues(id), operation_id TEXT NOT NULL,
 legacy_job TEXT NOT NULL, input_hash TEXT NOT NULL REFERENCES artifacts(hash), setup_hash TEXT NOT NULL REFERENCES artifacts(hash), state TEXT NOT NULL,
 result_hash TEXT REFERENCES artifacts(hash), champion_id TEXT, error TEXT, retry_of TEXT REFERENCES attempts(id), created_at TEXT NOT NULL DEFAULT(strftime('%Y-%m-%dT%H:%M:%fZ','now')));
CREATE INDEX attempts_league ON attempts(league_id,seq);
CREATE INDEX attempts_state ON attempts(state,seq);
CREATE TABLE champions(id TEXT PRIMARY KEY, attempt_id TEXT NOT NULL UNIQUE REFERENCES attempts(id), player_hash TEXT NOT NULL REFERENCES artifacts(hash), result_hash TEXT NOT NULL REFERENCES artifacts(hash), champion_fingerprint TEXT NOT NULL, provenance_fingerprint TEXT NOT NULL);
CREATE TABLE operations(id TEXT PRIMARY KEY, kind TEXT NOT NULL, commitment TEXT NOT NULL, state TEXT NOT NULL, outcome TEXT NOT NULL);


CREATE TABLE authority_grants(id TEXT PRIMARY KEY, policy TEXT NOT NULL, attempts_used INTEGER NOT NULL DEFAULT 0, cycle_units_used INTEGER NOT NULL DEFAULT 0, created_at TEXT NOT NULL DEFAULT(strftime('%Y-%m-%dT%H:%M:%fZ','now')));
CREATE TABLE attempt_funding(attempt_id TEXT PRIMARY KEY REFERENCES attempts(id), grant_id TEXT REFERENCES authority_grants(id), cycle_units INTEGER NOT NULL);
CREATE INDEX dataset_version_order ON dataset_versions(dataset_id,id);
CREATE INDEX leagues_experiment ON leagues(experiment_id,id);
CREATE INDEX experiments_dataset ON experiments(dataset_version_id,id);
CREATE INDEX champions_order ON champions(id);
PRAGMA user_version=2;

CREATE TABLE implementations(id TEXT PRIMARY KEY REFERENCES artifacts(hash), executable_hash TEXT NOT NULL, descriptor TEXT NOT NULL,
 created_at TEXT NOT NULL DEFAULT(strftime('%Y-%m-%dT%H:%M:%fZ','now')));
CREATE TABLE attempt_implementations(attempt_id TEXT PRIMARY KEY REFERENCES attempts(id), implementation_id TEXT NOT NULL REFERENCES implementations(id));
CREATE TABLE runtime_sessions(id TEXT PRIMARY KEY, build TEXT NOT NULL, resident INTEGER NOT NULL, started_at TEXT NOT NULL DEFAULT(strftime('%Y-%m-%dT%H:%M:%fZ','now')),
 ended_at TEXT, exit_kind TEXT, uptime_ms INTEGER NOT NULL DEFAULT 0, cpu_user_100ns INTEGER, cpu_kernel_100ns INTEGER, measurement_error TEXT);
PRAGMA user_version=3;

CREATE TABLE preparation_grants(id TEXT PRIMARY KEY, policy TEXT NOT NULL, attempts_used INTEGER NOT NULL DEFAULT 0, definitions_used INTEGER NOT NULL DEFAULT 0);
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

CREATE TABLE evaluation_grants(id TEXT PRIMARY KEY, policy TEXT NOT NULL, attempts_used INTEGER NOT NULL DEFAULT 0, work_used INTEGER NOT NULL DEFAULT 0);
CREATE TABLE evaluations(id TEXT PRIMARY KEY REFERENCES artifacts(hash), hopper_id TEXT NOT NULL REFERENCES preparation_hoppers(id), snapshot_id TEXT NOT NULL REFERENCES raw_snapshots(id), exposure TEXT NOT NULL, created_at TEXT NOT NULL DEFAULT(strftime('%Y-%m-%dT%H:%M:%fZ','now')));
CREATE TABLE evaluation_attempts(id TEXT PRIMARY KEY, evaluation_id TEXT NOT NULL REFERENCES evaluations(id), operation_key TEXT NOT NULL UNIQUE REFERENCES operations(id), retry_of TEXT REFERENCES evaluation_attempts(id), grant_id TEXT REFERENCES evaluation_grants(id), policy TEXT NOT NULL, implementation_id TEXT NOT NULL REFERENCES implementations(id), state TEXT NOT NULL, error TEXT, error_class TEXT, result_hash TEXT REFERENCES artifacts(hash), measurement TEXT, reserved_bytes INTEGER NOT NULL, temporary_reserved_bytes INTEGER NOT NULL, created_at TEXT NOT NULL DEFAULT(strftime('%Y-%m-%dT%H:%M:%fZ','now')));
CREATE INDEX evaluation_attempt_state ON evaluation_attempts(state);
CREATE INDEX evaluation_attempt_evaluation ON evaluation_attempts(evaluation_id);
CREATE TABLE evaluation_events(sequence INTEGER PRIMARY KEY, evaluation_id TEXT NOT NULL REFERENCES evaluations(id), attempt_id TEXT REFERENCES evaluation_attempts(id), kind TEXT NOT NULL, detail TEXT NOT NULL, created_at TEXT NOT NULL DEFAULT(strftime('%Y-%m-%dT%H:%M:%fZ','now')));
CREATE TABLE observation_coverage(snapshot_id TEXT PRIMARY KEY REFERENCES raw_snapshots(id), identity_hash TEXT NOT NULL REFERENCES artifacts(hash));
CREATE TABLE observation_history_gaps(snapshot_id TEXT PRIMARY KEY REFERENCES raw_snapshots(id), reason TEXT NOT NULL);
INSERT INTO observation_history_gaps SELECT snapshot_id,'legacy_missing_observation_identity' FROM preparation_exposure_state;
CREATE TABLE observation_roles(snapshot_id TEXT NOT NULL REFERENCES raw_snapshots(id), stage TEXT NOT NULL, origin TEXT NOT NULL, content TEXT NOT NULL, used INTEGER NOT NULL DEFAULT 0, PRIMARY KEY(snapshot_id,stage,origin,content));
CREATE INDEX observation_origin ON observation_roles(origin,used);
CREATE INDEX observation_content ON observation_roles(content,used);
CREATE INDEX preparation_hopper_dataset ON preparation_hoppers(dataset_version_id);
CREATE TABLE evaluation_seals(origin TEXT PRIMARY KEY, evaluation_id TEXT NOT NULL REFERENCES evaluations(id), snapshot_id TEXT NOT NULL REFERENCES raw_snapshots(id));
PRAGMA user_version=5;

CREATE TABLE acquisition_grants(id TEXT PRIMARY KEY, source_id TEXT NOT NULL, policy TEXT NOT NULL, attempts_used INTEGER NOT NULL DEFAULT 0, requests_reserved INTEGER NOT NULL DEFAULT 0, bytes_reserved INTEGER NOT NULL DEFAULT 0);
CREATE TABLE acquisition_runs(id TEXT PRIMARY KEY, source_id TEXT NOT NULL, definition_hash TEXT NOT NULL REFERENCES artifacts(hash), commitment_hash TEXT NOT NULL REFERENCES artifacts(hash), predecessor TEXT REFERENCES acquisition_runs(id), created_at TEXT NOT NULL DEFAULT(strftime('%Y-%m-%dT%H:%M:%fZ','now')));
CREATE TABLE acquisition_attempts(id TEXT PRIMARY KEY, run_id TEXT NOT NULL REFERENCES acquisition_runs(id), operation_key TEXT NOT NULL UNIQUE REFERENCES operations(id), retry_of TEXT REFERENCES acquisition_attempts(id), grant_id TEXT REFERENCES acquisition_grants(id), policy TEXT NOT NULL, implementation_id TEXT NOT NULL REFERENCES implementations(id), credential_generation TEXT, state TEXT NOT NULL, error TEXT, result TEXT, measurement TEXT, progress TEXT NOT NULL DEFAULT '{}', reserved_bytes INTEGER NOT NULL, temporary_reserved_bytes INTEGER NOT NULL, created_at TEXT NOT NULL DEFAULT(strftime('%Y-%m-%dT%H:%M:%fZ','now')));
CREATE INDEX acquisition_attempt_state ON acquisition_attempts(state);
CREATE INDEX acquisition_attempt_run ON acquisition_attempts(run_id);
CREATE TABLE acquisition_responses(attempt_id TEXT NOT NULL REFERENCES acquisition_attempts(id), ordinal INTEGER NOT NULL, manifest_hash TEXT NOT NULL REFERENCES artifacts(hash), public_detail TEXT NOT NULL, PRIMARY KEY(attempt_id,ordinal));
CREATE TABLE acquisition_artifacts(attempt_id TEXT NOT NULL REFERENCES acquisition_attempts(id), hash TEXT NOT NULL REFERENCES artifacts(hash), PRIMARY KEY(attempt_id,hash));
CREATE TABLE acquisition_events(sequence INTEGER PRIMARY KEY, run_id TEXT NOT NULL REFERENCES acquisition_runs(id), attempt_id TEXT REFERENCES acquisition_attempts(id), kind TEXT NOT NULL, detail TEXT NOT NULL, created_at TEXT NOT NULL DEFAULT(strftime('%Y-%m-%dT%H:%M:%fZ','now')));
PRAGMA user_version=6;

PRAGMA user_version=7;
COMMIT;
