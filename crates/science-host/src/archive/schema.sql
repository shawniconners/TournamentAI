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
COMMIT;
