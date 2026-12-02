CREATE TABLE authority_grants(id TEXT PRIMARY KEY, policy TEXT NOT NULL, attempts_used INTEGER NOT NULL DEFAULT 0, cycle_units_used INTEGER NOT NULL DEFAULT 0, created_at TEXT NOT NULL DEFAULT(strftime('%Y-%m-%dT%H:%M:%fZ','now')));
CREATE TABLE current_authority(singleton INTEGER PRIMARY KEY CHECK(singleton=1), grant_id TEXT NOT NULL REFERENCES authority_grants(id));
CREATE TABLE attempt_funding(attempt_id TEXT PRIMARY KEY REFERENCES attempts(id), grant_id TEXT NOT NULL REFERENCES authority_grants(id), cycle_units INTEGER NOT NULL);
CREATE INDEX dataset_version_order ON dataset_versions(dataset_id,id);
CREATE INDEX leagues_experiment ON leagues(experiment_id,id);
CREATE INDEX experiments_dataset ON experiments(dataset_version_id,id);
CREATE INDEX champions_order ON champions(id);
PRAGMA user_version=2;
