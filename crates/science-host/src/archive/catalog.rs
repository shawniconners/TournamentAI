use super::*;
use crate::manager::BatchSpec;
use tournamentai_micro_league_v2::{canonical, ScientificVersion};
type AttemptRow = (
    String,
    String,
    String,
    String,
    Option<String>,
    Option<String>,
    String,
);
pub type RestoredSingle = (String, Vec<u8>, Vec<u8>);

impl Archive {
    pub(super) fn dataset(&self, db: &Connection, bytes: &[u8]) -> Result<Value> {
        crate::package::admit_job(bytes)?;
        let (kind, legacy, manifest, practice, championship, origin) = if bytes
            .starts_with(crate::local_input::MAGIC)
        {
            let legacy = std::str::from_utf8(&bytes[8..72])
                .map_err(|_| "local_envelope")?
                .to_string();
            let mut rest = &bytes[72..];
            let mut parts = Vec::new();
            for _ in 0..4 {
                let n = u64::from_be_bytes(rest[..8].try_into().unwrap()) as usize;
                rest = &rest[8..];
                parts.push(rest[..n].to_vec());
                rest = &rest[n..];
            }
            let m = parse(&parts[0])?;
            (
                "prepared",
                Some(legacy),
                parts[0].clone(),
                parts[2].clone(),
                parts[3].clone(),
                format!(
                    "prepared:{}",
                    m["hopperId"].as_str().ok_or("local_manifest")?
                ),
            )
        } else {
            let p: crate::package::Package =
                serde_json::from_slice(bytes).map_err(|_| "package_schema")?;
            let manifest = encoded(
                &json!({"schema":"synthetic-dataset-v1","source":p.input["source"],"practiceSha256":p.practice.sha256,"championshipSha256":p.championship.sha256}),
            )?;
            (
                "synthetic",
                None,
                manifest,
                p.practice.body.into_bytes(),
                p.championship.body.into_bytes(),
                format!("synthetic:{}", p.input["config"]["hopperId"]),
            )
        };
        let commitment = legacy
            .as_ref()
            .map_or_else(|| digest(&manifest), Clone::clone);
        if let Some((version, dataset)) = sql(db
            .query_row(
                "SELECT id,dataset_id FROM dataset_versions WHERE commitment=?1",
                [&commitment],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
            )
            .optional())?
        {
            return Ok(
                json!({"datasetId":dataset,"datasetVersionId":version,"commitment":commitment,"legacySnapshotId":legacy}),
            );
        }
        let mh = self.put(db, &manifest, "dataset-manifest")?;
        let ph = self.put(db, &practice, "practice")?;
        let ch = self.put(db, &championship, "championship")?;
        let dataset = sql(db
            .query_row("SELECT id FROM datasets WHERE origin=?1", [&origin], |r| {
                r.get::<_, String>(0)
            })
            .optional())?
        .unwrap_or(uid()?);
        let version = uid()?;
        sql(db.execute(
            "INSERT OR IGNORE INTO datasets(id,origin) VALUES(?1,?2)",
            params![dataset, origin],
        ))?;
        sql(db.execute("INSERT INTO dataset_versions(id,dataset_id,commitment,kind,manifest_hash,practice_hash,championship_hash,legacy_snapshot) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",params![version,dataset,commitment,kind,mh,ph,ch,legacy]))?;
        Ok(
            json!({"datasetId":dataset,"datasetVersionId":version,"commitment":commitment,"legacySnapshotId":legacy}),
        )
    }
    #[cfg(any(test, feature = "verification-fixtures"))]
    pub fn import(&self, request: &str, bytes: &[u8]) -> Result<Value> {
        self.check_available()?;
        if !crate::manager::valid_id(request) || !bytes.starts_with(crate::local_input::MAGIC) {
            return Err("import_schema");
        }
        let mut db = self.db.lock().unwrap();
        let key = format!("import:{request}");
        let commitment = digest(bytes);
        if let Some(old) = Self::lookup(&db, &key, &commitment)? {
            return Ok(old);
        }
        let version = self.dataset(&db, bytes)?;
        self.fault("before_acceptance_commit")?;
        let tx = sql(db.transaction())?;
        sql(tx.execute(
            "INSERT INTO operations(id,kind,commitment,state,outcome) VALUES(?1,'import',?2,'accepted',?3)",
            params![key, commitment, version.to_string()],
        ))?;
        sql(tx.commit())?;
        self.fault("after_acceptance_commit")?;
        Ok(version)
    }
    pub fn dataset_package(&self, version: &str, config: &Value) -> Result<Vec<u8>> {
        self.check_available()?;
        let db = self.db.lock().unwrap();
        let data:Option<(String,String,String,String,String)>=sql(db.query_row("SELECT kind,manifest_hash,practice_hash,championship_hash,commitment FROM dataset_versions WHERE id=?1",[version],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).optional())?;
        let (kind, m, p, c, legacy) = data.ok_or("unknown_dataset_version")?;
        if kind != "prepared" {
            return Err("dataset_not_prepared_pair");
        }
        let bytes = crate::local_input::encode(
            &legacy,
            config,
            &self.read_hash(&m)?,
            &self.read_hash(&p)?,
            &self.read_hash(&c)?,
        )?;
        crate::local_input::admit(&bytes)?;
        Ok(bytes)
    }
    pub fn accept_batch(
        &self,
        spec: &BatchSpec,
        bytes: &[u8],
        commitment: &str,
        workers: usize,
        metadata: &[(String, Vec<u8>)],
    ) -> Result<Accepted> {
        self.accept(
            &format!("batch:{}", spec.batch),
            spec,
            bytes,
            commitment,
            workers,
            metadata,
            None,
        )
    }
    pub fn accept_batch_public(
        &self,
        spec: &BatchSpec,
        bytes: &[u8],
        commitment: &str,
        workers: usize,
        metadata: &[(String, Vec<u8>)],
        operation: &crate::research::PublicOperation,
    ) -> Result<Accepted> {
        self.accept(
            &format!("batch:{}", spec.batch),
            spec,
            bytes,
            commitment,
            workers,
            metadata,
            Some(operation),
        )
    }
    pub fn accept_single(&self, job: &str, bytes: &[u8], metadata: Vec<u8>) -> Result<Accepted> {
        let setup = parse(&metadata)?;
        let spec = BatchSpec {
            batch: job.into(),
            jobs: vec![crate::manager::JobSpec {
                id: job.into(),
                seed: setup["config"]["seed"].as_str().ok_or("job_config")?.into(),
                cycles: setup["config"]["cycles"].as_u64().ok_or("job_config")?,
            }],
        };
        self.accept(
            &format!("single:{job}"),
            &spec,
            bytes,
            &digest(bytes),
            1,
            &[(job.into(), metadata)],
            None,
        )
    }
    #[allow(clippy::too_many_arguments)]
    fn accept(
        &self,
        key: &str,
        spec: &BatchSpec,
        bytes: &[u8],
        commitment: &str,
        workers: usize,
        metadata: &[(String, Vec<u8>)],
        operation: Option<&crate::research::PublicOperation>,
    ) -> Result<Accepted> {
        self.check_available()?;
        let mut db = self.db.lock().unwrap();
        if let Some(op) = operation {
            if let Some(old) = Self::lookup(&db, &op.key(), &op.commitment)? {
                return Ok(Accepted {
                    experiment: old["experimentId"]
                        .as_str()
                        .ok_or("archive_operation")?
                        .into(),
                    jobs: Vec::new(),
                    replay: true,
                });
            }
        }
        if let Some(old) = Self::lookup(&db, key, commitment)? {
            return Ok(Accepted {
                experiment: old["experimentId"]
                    .as_str()
                    .ok_or("archive_operation")?
                    .into(),
                jobs: Vec::new(),
                replay: true,
            });
        }
        self.capacity(
            &db,
            bytes.len() as u64,
            (spec.jobs.len() * 2 * package::MAX_RESULT) as i64,
        )?;
        // Preservation is an admission prerequisite, subject to actual storage checks rather
        // than work credits. Replays above bypass it and all current conditions.
        self.preserve_current(&db)?;
        let version = self.dataset(&db, bytes)?;
        let input_hash = self.put(&db, bytes, "scientific-input-package")?;
        let specification = json!({"artifactFormat":1,"domain":"micro-league-v2","legacySpecification":spec,"workers":workers,"implementation":self.build,"scientificVersions":{"micro":"micro-league-v2","engine":"tai-engine-v8","tennis":"tai-tennis-v9"},"inputHash":input_hash,"datasetVersionId":version["datasetVersionId"]});
        let spec_hash = self.put(&db, &encoded(&specification)?, "experiment-specification")?;
        let experiment = uid()?;
        let mut prepared = Vec::new();
        for (job, setup) in metadata {
            let v = parse(setup)?;
            ScientificVersion::from_result(&v).map_err(|_| "scientific_version")?;
            prepared.push((
                job.clone(),
                uid()?,
                uid()?,
                self.put(&db, setup, "effective-league-setup")?,
                format!(
                    "Testing predictions · {}",
                    v["source"]["name"]
                        .as_str()
                        .unwrap_or("research data")
                        .chars()
                        .take(100)
                        .collect::<String>()
                ),
            ));
        }
        self.capacity(&db, 0, (spec.jobs.len() * 2 * package::MAX_RESULT) as i64)?;
        self.fault("before_acceptance_commit")?;
        let tx = sql(db.transaction())?;
        let mut linked=sql(tx.prepare("SELECT DISTINCT s.snapshot_id FROM preparation_hoppers h JOIN preparation_studies s ON s.id=h.study_id WHERE h.dataset_version_id=?1"))?;
        let snapshots = sql(
            linked.query_map([version["datasetVersionId"].as_str()], |r| {
                r.get::<_, String>(0)
            }),
        )?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|_| "archive_catalog")?;
        drop(linked);
        for snapshot in snapshots {
            self.observation_development(&tx, &snapshot, "practice")?;
            self.observation_development(&tx, &snapshot, "championship")?;
        }
        sql(tx.execute(
            "INSERT INTO experiments VALUES(?1,?2,?3,?4)",
            params![
                experiment,
                spec.batch,
                spec_hash,
                version["datasetVersionId"].as_str()
            ],
        ))?;
        let mut jobs = Vec::new();
        for (job, league, attempt, setup, label) in prepared {
            sql(tx.execute(
                "INSERT INTO leagues VALUES(?1,?2,?3,?4)",
                params![league, experiment, job, setup],
            ))?;
            sql(tx.execute("INSERT INTO attempts(id,league_id,operation_id,legacy_job,input_hash,setup_hash,state,label) VALUES(?1,?2,?3,?4,?5,?6,'queued',?7)",params![attempt,league,operation.map(|op|op.key()).unwrap_or_else(||key.to_string()),job,input_hash,setup,label]))?;
            jobs.push(AcceptedJob {
                legacy_job: job,
                league,
                attempt,
            });
        }
        let outcome = json!({"experimentId":experiment,"batch":spec.batch,"attemptIds":jobs.iter().map(|j|&j.attempt).collect::<Vec<_>>()});
        if let Some(op) = operation {
            Self::public_commit(&tx, op, &outcome)?;
        }
        sql(tx.execute(
            "INSERT INTO operations(id,kind,commitment,state,outcome) VALUES(?1,'execution',?2,'accepted',?3)",
            params![key, commitment, outcome.to_string()],
        ))?;
        sql(tx.commit())?;
        self.fault("after_acceptance_commit")?;
        Ok(Accepted {
            experiment,
            jobs,
            replay: false,
        })
    }
    pub fn state(&self, attempt: &str, state: &str, error: Option<&str>) -> Result<()> {
        let mut db = self.db.lock().unwrap();
        let implementation = if state == "running" {
            Some(self.preserve_current(&db)?)
        } else {
            None
        };
        let tx = sql(db.transaction())?;
        let changed=sql(tx.execute("UPDATE attempts SET state=?2,error=?3 WHERE id=?1 AND state IN ('queued','paused','running','stop_requested')",params![attempt,state,error]))?;
        if changed == 0 {
            let old: Option<String> = sql(tx
                .query_row("SELECT state FROM attempts WHERE id=?1", [attempt], |r| {
                    r.get(0)
                })
                .optional())?;
            if old.as_deref() != Some(state) {
                return Err("attempt_transition");
            }
        }
        if let Some(id) = implementation {
            let old: Option<String> = sql(tx
                .query_row(
                    "SELECT implementation_id FROM attempt_implementations WHERE attempt_id=?1",
                    [attempt],
                    |r| r.get(0),
                )
                .optional())?;
            if old.as_ref().is_some_and(|old| old != &id) {
                return Err("attempt_implementation_conflict");
            }
            sql(tx.execute(
                "INSERT OR IGNORE INTO attempt_implementations VALUES(?1,?2)",
                params![attempt, id],
            ))?;
        }
        sql(tx.commit())?;
        Ok(())
    }
    fn validate_result(&self, setup: &Value, bytes: &[u8]) -> Result<Value> {
        let r = parse(bytes)?;
        let version = ScientificVersion::from_result(&r).map_err(|_| "scientific_version")?;
        if version != ScientificVersion::V8
            || r["config"] != setup["config"]
            || r["source"] != setup["source"]
            || r["completed"] != setup["config"]["cycles"]
        {
            return Err("archive_result_identity");
        }
        let shape = &r["config"]["shape"];
        let player = tournamentai_gen0_v2::player_from_value(
            &r["champion"],
            tournamentai_gen0_v2::Shape {
                code_lines: shape["codeLines"].as_u64().ok_or("archive_result")? as usize,
                constants: shape["constants"].as_u64().ok_or("archive_result")? as usize,
                variables: shape["variables"].as_u64().ok_or("archive_result")? as usize,
            },
        )
        .map_err(|_| "archive_champion")?;
        let provenance = json!({"version":"micro-league-v2","engine":version.engine(),"tennis":version.tennis(),"config":r["config"],"birth":setup["birth"],"source":r["source"],"championFingerprint":r["championFingerprint"]});
        if tournamentai_gen0_v2::player_fingerprint(&player) != r["championFingerprint"]
            || digest(canonical(&provenance).as_bytes()) != r["provenanceFingerprint"]
        {
            return Err("archive_scientific_fingerprint");
        }
        Ok(r)
    }
    pub fn complete(&self, attempt: &str, bytes: &[u8]) -> Result<()> {
        let mut db = self.db.lock().unwrap();
        let (setup, state): (String, String) = sql(db.query_row(
            "SELECT setup_hash,state FROM attempts WHERE id=?1",
            [attempt],
            |r| Ok((r.get(0)?, r.get(1)?)),
        ))?;
        if state != "running" {
            return Err("attempt_transition");
        }
        let setup = parse(&self.read_hash(&setup)?)?;
        let result = self.validate_result(&setup, bytes)?;
        self.fault("before_result_publish")?;
        let reservation_release = -((2 * package::MAX_RESULT) as i64);
        let result_hash =
            self.put_reserved(&db, bytes, "micro-league-result-v1", reservation_release)?;
        let player_hash = self.put_reserved(
            &db,
            &encoded(&result["champion"])?,
            "frozen-player-v1",
            reservation_release,
        )?;
        self.fault("after_result_publish")?;
        let champion = uid()?;
        let tx = sql(db.transaction())?;
        sql(tx.execute(
            "INSERT INTO champions VALUES(?1,?2,?3,?4,?5,?6)",
            params![
                champion,
                attempt,
                player_hash,
                result_hash,
                result["championFingerprint"].as_str(),
                result["provenanceFingerprint"].as_str()
            ],
        ))?;
        sql(tx.execute("UPDATE attempts SET state='completed',result_hash=?2,champion_id=?3,error=NULL WHERE id=?1",params![attempt,result_hash,champion]))?;
        self.fault("before_completion_commit")?;
        sql(tx.commit())?;
        self.fault("after_completion_commit")?;
        Ok(())
    }
    pub fn list(&self, after: u64, through: Option<u64>, limit: usize) -> Result<Value> {
        self.check_available()?;
        if limit == 0 || limit > MAX_PAGE || after > i64::MAX as u64 {
            return Err("archive_query_limit");
        }
        let db = self.db.lock().unwrap();
        let high = match through {
            Some(v) if v <= i64::MAX as u64 => v,
            Some(_) => return Err("archive_cursor"),
            None => sql(
                db.query_row("SELECT COALESCE(MAX(seq),0) FROM attempts", [], |r| {
                    r.get::<_, i64>(0).map(|v| v as u64)
                }),
            )?,
        };
        let mut statement=sql(db.prepare("SELECT a.seq,a.id,a.league_id,l.experiment_id,e.dataset_version_id,a.legacy_job,a.state,a.champion_id,a.error,a.created_at,a.retry_of FROM attempts a JOIN leagues l ON l.id=a.league_id JOIN experiments e ON e.id=l.experiment_id WHERE a.seq>?1 AND a.seq<=?2 ORDER BY a.seq LIMIT ?3"))?;
        let rows=sql(statement.query_map(params![after as i64,high as i64,limit as i64],|r|Ok(json!({"sequence":r.get::<_,i64>(0)?,"attemptId":r.get::<_,String>(1)?,"leagueId":r.get::<_,String>(2)?,"experimentId":r.get::<_,String>(3)?,"datasetVersionId":r.get::<_,String>(4)?,"legacyJob":r.get::<_,String>(5)?,"state":r.get::<_,String>(6)?,"championId":r.get::<_,Option<String>>(7)?,"error":r.get::<_,Option<String>>(8)?,"createdAt":r.get::<_,String>(9)?,"retryOf":r.get::<_,Option<String>>(10)?}))))?;
        let values = sql(rows.collect::<rusqlite::Result<Vec<_>>>())?;
        let next = values
            .last()
            .and_then(|v| v["sequence"].as_u64())
            .unwrap_or(after);
        Ok(json!({"workspaceId":self.id,"through":high,"next":next,"attempts":values}))
    }
    pub fn attempt(&self, id: &str) -> Result<Value> {
        self.check_available()?;
        let db = self.db.lock().unwrap();
        let data:Option<AttemptRow>=sql(db.query_row("SELECT league_id,legacy_job,state,setup_hash,result_hash,champion_id,input_hash FROM attempts WHERE id=?1",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?))).optional())?;
        let (league, job, state, setup, result, champion, input) = data.ok_or("unknown_attempt")?;
        let implementation: Option<String> = sql(db
            .query_row(
                "SELECT implementation_id FROM attempt_implementations WHERE attempt_id=?1",
                [id],
                |r| r.get(0),
            )
            .optional())?;
        Ok(
            json!({"workspaceId":self.id,"attemptId":id,"leagueId":league,"legacyJob":job,"state":state,"setupHash":setup,"setup":parse(&self.read_hash(&setup)?)?,"inputHash":input,"resultHash":result,"championId":champion,"implementationId":implementation}),
        )
    }
    pub fn result(&self, id: &str) -> Result<Vec<u8>> {
        let attempt = self.attempt(id)?;
        if attempt["state"] != "completed" {
            return Err("result_unavailable");
        }
        let bytes = self.read_hash(attempt["resultHash"].as_str().ok_or("archive_result")?)?;
        self.validate_result(&attempt["setup"], &bytes)?;
        Ok(bytes)
    }
    pub fn champion(&self, id: &str) -> Result<Value> {
        self.check_available()?;
        let row: Option<(String, String)> = sql(self
            .db
            .lock()
            .unwrap()
            .query_row(
                "SELECT attempt_id,player_hash FROM champions WHERE id=?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional())?;
        let (attempt, player_hash) = row.ok_or("unknown_champion")?;
        let result = parse(&self.result(&attempt)?)?;
        let player = parse(&self.read_hash(&player_hash)?)?;
        if player != result["champion"] {
            return Err("archive_champion");
        }
        let accepted = self.attempt(&attempt)?;
        Ok(
            json!({"artifactFormat":1,"championId":id,"attemptId":attempt,"leagueId":accepted["leagueId"],"player":player,"config":result["config"],"birth":accepted["setup"]["birth"],"source":result["source"],"inputHash":accepted["inputHash"],"resultHash":accepted["resultHash"],"microVersion":"micro-league-v2","engineVersion":result["engineVersion"],"tennisVersion":result["tennisVersion"],"championFingerprint":result["championFingerprint"],"provenanceFingerprint":result["provenanceFingerprint"]}),
        )
    }
    pub fn single(&self, job: &str, commitment: &str) -> Result<Option<RestoredSingle>> {
        let Some(old) = self.request(&format!("single:{job}"), commitment)? else {
            return Ok(None);
        };
        let attempt = old["attemptIds"][0].as_str().ok_or("archive_operation")?;
        let record = self.attempt(attempt)?;
        if record["state"] != "completed" {
            return Err("accepted_attempt_requires_explicit_retry");
        }
        Ok(Some((
            attempt.into(),
            self.read_hash(record["inputHash"].as_str().ok_or("archive_input")?)?,
            self.result(attempt)?,
        )))
    }
    pub fn activate(&self, request: &str, source: &str, retry: bool) -> Result<RecoveredJob> {
        self.activate_public(request, source, retry, 1, None)
    }
    pub fn activate_public(
        &self,
        request: &str,
        source: &str,
        retry: bool,
        _workers: usize,
        operation: Option<&crate::research::PublicOperation>,
    ) -> Result<RecoveredJob> {
        self.check_available()?;
        if !crate::manager::valid_id(request)
            || !crate::manager::valid_id(&format!("resume-{request}"))
        {
            return Err("request_identity");
        }
        let key = format!("recovery:{request}");
        let commitment = digest(encoded(&json!({"attempt":source,"retry":retry} ))?.as_slice());
        let mut db = self.db.lock().unwrap();
        let row: (String, String, String, String, String) = sql(db.query_row(
            "SELECT league_id,legacy_job,state,input_hash,setup_hash FROM attempts WHERE id=?1",
            [source],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        ))?;
        let (league, old_job, state, input_hash, setup_hash) = row;
        let batch = format!("resume-{request}");
        if let Some(old) = Self::lookup(&db, &key, &commitment)? {
            return Ok(RecoveredJob {
                batch,
                job: old["job"].as_str().ok_or("archive_operation")?.into(),
                attempt: old["attemptId"].as_str().ok_or("archive_operation")?.into(),
                league,
                metadata: Vec::new(),
                package: Vec::new(),
                replay: true,
            });
        }
        let metadata = self.read_hash(&setup_hash)?;
        let package = self.read_hash(&input_hash)?;
        let meta = parse(&metadata)?;
        let prepared = crate::package::admit_job(&package)?;
        if ScientificVersion::from_result(&meta).map_err(|_| "scientific_version")?
            != ScientificVersion::V8
        {
            return Err("scientific_version");
        }
        let run = prepared
            .input
            .with_run(
                meta["config"]["seed"].as_str().ok_or("job_config")?,
                meta["config"]["cycles"].as_u64().ok_or("job_config")?,
            )
            .map_err(|_| "job_config")?;
        let mut effective = run.run_metadata();
        ScientificVersion::V8.label(&mut effective);
        if let Some(details) = prepared.details {
            effective["snapshotId"] = details["snapshotId"].clone();
        }
        if effective != meta {
            return Err("archive_setup_mismatch");
        }
        if (!retry && state != "paused")
            || (retry && !matches!(state.as_str(), "interrupted" | "stopped" | "failed"))
        {
            return Err("attempt_transition");
        }
        if retry {
            self.capacity(&db, 0, (2 * package::MAX_RESULT) as i64)?;
        }
        self.preserve_current(&db)?;
        let attempt = if retry { uid()? } else { source.into() };
        let job = if retry {
            format!("retry-{request}")
        } else {
            old_job
        };
        let outcome = json!({"attemptId":attempt,"leagueId":league,"job":job,"batch":batch});
        let tx = sql(db.transaction())?;
        if retry {
            sql(tx.execute("INSERT INTO attempts(id,league_id,operation_id,legacy_job,input_hash,setup_hash,state,retry_of,label) VALUES(?1,?2,?3,?4,?5,?6,'queued',?7,?8)",params![attempt,league,operation.map(|op|op.key()).unwrap_or_else(||key.to_string()),job,input_hash,setup_hash,source,format!("Testing predictions · {}",meta["source"]["name"].as_str().unwrap_or("research data").chars().take(100).collect::<String>())]))?;
        } else {
            sql(tx.execute(
                "UPDATE attempts SET state='queued',error=NULL WHERE id=?1",
                [&attempt],
            ))?;
        }
        sql(tx.execute(
            "INSERT INTO operations(id,kind,commitment,state,outcome) VALUES(?1,'recovery',?2,'accepted',?3)",
            params![key, commitment, outcome.to_string()],
        ))?;
        if let Some(op) = operation {
            Self::public_commit(&tx, op, &outcome)?;
        }
        self.fault("before_acceptance_commit")?;
        sql(tx.commit())?;
        self.fault("after_acceptance_commit")?;
        Ok(RecoveredJob {
            batch,
            job,
            attempt,
            league,
            metadata,
            package,
            replay: false,
        })
    }
    /// Stop recovered unstarted work without ever entering the CPU queue.
    pub fn cancel_paused(&self, attempt: &str) -> Result<Value> {
        self.check_available()?;
        let db = self.db.lock().unwrap();
        let state: Option<String> = sql(db
            .query_row("SELECT state FROM attempts WHERE id=?1", [attempt], |r| {
                r.get(0)
            })
            .optional())?;
        match state.as_deref() {
            Some("paused") => {
                sql(db.execute(
                    "UPDATE attempts SET state='stopped',error=NULL WHERE id=?1",
                    [attempt],
                ))?;
            }
            Some("stopped") => {}
            Some(_) => return Err("attempt_transition"),
            None => return Err("unknown_attempt"),
        }
        Ok(json!({"attemptId":attempt,"state":"stopped"}))
    }
    pub fn recovery_lookup(
        &self,
        request: &str,
        source: &str,
        retry: bool,
    ) -> Result<Option<Value>> {
        self.request(
            &format!("recovery:{request}"),
            &digest(encoded(&json!({"attempt":source,"retry":retry}))?.as_slice()),
        )
    }
}
