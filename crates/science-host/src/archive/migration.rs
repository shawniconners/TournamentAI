use super::*;
pub(super) fn header_pending(root: &Path, header: &Value) -> bool {
    let marker = std::fs::read(root.join("schema6-migration.json"))
        .ok()
        .filter(|b| b.len() <= 65536)
        .and_then(|b| parse(&b).ok());
    marker.is_some_and(|m| {
        m["to"] == SCHEMA
            && m["from"] == header["catalogSchema"]
            && m["workspaceId"] == header["id"]
    })
}
pub(super) fn finish_header(root: &Path, id: &str) -> Result<()> {
    let bytes = encoded(
        &json!({"workspaceFormat":1,"artifactFormat":ARTIFACT_FORMAT,"catalogSchema":SCHEMA,"id":id}),
    )?;
    let temporary = root.join(format!("workspace-header-{}.tmp", uid()?));
    let mut file = io(platform::create(&temporary))?;
    io(file.write_all(&bytes))?;
    io(file.sync_all())?;
    drop(file);
    io(platform::replace_metadata(
        &temporary,
        &root.join("workspace.json"),
    ))?;
    Ok(())
}
impl Archive {
    /// Explicit offline runtime mode. Never invoked by an adapter or ordinary open.
    pub fn migrate(root: PathBuf) -> Result<Value> {
        Self::migrate_with_fault(root, None)
    }
    pub fn migrate_with_fault(root: PathBuf, fault: Option<&str>) -> Result<Value> {
        if fault.is_some() && !cfg!(any(test, feature = "durability-test")) {
            return Err("migration_fault_unsupported");
        }
        validate_workspace_layout(&root)?;
        if inside_source_repository(&root) {
            return Err("workspace_inside_source_repository");
        }
        if root.file_name().is_none() {
            return Err("workspace_location");
        }
        if let Ok(exe) = std::env::current_exe() {
            if exe.parent().is_some_and(|p| inside(&root, p)) {
                return Err("workspace_inside_installation");
            }
        }

        if root.join(".backup").exists() || root.join(".restoring").exists() {
            return Err("migration_source");
        }
        let _owner = platform::owner_lock(&root).map_err(|_| "workspace_owned_or_unavailable")?;
        let schema = catalog_schema(&root.join("catalog.sqlite"))?;
        let original_header = io(std::fs::read(root.join("workspace.json")))?;
        if original_header.len() > 65536 {
            return Err("workspace_header");
        }
        let header = parse(&original_header)?;
        if header["artifactFormat"] != ARTIFACT_FORMAT || header["workspaceFormat"] != 1 {
            return Err("workspace_header");
        }
        let id = header["id"]
            .as_str()
            .filter(|s| package::valid_digest(s))
            .ok_or("workspace_identity")?;
        let _identity = platform::identity_lock(id).map_err(|_| "workspace_identity_owned")?;
        if schema == SCHEMA {
            if header["catalogSchema"] != SCHEMA && !header_pending(&root, &header) {
                return Err("workspace_header");
            }
            let check = open_catalog(
                &root.join("catalog.sqlite"),
                OpenFlags::SQLITE_OPEN_READ_ONLY,
            )?;
            let catalog_id: String =
                sql(check.query_row("SELECT id FROM workspace", [], |r| r.get(0)))?;
            if catalog_id != id {
                return Err("workspace_identity");
            }
            if header["catalogSchema"] != SCHEMA {
                finish_header(&root, id)?;
            }
            return Ok(json!({"workspaceId":id,"catalogSchema":SCHEMA,"alreadyCurrent":true}));
        }
        let prior_pending = (schema == 5
            && [1, 2, 3, 4].iter().any(|n| header["catalogSchema"] == *n)
            && std::fs::read(root.join("schema5-migration.json"))
                .ok()
                .and_then(|b| parse(&b).ok())
                .is_some_and(|m| {
                    m["workspaceId"] == id && m["from"] == header["catalogSchema"] && m["to"] == 5
                }))
            || (schema == 4
                && [1, 2, 3].iter().any(|n| header["catalogSchema"] == *n)
                && std::fs::read(root.join("schema4-migration.json"))
                    .ok()
                    .and_then(|b| parse(&b).ok())
                    .is_some_and(|m| {
                        m["workspaceId"] == id
                            && m["from"] == header["catalogSchema"]
                            && m["to"] == 4
                    }))
            || (schema == 2
                && header["catalogSchema"] == 1
                && std::fs::read(root.join("schema2-migration.json"))
                    .ok()
                    .and_then(|b| parse(&b).ok())
                    .is_some_and(|m| m["workspaceId"] == id && m["from"] == 1 && m["to"] == 2))
            || (schema == 3
                && [1, 2].iter().any(|n| header["catalogSchema"] == *n)
                && std::fs::read(root.join("schema3-migration.json"))
                    .ok()
                    .and_then(|b| parse(&b).ok())
                    .is_some_and(|m| {
                        m["workspaceId"] == id
                            && m["from"] == header["catalogSchema"]
                            && m["to"] == 3
                    }));
        if (header["catalogSchema"] != schema && !prior_pending)
            || header["artifactFormat"] != ARTIFACT_FORMAT
            || header["workspaceFormat"] != 1
        {
            return Err("workspace_header");
        }
        let mut db = open_catalog(
            &root.join("catalog.sqlite"),
            OpenFlags::SQLITE_OPEN_READ_WRITE,
        )?;
        sql(db.execute_batch("PRAGMA synchronous=EXTRA; PRAGMA foreign_keys=ON;"))?;
        let integrity: String = sql(db.query_row("PRAGMA integrity_check", [], |r| r.get(0)))?;
        let database_id: String = sql(db.query_row("SELECT id FROM workspace", [], |r| r.get(0)))?;
        if integrity != "ok" || database_id != id {
            return Err("archive_catalog_corrupt");
        }
        let backup = root.join(format!("schema-{schema}-backups")).join(uid()?);
        io(std::fs::create_dir_all(&backup))?;
        let mut copy = open_catalog(
            &backup.join("catalog.sqlite"),
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE,
        )?;
        {
            let snapshot = sql(rusqlite::backup::Backup::new(&db, &mut copy))?;
            sql(snapshot.run_to_completion(128, std::time::Duration::from_millis(1), None))?;
        }
        drop(copy);
        let file = io(std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(backup.join("catalog.sqlite")))?;
        io(file.sync_all())?;
        let mut previous = io(platform::create(&backup.join("workspace.json")))?;
        io(previous.write_all(&original_header))?;
        io(previous.sync_all())?;
        {
            // Publish the marker atomically. A torn marker from an uncommitted
            // attempt is replaced only after a new complete backup exists.
            let temporary = root.join(format!("migration-marker-{}.tmp", uid()?));
            let mut marker = io(platform::create(&temporary))?;
            io(marker.write_all(&encoded(&json!({"from":header["catalogSchema"],"catalogFrom":schema,"to":SCHEMA,"workspaceId":id,"backup":backup.strip_prefix(&root).map_err(|_|"migration_path")?}))?))?;
            io(marker.sync_all())?;
            drop(marker);
            io(platform::replace_metadata(
                &temporary,
                &root.join("schema6-migration.json"),
            ))?;
        }
        let tx = sql(db.transaction())?;
        if schema == 1 {
            sql(tx.execute_batch(include_str!("schema2.sql")))?;
        }
        if schema < 3 {
            sql(tx.execute_batch(include_str!("schema3.sql")))?;
        }
        if schema < 4 {
            sql(tx.execute_batch(include_str!("schema4.sql")))?;
        }
        if schema < 5 {
            sql(tx.execute_batch(include_str!("schema5.sql")))?;
        }
        sql(tx.execute_batch(include_str!("schema6.sql")))?;
        if fault == Some("before_commit") {
            return Err("injected_migration_failure");
        }
        sql(tx.commit())?;
        if fault == Some("after_commit") {
            return Err("injected_migration_failure");
        }
        finish_header(&root, id)?;
        Ok(
            json!({"workspaceId":id,"catalogSchema":SCHEMA,"migratedFrom":schema,"backup":backup,"scientificArtifactsRewritten":false}),
        )
    }
}
