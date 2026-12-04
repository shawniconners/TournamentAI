//! Durable whole-file acquisition; historical rows are retained without live grants.
use super::*;
use crate::{
    acquisition::{self, Definition, Inspect, Job},
    research::PublicOperation,
};
use sha2::{Digest, Sha256};
impl Archive {
    pub fn acquisition_status(&self) -> Result<Value> {
        Ok(
            json!({"supported":true,"version":acquisition::VERSION,"formats":["csv","tsv","json-records"],"concurrentDownloads":1,"pendingLimit":8,"authentication":false,"localImport":false}),
        )
    }
    pub fn acquisition_admit(&self, op: &PublicOperation, d: &Definition) -> Result<Job> {
        self.check_available()?;
        d.validate()?;
        let mut db = self.db.lock().unwrap();
        let pending:u64=sql(db.query_row("SELECT COUNT(*) FROM acquisition_attempts WHERE state IN ('queued','running','stop_requested')",[],|r|r.get(0)))?;
        if pending >= 8 {
            return Err("acquisition_queue_full");
        }
        self.capacity(&db, crate::preparation::CHUNK as u64, 0)?;
        let implementation = self.preserve_current(&db)?;
        let definition = self.put(
            &db,
            &encoded(&serde_json::to_value(d).map_err(|_| "acquisition_definition")?)?,
            "acquisition-definition-v2",
        )?;
        let commitment=self.put(&db,&encoded(&json!({"version":acquisition::VERSION,"definition":definition,"implementation":implementation}))?,"acquisition-commitment-v2")?;
        let run = uid()?;
        let id = uid()?;
        let source = acquisition::url(&d.url)?.origin().ascii_serialization();
        let tx = sql(db.transaction())?;
        Self::public_commit(
            &tx,
            op,
            &json!({"acquisitionId":run,"attemptId":id,"completionEstablished":false}),
        )?;
        sql(tx.execute("INSERT INTO acquisition_runs(id,source_id,definition_hash,commitment_hash) VALUES(?1,?2,?3,?4)",params![run,source,definition,commitment]))?;
        sql(tx.execute("INSERT INTO acquisition_attempts(id,run_id,operation_key,policy,implementation_id,state,reserved_bytes,temporary_reserved_bytes) VALUES(?1,?2,?3,'{}',?4,'queued',0,0)",params![id,run,op.key(),implementation]))?;
        sql(tx.commit())?;
        Ok(Job {
            id,
            run,
            definition: d.clone(),
            implementation,
            retry_of: None,
        })
    }
    pub fn acquisition_job(&self, id: &str) -> Result<Job> {
        let db = self.db.lock().unwrap();
        let (run,hash,implementation,retry):(String,String,String,Option<String>)=sql(db.query_row("SELECT a.run_id,r.definition_hash,a.implementation_id,a.retry_of FROM acquisition_attempts a JOIN acquisition_runs r ON r.id=a.run_id WHERE a.id=?1",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))))?;
        let value = parse(&self.read_hash(&hash)?)?;
        if value["version"] != acquisition::VERSION {
            return Err("retired_acquisition_protocol");
        }
        let definition: Definition =
            serde_json::from_value(value).map_err(|_| "acquisition_definition")?;
        definition.validate()?;
        Ok(Job {
            id: id.into(),
            run,
            definition,
            implementation,
            retry_of: retry,
        })
    }
    pub fn acquisition_running(&self, job: &Job) -> Result<()> {
        let db = self.db.lock().unwrap();
        let changed = sql(db.execute(
            "UPDATE acquisition_attempts SET state='running' WHERE id=?1 AND state='queued'",
            [&job.id],
        ))?;
        if changed != 1 {
            return Err("cancelled");
        }
        Ok(())
    }
    pub fn acquisition_progress(&self, id: &str, bytes: u64, measurement: &Value) -> Result<()> {
        let db = self.db.lock().unwrap();
        sql(db.execute("UPDATE acquisition_attempts SET reserved_bytes=?2,temporary_reserved_bytes=?2,progress=?3,measurement=?4 WHERE id=?1 AND state='running'",params![id,bytes,json!({"receivedBytes":bytes}).to_string(),measurement.to_string()]))?;
        self.capacity(&db, crate::preparation::CHUNK as u64, 0)
    }
    pub fn acquisition_finish(
        &self,
        job: &Job,
        manifest: Option<Value>,
        measurement: Value,
        mut error: Option<&'static str>,
    ) -> Result<()> {
        let state: String = sql(self.db.lock().unwrap().query_row(
            "SELECT state FROM acquisition_attempts WHERE id=?1",
            [&job.id],
            |r| r.get(0),
        ))?;
        if state == "stop_requested" || state == "stopped" {
            error = Some("cancelled");
        }
        let mut snapshot = None;
        let provenance = manifest
            .as_ref()
            .map(|m| self.acquisition_put(&job.id, &encoded(m)?, "acquisition-private-manifest-v2"))
            .transpose()?;
        if error.is_none() {
            let m = manifest.as_ref().ok_or("acquisition_manifest")?;
            if m["version"] != acquisition::VERSION
                || m["complete"] != true
                || m["body"] != "body.bin"
            {
                error = Some("acquisition_failed");
            } else {
                let count = m["bytes"]
                    .as_u64()
                    .filter(|n| *n > 0)
                    .ok_or("acquisition_manifest")?;
                let sha = m["sha256"]
                    .as_str()
                    .filter(|s| package::valid_digest(s))
                    .ok_or("acquisition_manifest")?;
                let (body, actual, bytes) = self.acquisition_body(
                    &job.id,
                    &self.acquisition_stage(&job.id)?.join("body.bin"),
                    Some(&json!({"bytes":count,"sha256":sha,"publicFileFormat":job.definition.format})),
                )?;
                if actual != sha
                    || bytes != count
                    || job
                        .definition
                        .expected_sha256
                        .as_ref()
                        .is_some_and(|s| s != sha)
                {
                    return Err("acquisition_body_integrity");
                }
                snapshot = Some((body, actual, bytes));
            }
        }
        let mut db = self.db.lock().unwrap();
        let tx = sql(db.transaction())?;
        let now: String = sql(tx.query_row(
            "SELECT strftime('%Y-%m-%dT%H:%M:%fZ','now')",
            [],
            |r| r.get(0),
        ))?;
        // Cancellation can arrive while immutable body chunks are being archived.
        // Recheck inside publication's transaction before registering a snapshot.
        let current: String = sql(tx.query_row(
            "SELECT state FROM acquisition_attempts WHERE id=?1",
            [&job.id],
            |r| r.get(0),
        ))?;
        if matches!(current.as_str(), "stopped" | "stop_requested") {
            error = Some("cancelled");
            snapshot = None;
        }
        let format_conflict = if let Some((_, sha, _)) = &snapshot {
            let previous: Option<String> = sql(tx
                .query_row(
                    "SELECT manifest_hash FROM raw_snapshots WHERE id=?1",
                    [sha],
                    |r| r.get(0),
                )
                .optional())?;
            previous
                .map(|hash| self.read_hash(&hash).and_then(|b| parse(&b)))
                .transpose()?
                .is_some_and(|m| {
                    !m["publicFileFormat"].is_null()
                        && m["publicFileFormat"] != json!(job.definition.format)
                })
        } else {
            false
        };
        if format_conflict {
            error = Some("acquisition_snapshot_format_conflict");
            snapshot = None;
        }
        if let Some((body, sha, bytes)) = &snapshot {
            sql(tx.execute("INSERT OR IGNORE INTO raw_snapshots(id,manifest_hash,bytes,filename) VALUES(?1,?2,?3,?4)",params![sha,body,bytes,job.definition.format.filename()]))?;
        }
        let state = if error.is_none() {
            "completed"
        } else if error == Some("cancelled") {
            "stopped"
        } else {
            "failed"
        };
        let result = json!({"snapshotId":snapshot.as_ref().map(|s|&s.1),"bodySha256":snapshot.as_ref().map(|s|&s.1),"bytes":snapshot.as_ref().map(|s|s.2),"acquiredAt":manifest.as_ref().map(|m|&m["bodyCompletedAtUnixMs"]),"recordedAt":now,"privateProvenanceArtifact":provenance,"completeTransfer":snapshot.is_some(),"scientificCoverage":"unverified","externalExposure":"unknown","sourceOrigin":acquisition::url(&job.definition.url)?.origin().ascii_serialization()});
        sql(tx.execute("UPDATE acquisition_attempts SET state=?2,error=?3,result=?4,measurement=?5,reserved_bytes=0,temporary_reserved_bytes=0 WHERE id=?1",params![job.id,state,error,result.to_string(),measurement.to_string()]))?;
        sql(tx.execute(
            "INSERT INTO acquisition_events(run_id,attempt_id,kind,detail) VALUES(?1,?2,?3,?4)",
            params![
                job.run,
                job.id,
                state,
                json!({"snapshotId":snapshot.as_ref().map(|s|&s.1)}).to_string()
            ],
        ))?;
        sql(tx.commit())?;
        drop(db);
        if snapshot.is_some() {
            self.acquisition_remove_stage(&job.id)?;
        } else {
            self.acquisition_archive_interrupted(&job.id)?;
        }
        Ok(())
    }
    pub fn acquisition_interrupt(&self, id: &str) -> Result<()> {
        sql(self.db.lock().unwrap().execute("UPDATE acquisition_attempts SET state='interrupted',error='publication_failed' WHERE id=?1 AND state IN ('running','stop_requested')",[id]))?;
        Ok(())
    }
    pub fn acquisition_control(
        &self,
        op: &PublicOperation,
        id: &str,
        action: &str,
    ) -> Result<Option<Job>> {
        self.check_available()?;
        let mut db = self.db.lock().unwrap();
        let state: String = sql(db.query_row(
            "SELECT state FROM acquisition_attempts WHERE id=?1",
            [id],
            |r| r.get(0),
        ))?;
        if action == "cancel" {
            let new = if state == "running" || state == "stop_requested" {
                "stop_requested"
            } else if state == "queued" || state == "paused" {
                "stopped"
            } else {
                &state
            };
            let tx = sql(db.transaction())?;
            sql(tx.execute(
                "UPDATE acquisition_attempts SET state=?2 WHERE id=?1",
                params![id, new],
            ))?;
            Self::public_commit(&tx, op, &json!({"attemptId":id,"state":new}))?;
            sql(tx.commit())?;
            return Ok(None);
        }
        drop(db);
        let mut job = self.acquisition_job(id)?;
        {
            let db = self.db.lock().unwrap();
            let pending:u64=sql(db.query_row("SELECT COUNT(*) FROM acquisition_attempts WHERE state IN ('queued','running','stop_requested')",[],|r|r.get(0)))?;
            if pending >= 8 {
                return Err("acquisition_queue_full");
            }
            self.capacity(&db, crate::preparation::CHUNK as u64, 0)?;
            if self.preserve_current(&db)? != job.implementation {
                return Err("acquisition_implementation_changed");
            }
        }

        if action == "start_paused" && state == "paused" {
            let mut db = self.db.lock().unwrap();
            let tx = sql(db.transaction())?;
            sql(tx.execute(
                "UPDATE acquisition_attempts SET state='queued' WHERE id=?1",
                [id],
            ))?;
            Self::public_commit(&tx, op, &json!({"attemptId":id,"activated":true}))?;
            sql(tx.commit())?;
            return Ok(Some(job));
        }
        if action != "retry" || !["failed", "stopped", "interrupted"].contains(&state.as_str()) {
            return Err("acquisition_recovery_state");
        }
        self.acquisition_archive_interrupted(id)?;
        let mut db = self.db.lock().unwrap();
        let fresh = uid()?;
        let tx = sql(db.transaction())?;
        Self::public_commit(&tx, op, &json!({"attemptId":fresh,"retryOf":id}))?;
        sql(tx.execute("INSERT INTO acquisition_attempts(id,run_id,operation_key,retry_of,policy,implementation_id,state,reserved_bytes,temporary_reserved_bytes) VALUES(?1,?2,?3,?4,'{}',?5,'queued',0,0)",params![fresh,job.run,op.key(),id,job.implementation]))?;
        sql(tx.commit())?;
        job.id = fresh;
        job.retry_of = Some(id.into());
        Ok(Some(job))
    }
    pub fn acquisition_attempt(&self, id: &str) -> Result<Value> {
        let db = self.db.lock().unwrap();
        let(row,state,result,measurement,progress,error):(String,String,Option<String>,Option<String>,String,Option<String>)=sql(db.query_row("SELECT run_id,state,result,measurement,progress,error FROM acquisition_attempts WHERE id=?1",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?))))?;
        let decision: Option<String> = sql(db.query_row("SELECT o.decision_id FROM acquisition_attempts a LEFT JOIN operations o ON o.id=a.operation_key WHERE a.id=?1",[id],|r|r.get(0)))?;
        Ok(
            json!({"decisionId":decision,"attemptId":id,"acquisitionId":row,"state":state,"error":error,"result":result.map(|s|parse(s.as_bytes())).transpose()?,"measurement":measurement.map(|s|parse(s.as_bytes())).transpose()?,"progress":parse(progress.as_bytes())?}),
        )
    }
    pub fn acquisition_inspect(&self, q: &Inspect) -> Result<Value> {
        match q.view.as_str() {
            "guide" => return Ok(acquisition::guide()),
            "status" => return self.acquisition_status(),
            "attempt" => return self.acquisition_attempt(q.id.as_deref().ok_or("acquisition_id")?),
            _ => {}
        }
        let limit = q.limit.unwrap_or(10);
        if limit == 0 || limit > 10 {
            return Err("acquisition_page_limit");
        }
        let db = self.db.lock().unwrap();
        let after = q.cursor.as_deref().unwrap_or("");
        let (table,fields)=match q.view.as_str(){"runs"=>("acquisition_runs","json_object('acquisitionId',id,'sourceOrigin',source_id,'createdAt',created_at)"),"attempts"=>("acquisition_attempts","json_object('attemptId',id,'acquisitionId',run_id,'state',state,'createdAt',created_at)"),_=>return Err("acquisition_view")};
        let statement = format!("SELECT id,{fields} FROM {table} WHERE id>?1 ORDER BY id LIMIT ?2");
        let mut stmt = sql(db.prepare(&statement))?;
        let rows = sql(stmt.query_map(params![after, limit + 1], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        }))?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|_| "archive_catalog")?;
        let more = rows.len() > limit;
        let rows = rows.into_iter().take(limit).collect::<Vec<_>>();
        let cursor = rows.last().map(|r| r.0.clone());
        let records = rows
            .into_iter()
            .map(|r| parse(r.1.as_bytes()))
            .collect::<Result<Vec<_>>>()?;
        Ok(json!({"records":records,"nextCursor":if more{cursor}else{None}}))
    }
    pub fn acquisition_archive_interrupted(&self, id: &str) -> Result<()> {
        let dir = self.acquisition_stage(id)?;
        if !dir.is_dir() {
            return Ok(());
        }
        let body = dir.join("body.bin");
        if body.is_file() {
            let (manifest, sha, bytes) = self.acquisition_body(id, &body, None)?;
            let mut db = self.db.lock().unwrap();
            let tx = sql(db.transaction())?;
            sql(tx.execute("INSERT OR IGNORE INTO acquisition_responses(attempt_id,ordinal,manifest_hash,public_detail) VALUES(?1,1,?2,?3)",params![id,manifest,json!({"bytes":bytes,"sha256":sha,"complete":false}).to_string()]))?;
            sql(tx.commit())?;
        }
        self.acquisition_remove_stage(id)
    }
    pub fn acquisition_flush_partials(&self) -> Result<()> {
        let ids = {
            let db = self.db.lock().unwrap();
            let mut st=sql(db.prepare("SELECT id FROM acquisition_attempts WHERE state IN ('failed','stopped','interrupted')"))?;
            let rows = sql(st.query_map([], |r| r.get::<_, String>(0)))?
                .collect::<rusqlite::Result<Vec<_>>>()
                .map_err(|_| "archive_catalog")?;
            rows
        };
        for id in ids {
            self.acquisition_archive_interrupted(&id)?;
        }
        Ok(())
    }
}

impl Archive {
    pub fn acquisition_turn(&self, id: &str) -> Result<bool> {
        let db = self.db.lock().unwrap();
        sql(db.query_row("SELECT NOT EXISTS(SELECT 1 FROM acquisition_attempts WHERE rowid<(SELECT rowid FROM acquisition_attempts WHERE id=?1) AND state IN ('queued','running','stop_requested'))",[id],|r|r.get(0)))
    }
    pub fn acquisition_stage(&self, id: &str) -> Result<PathBuf> {
        if !package::valid_digest(id) {
            return Err("acquisition_attempt_id");
        }
        let directory = self.root.join("staging").join(format!("acq-{id}"));
        io(platform::checked(&directory))?;
        Ok(directory)
    }
    fn acquisition_put(&self, id: &str, bytes: &[u8], kind: &str) -> Result<String> {
        let mut db = self.db.lock().unwrap();
        let tx = sql(db.transaction())?;
        let hash = digest(bytes);
        let accounted: bool = sql(tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM acquisition_artifacts WHERE attempt_id=?1 AND hash=?2)",
            params![id, hash],
            |r| r.get(0),
        ))?;
        let reserved: u64 = sql(tx.query_row(
            "SELECT reserved_bytes FROM acquisition_attempts WHERE id=?1",
            [id],
            |r| r.get(0),
        ))?;
        self.put_reserved(
            &tx,
            bytes,
            kind,
            if accounted {
                0
            } else {
                -(reserved.min(bytes.len() as u64) as i64)
            },
        )?;
        if !accounted {
            sql(tx.execute(
                "INSERT INTO acquisition_artifacts(attempt_id,hash) VALUES(?1,?2)",
                params![id, hash],
            ))?;
            sql(tx.execute(
            "UPDATE acquisition_attempts SET reserved_bytes=MAX(0,reserved_bytes-?2) WHERE id=?1",
            params![id, bytes.len() as u64],
        ))?;
        }
        sql(tx.commit())?;
        Ok(hash)
    }
    fn acquisition_body(
        &self,
        id: &str,
        path: &Path,
        expected: Option<&Value>,
    ) -> Result<(String, String, u64)> {
        io(platform::checked(path))?;
        let mut file = io(File::open(path))?;
        if !io(file.metadata())?.is_file() {
            return Err("acquisition_staging_file");
        }
        let mut bytes = vec![0; crate::preparation::CHUNK];
        let mut sha = Sha256::new();
        let mut total = 0u64;
        let mut chunks = Vec::new();
        loop {
            let mut n = 0;
            while n < bytes.len() {
                let r = io(file.read(&mut bytes[n..]))?;
                if r == 0 {
                    break;
                }
                n += r;
            }
            if n == 0 {
                break;
            }
            total = total.saturating_add(n as u64);
            sha.update(&bytes[..n]);
            let hash = self.acquisition_put(id, &bytes[..n], "raw-chunk-v1")?;
            chunks.push(json!({"sha256":hash,"bytes":n}));
            if chunks.len() > 200_000 {
                return Err("raw_manifest_implementation_limit");
            }
        }
        let hash = format!("{:x}", sha.finalize());
        if let Some(meta) = expected {
            if meta["sha256"] != hash || meta["bytes"] != total {
                return Err("acquisition_body_integrity");
            }
        }
        let manifest=self.acquisition_put(id,&encoded(&json!({"format":"tournamentai-raw-snapshot-v1","sha256":hash,"bytes":total,"chunkBytes":crate::preparation::CHUNK,"chunks":chunks,"publicFileFormat":expected.and_then(|m|m.get("publicFileFormat"))}))?,"raw-manifest-v1")?;
        Ok((manifest, hash, total))
    }
    fn acquisition_remove_stage(&self, id: &str) -> Result<()> {
        let directory = self.acquisition_stage(id)?;
        if !directory.exists() {
            return Ok(());
        }
        let root = io(std::fs::canonicalize(self.root.join("staging")))?;
        let actual = io(std::fs::canonicalize(&directory))?;
        if actual.parent() != Some(root.as_path()) {
            return Err("acquisition_staging_boundary");
        }
        for e in io(std::fs::read_dir(&actual))? {
            let e = io(e)?;
            io(platform::checked(&e.path()))?;
            if !io(e.file_type())?.is_file() {
                return Err("acquisition_staging_file");
            }
            io(std::fs::remove_file(e.path()))?;
        }
        io(std::fs::remove_dir(actual))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
