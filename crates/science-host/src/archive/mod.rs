//! Durable local research. Scientific artifacts retain their exact original bytes.
mod acquisition;
mod authority;
mod backup;
mod catalog;
mod catalogue;
mod exhibition;
mod implementations;
mod migration;
pub(crate) mod preparation;
mod sessions;
pub use backup::Maintenance;
#[cfg(test)]
mod tests;
use crate::{archive_platform as platform, digest, nonce, package};
use rusqlite::{params, Connection, OpenFlags, OptionalExtension};
use serde_json::{json, Value};
use std::{
    fs::File,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};

pub type Result<T> = std::result::Result<T, &'static str>;
pub const SCHEMA: u32 = 6;
pub const ARTIFACT_FORMAT: u32 = 1;
pub const MAX_PAGE: usize = 100;
/// Conservative tested root budget leaves room for immutable keys, migration
/// snapshots and metadata names. Checked before any workspace creation.
pub fn validate_workspace_layout(root: &Path) -> Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        if root.as_os_str().encode_wide().count() > 800 {
            return Err("workspace_layout_unsupported: use a local drive root of at most 800 UTF-16 units and components of at most 200");
        }
    }
    platform::checked(root).map_err(|_|"workspace_layout_unsupported: use an absolute local drive path with unambiguous components of at most 200 UTF-16 units; reparse points are forbidden")
}
const HEADROOM: u64 = 16 * 1024 * 1024;
pub struct Archive {
    pub root: PathBuf,
    pub id: String,
    _owner: File,
    _identity: platform::IdentityLock,
    db: Mutex<Connection>,
    pub maintenance: AtomicBool,
    fault: Option<String>,
    pub(crate) build: Value,
    implementation: Mutex<Option<String>>,
}
pub struct AcceptedJob {
    pub legacy_job: String,
    pub league: String,
    pub attempt: String,
}
pub struct Accepted {
    pub experiment: String,
    pub jobs: Vec<AcceptedJob>,
    pub replay: bool,
}
pub struct RecoveredJob {
    pub batch: String,
    pub job: String,
    pub attempt: String,
    pub league: String,
    pub metadata: Vec<u8>,
    pub package: Vec<u8>,
    pub replay: bool,
}
fn sql<T>(value: rusqlite::Result<T>) -> Result<T> {
    value.map_err(|e| match e {
        rusqlite::Error::SqliteFailure(e, _) if e.code == rusqlite::ErrorCode::DiskFull => {
            "insufficient_storage"
        }
        _ => "archive_catalog",
    })
}
fn open_catalog(path: &Path, flags: OpenFlags) -> Result<Connection> {
    io(platform::checked(path))?;
    let path = io(std::fs::canonicalize(
        path.parent().ok_or("workspace_path")?,
    ))?
    .join(path.file_name().ok_or("workspace_path")?);
    #[cfg(windows)]
    {
        sql(Connection::open_with_flags_and_vfs(
            path,
            flags,
            "win32-longpath",
        ))
    }
    #[cfg(not(windows))]
    {
        sql(Connection::open_with_flags(path, flags))
    }
}
fn io<T>(value: std::io::Result<T>) -> Result<T> {
    value.map_err(|e| {
        if matches!(e.raw_os_error(), Some(39 | 112)) {
            "insufficient_storage"
        } else {
            "archive_storage"
        }
    })
}
fn encoded(value: &Value) -> Result<Vec<u8>> {
    serde_json::to_vec(value).map_err(|_| "archive_encoding")
}
fn uid() -> Result<String> {
    nonce().map_err(|_| "archive_identity")
}
pub(crate) fn location_key(path: &Path) -> String {
    // Resolve an existing parent before appending a new workspace name, including
    // Windows case, alternate separators, verbatim and short-path aliases.
    let resolved = path
        .ancestors()
        .find_map(|parent| {
            std::fs::canonicalize(parent)
                .ok()
                .map(|base| base.join(path.strip_prefix(parent).unwrap()))
        })
        .unwrap_or_else(|| path.to_path_buf());
    let normalized = resolved
        .components()
        .collect::<PathBuf>()
        .to_string_lossy()
        .replace('/', "\\")
        .to_lowercase();
    normalized
        .strip_prefix("\\\\?\\")
        .unwrap_or(&normalized)
        .trim_end_matches('\\')
        .to_string()
}
fn inside_source_repository(path: &Path) -> bool {
    path.ancestors().any(|p| {
        p.join("crates/science-host/Cargo.toml").is_file() && p.join("package.json").is_file()
    })
}
fn inside(path: &Path, parent: &Path) -> bool {
    let path = location_key(path);
    let parent = location_key(parent);
    path == parent || path.starts_with(&(parent + "\\"))
}
fn parse(bytes: &[u8]) -> Result<Value> {
    serde_json::from_slice(bytes).map_err(|_| "archive_content")
}
fn catalog_schema(path: &Path) -> Result<u32> {
    let mut header = [0u8; 100];
    io(File::open(path).and_then(|mut f| f.read_exact(&mut header)))?;
    let version = u32::from_be_bytes(header[60..64].try_into().unwrap());
    if &header[..16] != b"SQLite format 3\0" || ![1, 2, 3, 4, 5, SCHEMA].contains(&version) {
        return Err("unsupported_storage_schema");
    }
    Ok(version)
}
fn version_check(path: &Path) -> Result<()> {
    if catalog_schema(path)? != SCHEMA {
        return Err("storage_migration_required");
    }
    Ok(())
}
pub fn default_path(namespace: &str) -> Result<PathBuf> {
    if namespace == "desktop-synthetic-v1" {
        Ok(
            PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("workspace_location")?)
                .join("TournamentAI/research/default"),
        )
    } else {
        Ok(std::env::temp_dir()
            .join("TournamentAI-research-tests")
            .join(namespace))
    }
}
pub fn completed_progress(value: &Value) -> Result<tournamentai_micro_league_v2::Progress> {
    let shots = value["shots"]
        .as_str()
        .map(str::to_string)
        .unwrap_or_else(|| value["shots"].to_string())
        .parse::<u128>()
        .map_err(|_| "archive_totals")?;
    let total = value["completed"].as_u64().ok_or("archive_totals")?;
    Ok(tournamentai_micro_league_v2::Progress {
        completed: total,
        total,
        stage: "Completed",
        match_point_index: 0,
        totals: tournamentai_micro_league_v2::Totals {
            matches: value["matches"].as_u64().ok_or("archive_totals")?,
            points: value["points"].as_u64().ok_or("archive_totals")?,
            shots,
            runtime_errors: value["runtimeErrors"].as_u64().ok_or("archive_totals")?,
        },
    })
}
impl Archive {
    pub fn open(root: PathBuf) -> Result<Arc<Self>> {
        Self::open_with_fault(root, None)
    }
    pub fn open_with_fault(root: PathBuf, fault: Option<String>) -> Result<Arc<Self>> {
        validate_workspace_layout(&root)?;
        if inside_source_repository(&root) {
            return Err("workspace_inside_source_repository");
        }
        if root.file_name().is_none() {
            return Err("workspace_location");
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(parent) = exe.parent() {
                if inside(&root, parent) {
                    return Err("workspace_inside_installation");
                }
            }
        }
        if root.is_dir()
            && !root.join("catalog.sqlite").exists()
            && io(std::fs::read_dir(&root))?
                .any(|entry| entry.is_ok_and(|e| e.file_name() != ".owner.lock"))
        {
            return Err("workspace_not_empty");
        }
        io(platform::checked(&root))?;
        if root.join(".restoring").exists() {
            return Err("workspace_restore_incomplete");
        }
        if root.join(".backup").exists() {
            return Err("workspace_backup_requires_restore");
        }
        let owner = platform::owner_lock(&root).map_err(|_| "workspace_owned_or_unavailable")?;
        let database = root.join("catalog.sqlite");
        let existing = database.exists();
        if existing {
            version_check(&database)?;
        }
        let header_path = root.join("workspace.json");
        let header = if header_path.exists() {
            let bytes = io(std::fs::read(&header_path))?;
            if bytes.len() > 65536 {
                return Err("workspace_header");
            }
            Some(parse(&bytes)?)
        } else {
            None
        };
        if header.as_ref().is_some_and(|h| {
            h["workspaceFormat"] != 1
                || h["artifactFormat"] != ARTIFACT_FORMAT
                || (h["catalogSchema"] != SCHEMA && !migration::header_pending(&root, h))
        }) {
            return Err("unsupported_workspace_format");
        }
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
            | if existing {
                OpenFlags::empty()
            } else {
                OpenFlags::SQLITE_OPEN_CREATE
            };
        let db = open_catalog(&database, flags)?;
        sql(db.execute_batch("PRAGMA foreign_keys=ON; PRAGMA synchronous=EXTRA; PRAGMA journal_mode=DELETE; PRAGMA busy_timeout=5000;"))?;
        if !existing {
            let initial = include_str!("schema.sql").replace("COMMIT;", "")
                + include_str!("schema2.sql")
                + include_str!("schema3.sql")
                + include_str!("schema4.sql")
                + include_str!("schema5.sql")
                + include_str!("schema6.sql")
                + "\nCOMMIT;";
            sql(db.execute_batch(&initial))?;
            sql(db.execute(
                "INSERT INTO workspace(id,artifact_limit) VALUES(?1,0)",
                [uid()?],
            ))?;
        }
        let id: String = sql(db.query_row("SELECT id FROM workspace", [], |r| r.get(0)))?;
        if !package::valid_digest(&id) || header.as_ref().is_some_and(|h| h["id"] != id) {
            return Err("workspace_identity");
        }
        let identity = platform::identity_lock(&id).map_err(|_| "workspace_identity_owned")?;
        if header
            .as_ref()
            .is_some_and(|h| h["catalogSchema"] != SCHEMA)
        {
            migration::finish_header(&root, &id)?;
        }
        if header.is_none() {
            let mut file = io(platform::create(&header_path))?;
            io(file.write_all(&encoded(&json!({"workspaceFormat":1,"artifactFormat":ARTIFACT_FORMAT,"catalogSchema":SCHEMA,"id":id}))?))?;
            io(file.sync_all())?;
        }
        for name in ["artifacts", "staging"] {
            io(std::fs::create_dir_all(root.join(name)))?;
        }
        // Exclusive file + identity ownership precedes recovery. Client timeouts never do this.
        sql(db.execute_batch("BEGIN IMMEDIATE; UPDATE attempts SET state='interrupted',error='runtime_terminated' WHERE state IN ('running','stop_requested'); UPDATE attempts SET state='paused' WHERE state='queued'; UPDATE operations SET state='interrupted' WHERE state='working'; COMMIT;"))?;
        sql(db.execute_batch("UPDATE preparation_attempts SET state='interrupted',error_class='operational',error='runtime_terminated',reserved_bytes=0,temporary_reserved_bytes=0 WHERE state IN ('running','stop_requested'); UPDATE preparation_attempts SET state='paused' WHERE state='queued';"))?;
        sql(db.execute_batch("UPDATE evaluation_attempts SET state='interrupted',error_class='operational',error='runtime_terminated',reserved_bytes=0,temporary_reserved_bytes=0 WHERE state IN ('running','stop_requested'); UPDATE evaluation_attempts SET state='paused' WHERE state='queued';"))?;
        // Acquisition staging remains reserved until explicitly archived/retried.
        sql(db.execute_batch("INSERT INTO acquisition_events(run_id,attempt_id,kind,detail) SELECT run_id,id,'interrupted','{\"resourceTail\":\"unknown\",\"partialDataReady\":false}' FROM acquisition_attempts WHERE state IN ('running','stop_requested'); UPDATE acquisition_attempts SET state='interrupted',error='runtime_terminated' WHERE state IN ('running','stop_requested'); UPDATE acquisition_attempts SET state='paused' WHERE state='queued';"))?;
        for item in io(std::fs::read_dir(root.join("staging")))? {
            let item = io(item)?;
            let name = item.file_name();
            let name = name.to_string_lossy();
            if let Some(id) = name.strip_prefix("prep-input-") {
                if package::valid_digest(id) {
                    let known: bool = sql(db.query_row(
                        "SELECT EXISTS(SELECT 1 FROM preparation_attempts WHERE id=?1)",
                        [id],
                        |r| r.get(0),
                    ))?;
                    if known {
                        io(platform::checked(&item.path()))?;
                        if io(item.file_type())?.is_file() {
                            io(std::fs::remove_file(item.path()))?;
                        }
                    }
                }
            }
        }
        let exe = std::env::current_exe()
            .ok()
            .and_then(|p| std::fs::read(p).ok())
            .map(|b| digest(&b));
        Ok(Arc::new(Self {
            root,
            id,
            _owner: owner,
            _identity: identity,
            db: Mutex::new(db),
            maintenance: AtomicBool::new(false),
            fault,
            implementation: Mutex::new(None),
            build: json!({"host":crate::build_info(),"runtimeFoundationRevision":"phase5a-1","executableSha256":exe,"os":std::env::consts::OS,"architecture":std::env::consts::ARCH}),
        }))
    }
    pub fn check_available(&self) -> Result<()> {
        if self.maintenance.load(Ordering::Acquire) {
            Err("archive_maintenance_busy")
        } else {
            Ok(())
        }
    }
    pub fn fault(&self, point: &str) -> Result<()> {
        #[cfg(any(test, feature = "durability-test"))]
        if let Some(fault) = &self.fault {
            if fault == &format!("abort:{point}") {
                std::process::abort();
            }
            if fault == &format!("error:{point}") {
                return Err("injected_publication_failure");
            }
            if fault == "disk_full" {
                return Err("insufficient_storage");
            }
        }
        let _ = (&self.fault, point);
        Ok(())
    }
    fn path(&self, hash: &str) -> Result<PathBuf> {
        if !package::valid_digest(hash) {
            return Err("artifact_reference");
        }
        Ok(self.root.join("artifacts").join(&hash[..2]).join(hash))
    }
    fn capacity(&self, db: &Connection, additional: u64, reserve: i64) -> Result<()> {
        let used: u64 = sql(db.query_row(
            "SELECT COALESCE(SUM(bytes),0) FROM artifacts",
            [],
            |r| r.get::<_, i64>(0).map(|v| v as u64),
        ))?;
        let limit: u64 = sql(
            db.query_row("SELECT artifact_limit FROM workspace", [], |r| {
                r.get::<_, i64>(0).map(|v| v as u64)
            }),
        )?;
        let pending:u64=sql(db.query_row("SELECT COUNT(*) FROM attempts WHERE state IN ('queued','paused','running','stop_requested')",[],|r|r.get::<_,i64>(0).map(|v|v as u64)))?;
        let reservation = pending
            .saturating_mul((2 * package::MAX_RESULT) as u64)
            .saturating_add(sql(db.query_row("SELECT COALESCE(SUM(reserved_bytes),0) FROM preparation_attempts WHERE state IN ('queued','paused','running','stop_requested')",[],|r|r.get::<_,i64>(0)))? as u64)
            .saturating_add(sql(db.query_row("SELECT COALESCE(SUM(reserved_bytes),0) FROM evaluation_attempts WHERE state IN ('queued','paused','running','stop_requested')",[],|r|r.get::<_,u64>(0)))?)
            .saturating_add(sql(db.query_row("SELECT COALESCE(SUM(reserved_bytes),0) FROM acquisition_attempts",[],|r|r.get::<_,u64>(0)))?)
            .saturating_add_signed(reserve);
        if limit > 0 && used.saturating_add(additional).saturating_add(reservation) > limit {
            return Err("insufficient_storage");
        }
        let temporary:u64=sql(db.query_row("SELECT COALESCE(SUM(temporary_reserved_bytes),0) FROM (SELECT temporary_reserved_bytes FROM preparation_attempts WHERE state IN ('queued','paused','running','stop_requested') UNION ALL SELECT temporary_reserved_bytes FROM evaluation_attempts WHERE state IN ('queued','paused','running','stop_requested') UNION ALL SELECT temporary_reserved_bytes FROM acquisition_attempts)",[],|r|r.get(0)))?;
        let preparation_headroom:u64=sql(db.query_row("SELECT COALESCE(MAX(COALESCE(json_extract(policy,'$.physicalHeadroomBytes'),json_extract(policy,'$.limits.physicalHeadroomBytes'))),0) FROM (SELECT policy FROM preparation_attempts WHERE state IN ('queued','paused','running','stop_requested') UNION ALL SELECT policy FROM evaluation_attempts WHERE state IN ('queued','paused','running','stop_requested') UNION ALL SELECT policy FROM acquisition_attempts WHERE reserved_bytes+temporary_reserved_bytes>0)",[],|r|r.get(0)))?;
        if io(platform::free(&self.root))?
            < additional
                .saturating_add(reservation)
                .saturating_add(temporary)
                .saturating_add(HEADROOM.max(preparation_headroom))
        {
            return Err("insufficient_storage");
        }
        Ok(())
    }
    fn put(&self, db: &Connection, bytes: &[u8], kind: &str) -> Result<String> {
        self.put_with_credit(db, bytes, kind, 0)
    }
    fn put_with_credit(
        &self,
        db: &Connection,
        bytes: &[u8],
        kind: &str,
        credit: i64,
    ) -> Result<String> {
        if bytes.is_empty() || bytes.len() > package::MAX_PACKAGE {
            return Err("artifact_limit");
        }
        let hash = digest(bytes);
        let path = self.path(&hash)?;
        if path.exists() {
            if self.read_hash(&hash)? != bytes {
                return Err("artifact_corrupt");
            }
            let registered: bool = sql(db.query_row(
                "SELECT EXISTS(SELECT 1 FROM artifacts WHERE hash=?1)",
                [&hash],
                |r| r.get(0),
            ))?;
            if !registered {
                // An interrupted publication can leave correct bytes outside
                // the catalog. Registering them still consumes artifact quota.
                self.capacity(db, bytes.len() as u64, credit)?;
            }
        } else {
            self.capacity(db, bytes.len() as u64, credit)?;
            self.fault("before_artifact")?;
            io(std::fs::create_dir_all(path.parent().unwrap()))?;
            let staging = self.root.join("staging").join(uid()?);
            let mut file = io(platform::create(&staging))?;
            io(file.write_all(bytes))?;
            io(file.sync_all())?;
            drop(file);
            self.fault("before_artifact_publish")?;
            io(platform::publish(&staging, &path))?;
            self.fault("after_artifact_publish")?;
        }
        sql(db.execute(
            "INSERT OR IGNORE INTO artifacts(hash,bytes,kind,format) VALUES(?1,?2,?3,1)",
            params![hash, bytes.len() as i64, kind],
        ))?;
        Ok(hash)
    }
    pub fn read_hash(&self, hash: &str) -> Result<Vec<u8>> {
        let path = self.path(hash)?;
        io(platform::checked(&path))?;
        let length = std::fs::metadata(&path)
            .map_err(|_| "artifact_missing")?
            .len();
        if length == 0 || length > package::MAX_PACKAGE as u64 {
            return Err("artifact_corrupt");
        }
        let bytes = std::fs::read(path).map_err(|_| "artifact_missing")?;
        if digest(&bytes) != hash {
            return Err("artifact_corrupt");
        }
        Ok(bytes)
    }
    fn lookup(db: &Connection, key: &str, commitment: &str) -> Result<Option<Value>> {
        let row: Option<(String, String)> = sql(db
            .query_row(
                "SELECT commitment,outcome FROM operations WHERE id=?1",
                [key],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional())?;
        match row {
            Some((old, body)) if old == commitment => parse(body.as_bytes()).map(Some),
            Some(_) => Err("request_conflict"),
            None => Ok(None),
        }
    }
    pub fn request(&self, key: &str, commitment: &str) -> Result<Option<Value>> {
        self.check_available()?;
        Self::lookup(&self.db.lock().unwrap(), key, commitment)
    }
    pub fn operation(&self, key: &str) -> Result<Value> {
        self.check_available()?;
        let db = self.db.lock().unwrap();
        let row: Option<(String, String, String)> = sql(db
            .query_row(
                "SELECT kind,state,outcome FROM operations WHERE id=?1",
                [key],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional())?;
        let (kind, state, outcome) = row.ok_or("unknown_operation")?;
        Ok(json!({"operation":key,"kind":kind,"state":state,"outcome":parse(outcome.as_bytes())?}))
    }
    pub fn info(&self) -> Value {
        json!({"workspaceId":self.id,"path":self.root,"catalogSchema":SCHEMA,"artifactFormat":ARTIFACT_FORMAT,"maintenance":self.maintenance.load(Ordering::Acquire),"durable":true})
    }
    pub fn set_limit(&self, bytes: u64) -> Result<()> {
        self.check_available()?;
        let db = self.db.lock().unwrap();
        self.capacity(&db, 0, 0)?;
        if bytes > i64::MAX as u64 {
            return Err("storage_limit");
        }
        let used: u64 = sql(db.query_row(
            "SELECT COALESCE(SUM(bytes),0) FROM artifacts",
            [],
            |r| r.get::<_, i64>(0).map(|v| v as u64),
        ))?;
        let pending:i64=sql(db.query_row("SELECT COUNT(*) FROM attempts WHERE state IN ('queued','paused','running','stop_requested')",[],|r|r.get(0)))?;
        let other_reserved:u64=sql(db.query_row("SELECT COALESCE(SUM(reserved_bytes),0) FROM (SELECT reserved_bytes FROM preparation_attempts WHERE state IN ('queued','paused','running','stop_requested') UNION ALL SELECT reserved_bytes FROM evaluation_attempts WHERE state IN ('queued','paused','running','stop_requested') UNION ALL SELECT reserved_bytes FROM acquisition_attempts)",[],|r|r.get(0)))?;
        if bytes != 0
            && bytes
                < used.saturating_add(
                    (pending as u64)
                        .saturating_mul((2 * package::MAX_RESULT) as u64)
                        .saturating_add(other_reserved),
                )
        {
            return Err("storage_limit_below_reservations");
        }
        sql(db.execute("UPDATE workspace SET artifact_limit=?1", [bytes as i64]))?;
        Ok(())
    }
}
