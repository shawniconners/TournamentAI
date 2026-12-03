use super::*;
use sha2::{Digest, Sha256};
use std::io::{BufRead, BufReader};
pub struct Maintenance(Arc<Archive>);
impl Drop for Maintenance {
    fn drop(&mut self) {
        self.0.maintenance.store(false, Ordering::Release);
    }
}
fn hash_file(path: &Path) -> Result<String> {
    io(platform::checked(path))?;
    let mut file = io(File::open(path))?;
    let mut hash = Sha256::new();
    let mut buffer = [0u8; 65536];
    loop {
        let n = io(file.read(&mut buffer))?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
    }
    Ok(format!("{:x}", hash.finalize()))
}
fn copy_file(source: &Path, dest: &Path) -> Result<()> {
    io(platform::checked(source))?;
    io(platform::checked(dest))?;
    io(std::fs::create_dir_all(dest.parent().ok_or("backup_path")?))?;
    let mut input = io(File::open(source))?;
    let mut output = io(platform::create(dest))?;
    io(std::io::copy(&mut input, &mut output))?;
    io(output.sync_all())?;
    Ok(())
}
fn entry(path: &str, root: &Path) -> Result<Value> {
    let file = root.join(path);
    Ok(json!({"path":path,"sha256":hash_file(&file)?,"bytes":io(std::fs::metadata(file))?.len()}))
}
fn safe_relative(value: &Value) -> Result<&str> {
    let name = value["path"].as_str().ok_or("backup_manifest")?;
    if matches!(name, "catalog.sqlite" | "workspace.json") {
        return Ok(name);
    }
    let parts: Vec<_> = name.split('/').collect();
    if parts.len() != 3
        || parts[0] != "artifacts"
        || !package::valid_digest(parts[2])
        || parts[1] != &parts[2][..2]
    {
        return Err("backup_path");
    }
    Ok(name)
}
fn index(root: &Path, mut apply: impl FnMut(&Value) -> Result<()>) -> Result<u64> {
    let mut reader = BufReader::new(io(File::open(root.join("files.ndjson")))?);
    let mut line = String::new();
    let mut count = 0;
    loop {
        line.clear();
        let n = io((&mut reader).take(4097).read_line(&mut line))?;
        if n == 0 {
            break;
        }
        if n > 4096 || !line.ends_with('\n') {
            return Err("backup_manifest");
        }
        let value = parse(line.as_bytes())?;
        safe_relative(&value)?;
        apply(&value)?;
        count += 1;
    }
    Ok(count)
}
impl Archive {
    pub fn reserve_maintenance(self: &Arc<Self>) -> Result<Maintenance> {
        if self.preparation_busy()? {
            return Err("preparation_busy");
        }
        self.maintenance
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| "archive_maintenance_busy")?;
        Ok(Maintenance(self.clone()))
    }
    pub fn verify(self: &Arc<Self>) -> Result<Value> {
        let permit = self.reserve_maintenance()?;
        self.verify_reserved(permit)
    }
    pub fn verify_reserved(&self, _maintenance: Maintenance) -> Result<Value> {
        let db = self.db.lock().unwrap();
        let integrity: String = sql(db.query_row("PRAGMA integrity_check", [], |r| r.get(0)))?;
        if integrity != "ok" {
            return Err("archive_catalog_corrupt");
        }
        let foreign_keys: bool = sql(db.prepare("PRAGMA foreign_key_check"))?
            .query([])
            .map_err(|_| "archive_catalog")?
            .next()
            .map_err(|_| "archive_catalog")?
            .is_some();
        if foreign_keys {
            return Err("archive_catalog_corrupt");
        }
        let unknown_formats: i64 = sql(db.query_row(
            "SELECT COUNT(*) FROM artifacts WHERE format!=?1",
            [ARTIFACT_FORMAT],
            |r| r.get(0),
        ))?;
        if unknown_formats != 0 {
            return Err("unsupported_artifact_format");
        }
        let mut statement = sql(db.prepare("SELECT hash FROM artifacts ORDER BY hash"))?;
        let hashes = sql(statement.query_map([], |r| r.get::<_, String>(0)))?;
        let mut count = 0;
        let mut issue_count = 0;
        let mut issues = Vec::new();
        for hash in hashes {
            let hash = sql(hash)?;
            count += 1;
            if let Err(error) = self.read_hash(&hash) {
                issue_count += 1;
                if issues.len() < 100 {
                    issues.push(json!({"hash":hash,"error":error}));
                }
            }
        }
        Ok(
            json!({"workspaceId":self.id,"catalogIntegrity":"ok","artifactCount":count,"issueCount":issue_count,"issues":issues,"complete":issue_count==0,"stagingFiles":io(std::fs::read_dir(self.root.join("staging")))?.count(),"scientificReplayPerformed":false}),
        )
    }
    pub fn backup(self: &Arc<Self>, request: &str, destination: &Path) -> Result<Value> {
        let permit = self.reserve_maintenance()?;
        self.backup_reserved(permit, request, destination)
    }
    pub fn backup_reserved(
        &self,
        _maintenance: Maintenance,
        request: &str,
        destination: &Path,
    ) -> Result<Value> {
        validate_workspace_layout(destination)?;
        if !crate::manager::valid_id(request) || destination.starts_with(&self.root) {
            return Err("backup_path");
        }
        let key = format!("backup:{request}");
        let commitment = digest(destination.to_string_lossy().as_bytes());
        let db = self.db.lock().unwrap();
        if let Some(old) = Self::lookup(&db, &key, &commitment)? {
            let state: String = sql(db.query_row(
                "SELECT state FROM operations WHERE id=?1",
                [&key],
                |r| r.get(0),
            ))?;
            return if state == "completed" {
                Ok(old)
            } else {
                Err("maintenance_interrupted_use_new_request")
            };
        }
        if destination.exists() {
            return Err("backup_destination_exists");
        }
        drop(db);
        // Explicit owner backup preserves interrupted private bodies before the
        // consistent catalog/CAS snapshot. No HTTP requests or scientific replay.
        self.acquisition_flush_partials()?;
        let db = self.db.lock().unwrap();
        let owner = platform::owner_lock(destination).map_err(|_| "backup_destination")?;
        let mut marker = io(platform::create(&destination.join(".backup")))?;
        io(marker.write_all(b"tournamentai-backup-v1"))?;
        io(marker.sync_all())?;
        drop(marker);
        sql(db.execute(
            "INSERT INTO operations(id,kind,commitment,state,outcome) VALUES(?1,'backup',?2,'working','{}')",
            params![key, commitment],
        ))?;
        let result = (|| {
            let mut copy = open_catalog(
                &destination.join("catalog.sqlite"),
                OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE,
            )?;
            {
                let backup = sql(rusqlite::backup::Backup::new(&db, &mut copy))?;
                sql(backup.run_to_completion(128, std::time::Duration::from_millis(1), None))?;
            }
            drop(copy);
            io(std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(destination.join("catalog.sqlite")))?
            .sync_all()
            .map_err(|_| "backup_flush")?;
            copy_file(
                &self.root.join("workspace.json"),
                &destination.join("workspace.json"),
            )?;
            let mut manifest = io(platform::create(&destination.join("files.ndjson")))?;
            let mut count = 0u64;
            for name in ["catalog.sqlite", "workspace.json"] {
                io(writeln!(manifest, "{}", entry(name, destination)?))?;
                count += 1;
            }
            let mut statement = sql(db.prepare("SELECT hash FROM artifacts ORDER BY hash"))?;
            let rows = sql(statement.query_map([], |r| r.get::<_, String>(0)))?;
            for hash in rows {
                let hash = sql(hash)?;
                let source = self.path(&hash)?;
                if hash_file(&source)? != hash {
                    return Err("artifact_corrupt");
                }
                let relative = format!("artifacts/{}/{}", &hash[..2], hash);
                copy_file(&source, &destination.join(&relative))?;
                io(writeln!(manifest, "{}", entry(&relative, destination)?))?;
                count += 1;
            }
            io(manifest.sync_all())?;
            drop(manifest);
            let receipt = json!({"backupFormat":1,"catalogSchema":SCHEMA,"workspaceId":self.id,"files":count,"indexSha256":hash_file(&destination.join("files.ndjson"))?});
            let mut header = io(platform::create(&destination.join("backup.json")))?;
            io(header.write_all(&encoded(&receipt)?))?;
            io(header.sync_all())?;
            Ok(receipt)
        })();
        match result {
            Ok(receipt) => {
                sql(db.execute(
                    "UPDATE operations SET state='completed',outcome=?2 WHERE id=?1",
                    params![key, receipt.to_string()],
                ))?;
                drop(owner);
                Ok(receipt)
            }
            Err(error) => {
                let _ = db.execute(
                    "UPDATE operations SET state='failed',outcome=?2 WHERE id=?1",
                    params![key, json!({"error":error}).to_string()],
                );
                Err(error)
            }
        }
    }
    pub fn restore(
        self: &Arc<Self>,
        request: &str,
        source: &Path,
        destination: &Path,
    ) -> Result<Value> {
        let permit = self.reserve_maintenance()?;
        self.restore_reserved(permit, request, source, destination)
    }
    pub fn restore_reserved(
        &self,
        _maintenance: Maintenance,
        request: &str,
        source: &Path,
        destination: &Path,
    ) -> Result<Value> {
        validate_workspace_layout(source)?;
        validate_workspace_layout(destination)?;
        if !crate::manager::valid_id(request)
            || destination.starts_with(&self.root)
            || destination.starts_with(source)
        {
            return Err("restore_path");
        }
        let key = format!("restore:{request}");
        let commitment =
            digest(format!("{}|{}", source.display(), destination.display()).as_bytes());
        let db = self.db.lock().unwrap();
        if let Some(old) = Self::lookup(&db, &key, &commitment)? {
            let state: String = sql(db.query_row(
                "SELECT state FROM operations WHERE id=?1",
                [&key],
                |r| r.get(0),
            ))?;
            return if state == "completed" {
                Ok(old)
            } else {
                Err("maintenance_interrupted_use_new_request")
            };
        }
        if destination.exists() {
            return Err("restore_destination_exists");
        }
        let header_bytes = io(std::fs::read(source.join("backup.json")))?;
        if header_bytes.len() > 65536 {
            return Err("backup_manifest");
        }
        let header = parse(&header_bytes)?;
        if header["backupFormat"] != 1
            || ![1, 2, 3, 4, 5, SCHEMA as u64]
                .contains(&header["catalogSchema"].as_u64().unwrap_or(0))
        {
            return Err("unsupported_storage_schema");
        }
        if catalog_schema(&source.join("catalog.sqlite"))? as u64
            != header["catalogSchema"].as_u64().ok_or("backup_manifest")?
        {
            return Err("unsupported_storage_schema");
        }
        if header["indexSha256"] != hash_file(&source.join("files.ndjson"))? {
            return Err("backup_manifest");
        }
        let count = index(source, |v| {
            let path = source.join(safe_relative(v)?);
            if v["sha256"] != hash_file(&path)? || v["bytes"] != io(std::fs::metadata(&path))?.len()
            {
                return Err("backup_content_corrupt");
            }
            Ok(())
        })?;
        if header["files"] != count {
            return Err("backup_manifest");
        }
        let workspace_header = parse(&io(std::fs::read(source.join("workspace.json")))?)?;
        if workspace_header["id"] != header["workspaceId"] {
            return Err("workspace_identity");
        }
        sql(db.execute(
            "INSERT INTO operations(id,kind,commitment,state,outcome) VALUES(?1,'restore',?2,'working','{}')",
            params![key, commitment],
        ))?;
        let result = (|| {
            let owner = platform::owner_lock(destination).map_err(|_| "restore_destination")?;
            let mut marker = io(platform::create(&destination.join(".restoring")))?;
            io(marker.write_all(b"restore-incomplete"))?;
            io(marker.sync_all())?;
            drop(marker);
            self.fault("before_restore_copy")?;
            index(source, |v| {
                let relative = safe_relative(v)?;
                copy_file(&source.join(relative), &destination.join(relative))?;
                if hash_file(&destination.join(relative))? != v["sha256"] {
                    return Err("restore_content_corrupt");
                }
                Ok(())
            })?;
            let receipt = json!({"workspaceId":header["workspaceId"],"files":count,"restored":true,"catalogSchema":header["catalogSchema"],"requiresMigration":header["catalogSchema"]!=SCHEMA});
            let mut marker = io(platform::create(&destination.join("restore.json")))?;
            io(marker.write_all(&encoded(&receipt)?))?;
            io(marker.sync_all())?;
            drop(marker);
            io(std::fs::remove_file(destination.join(".restoring")))?;
            drop(owner);
            Ok(receipt)
        })();
        match result {
            Ok(receipt) => {
                sql(db.execute(
                    "UPDATE operations SET state='completed',outcome=?2 WHERE id=?1",
                    params![key, receipt.to_string()],
                ))?;
                Ok(receipt)
            }
            Err(error) => {
                let _ = db.execute(
                    "UPDATE operations SET state='failed',outcome=?2 WHERE id=?1",
                    params![key, json!({"error":error}).to_string()],
                );
                Err(error)
            }
        }
    }
}
