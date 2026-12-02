CREATE TABLE implementations(id TEXT PRIMARY KEY REFERENCES artifacts(hash), executable_hash TEXT NOT NULL, descriptor TEXT NOT NULL,
 created_at TEXT NOT NULL DEFAULT(strftime('%Y-%m-%dT%H:%M:%fZ','now')));
CREATE TABLE attempt_implementations(attempt_id TEXT PRIMARY KEY REFERENCES attempts(id), implementation_id TEXT NOT NULL REFERENCES implementations(id));
CREATE TABLE runtime_sessions(id TEXT PRIMARY KEY, build TEXT NOT NULL, resident INTEGER NOT NULL, started_at TEXT NOT NULL DEFAULT(strftime('%Y-%m-%dT%H:%M:%fZ','now')),
 ended_at TEXT, exit_kind TEXT, uptime_ms INTEGER NOT NULL DEFAULT 0, cpu_user_100ns INTEGER, cpu_kernel_100ns INTEGER, measurement_error TEXT);
PRAGMA user_version=3;
