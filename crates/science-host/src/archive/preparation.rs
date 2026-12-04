//! Catalog and immutable artifacts for local preparation; no computation rules.
use super::*;
use crate::preparation::{Check, Define, ExecutionLimits, Job};
use crate::research::PublicOperation;
use sha2::{Digest, Sha256};
type JobRow = (Option<String>, String, String, String, Option<String>);
type AttemptRow = (
    Option<String>,
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);
type StudyRow = (
    String,
    u64,
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
);
pub(crate) fn object_keys(v: &Value, allowed: &[&str]) -> Result<()> {
    if v.as_object()
        .is_none_or(|o| o.keys().any(|k| !allowed.contains(&k.as_str())))
    {
        return Err("preparation_schema");
    }
    Ok(())
}
fn text<'a>(v: &'a Value, key: &str, max: usize) -> Result<&'a str> {
    v[key]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= max)
        .ok_or("preparation_schema")
}
fn plan_shape(v: &Value) -> Result<()> {
    object_keys(
        v,
        &[
            "schemaVersion",
            "planVersion",
            "title",
            "intent",
            "operations",
            "expectedOutput",
            "rationale",
            "assumptions",
            "warnings",
        ],
    )?;
    if v["schemaVersion"].as_u64().is_some_and(|v| v != 1)
        || v["planVersion"].as_u64().is_none_or(|v| v == 0)
    {
        return Err("preparation_plan_schema");
    }
    text(v, "title", 200)?;
    text(v, "intent", 1200)?;
    let operations = v["operations"]
        .as_array()
        .filter(|a| !a.is_empty() && a.len() <= 30)
        .ok_or("preparation_plan_schema")?;
    for op in operations {
        if ![
            "filter",
            "select",
            "rename",
            "cast",
            "combineKey",
            "groupAggregate",
            "sort",
            "dateBucket",
            "fillMissingPeriods",
            "dropInvalid",
            "sequenceTransform",
        ]
        .contains(&op["type"].as_str().unwrap_or(""))
        {
            return Err("preparation_plan_operator");
        }
    }
    if !v["expectedOutput"].is_object() {
        return Err("preparation_plan_schema");
    }
    Ok(())
}
fn read_ranges(v: &Value) -> Result<Vec<(u64, u64)>> {
    let mut out = Vec::new();
    for r in v.as_array().ok_or("partition_index")? {
        let a = r
            .as_array()
            .filter(|a| a.len() == 2)
            .ok_or("partition_index")?;
        let lo = a[0].as_u64().ok_or("partition_index")?;
        let hi = a[1].as_u64().ok_or("partition_index")?;
        if lo > hi {
            return Err("partition_index");
        }
        out.push((lo, hi));
    }
    out.sort();
    Ok(out)
}
fn index_ranges(v: &Value, stages: &[&str]) -> Result<Vec<(u64, u64)>> {
    let mut out = Vec::new();
    for s in stages {
        out.extend(read_ranges(&v["stages"][*s]["ranges"])?);
    }
    out.sort();
    Ok(out)
}
fn ranges_overlap(a: &[(u64, u64)], b: &[(u64, u64)]) -> bool {
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        if a[i].1 < b[j].0 {
            i += 1;
        } else if b[j].1 < a[i].0 {
            j += 1;
        } else {
            return true;
        }
    }
    false
}
impl Archive {
    fn prep_space(
        &self,
        db: &Connection,
        p: &ExecutionLimits,
        permanent: u64,
        temporary: u64,
    ) -> Result<()> {
        let held:u64=sql(db.query_row("SELECT COALESCE(SUM(reserved_bytes+temporary_reserved_bytes),0) FROM preparation_attempts WHERE state IN ('queued','paused','running','stop_requested')",[],|r|r.get(0)))?;
        let science:u64=sql(db.query_row("SELECT COUNT(*) FROM attempts WHERE state IN ('queued','paused','running','stop_requested')",[],|r|r.get(0)))?;
        let required = held
            .saturating_add(science.saturating_mul(crate::resources::RESULT_RESERVATION_BYTES))
            .saturating_add(permanent)
            .saturating_add(temporary)
            .saturating_add(p.physical_headroom_bytes);
        if io(platform::free(&self.root))? < required {
            return Err("insufficient_storage");
        }
        Ok(())
    }
    fn prep_temporary(&self, db: &Connection, p: &ExecutionLimits, bytes: u64) -> Result<()> {
        if bytes > p.temporary_bytes {
            return Err("preparation_materialization_envelope");
        }
        self.capacity(db, bytes, 0)
    }
    pub fn preparation_recover(&self, op: &PublicOperation, id: &str, action: &str) -> Result<Job> {
        self.check_available()?;
        let prior = self.preparation_attempt(id)?;
        let mut job = self.preparation_job(id)?;
        if job.task == "ingest" {
            return Err("retired_local_import_protocol");
        }
        if job.task == "finalize" && prior["errorClass"] == "scientific" {
            return Err("sealed_scientific_failure_is_final");
        }
        let p = ExecutionLimits::default();
        let mut db = self.db.lock().unwrap();
        let raw_bytes: u64 = sql(db.query_row(
            "SELECT bytes FROM raw_snapshots WHERE id=?1",
            [job.arguments["snapshotId"].as_str().ok_or("raw_manifest")?],
            |r| r.get(0),
        ))?;
        if raw_bytes > p.max_input_bytes {
            return Err("materialized_input_limit_snapshot_preserved");
        }
        let temporary = raw_bytes.saturating_add(p.max_artifact_bytes);
        let pending:u64=sql(db.query_row("SELECT COUNT(*) FROM preparation_attempts WHERE state IN ('queued','running','stop_requested')",[],|r|r.get(0)))?;
        if pending >= p.max_pending as u64 {
            return Err("preparation_queue_limit");
        }
        if action == "start_paused" {
            if prior["state"] != "paused" {
                return Err("preparation_not_paused");
            }
            self.prep_temporary(&db, &p, temporary)?;
            self.prep_space(&db, &p, 0, temporary)?;
            let implementation = self.preparation_read(&job.implementation)?;
            if implementation["descriptor"]["build"]["executableSha256"]
                != self.build["executableSha256"]
            {
                return Err("historical_preparation_implementation_unavailable");
            }
            let current = crate::preparation::worker::identity();
            if ["nodeSha256", "workerSha256", "contract"]
                .iter()
                .any(|field| implementation["descriptor"]["preparation"][*field] != current[*field])
            {
                return Err("historical_preparation_implementation_unavailable");
            }
            let tx = sql(db.transaction())?;
            Self::public_commit(
                &tx,
                op,
                &json!({"attemptId":id,"completionEstablished":false}),
            )?;
            sql(tx.execute(
                "UPDATE preparation_attempts SET state='queued',temporary_reserved_bytes=?2 WHERE id=?1",
                params![id,temporary],
            ))?;
            sql(tx.commit())?;
            return Ok(job);
        }
        if action != "retry"
            || !["stopped", "failed", "interrupted"]
                .contains(&prior["state"].as_str().unwrap_or(""))
        {
            return Err("preparation_retry_state");
        }
        let reserved = p.max_artifact_bytes * if job.task == "finalize" { 16 } else { 4 };
        self.prep_capacity(&db, reserved, false, &p)?;
        self.capacity(&db, 0, reserved as i64)?;
        self.prep_temporary(&db, &p, temporary)?;
        self.prep_space(&db, &p, reserved, temporary)?;
        let implementation = self.preserve_hybrid(&db)?;
        let original = self.preparation_read(&job.implementation)?;
        let current = crate::preparation::worker::identity();
        if ["nodeSha256", "workerSha256", "contract"]
            .iter()
            .any(|field| original["descriptor"]["preparation"][*field] != current[*field])
        {
            return Err("historical_preparation_implementation_unavailable");
        }
        let fresh = uid()?;
        let tx = sql(db.transaction())?;
        Self::public_commit(
            &tx,
            op,
            &json!({"attemptId":fresh,"retryOf":id,"completionEstablished":false}),
        )?;
        sql(tx.execute("INSERT INTO preparation_attempts(id,study_id,task,operation_key,retry_of,policy,arguments,state,reserved_bytes,implementation_id) VALUES(?1,?2,?3,?4,?5,?6,?7,'queued',?8,?9)",params![fresh,job.study,job.task,op.key(),id,serde_json::to_string(&p).unwrap(),job.arguments.to_string(),reserved,implementation]))?;
        sql(tx.execute(
            "UPDATE preparation_attempts SET temporary_reserved_bytes=?2 WHERE id=?1",
            params![fresh, temporary],
        ))?;
        sql(tx.commit())?;
        job.id = fresh;
        job.limits = p;
        job.implementation = implementation;
        Ok(job)
    }
    pub fn preparation_cancel(&self, op: &PublicOperation, id: &str) -> Result<Value> {
        let mut db = self.db.lock().unwrap();
        let state: Option<String> = sql(db
            .query_row(
                "SELECT state FROM preparation_attempts WHERE id=?1",
                [id],
                |r| r.get(0),
            )
            .optional())?;
        let state = state.ok_or("unknown_preparation_attempt")?;
        let new = if ["queued", "paused"].contains(&state.as_str()) {
            "stopped"
        } else if state == "running" {
            "stop_requested"
        } else {
            &state
        };
        let receipt = json!({"attemptId":id,"state":new,"cancellationRequested":new=="stop_requested","completedResultPreserved":new=="completed"});
        let tx = sql(db.transaction())?;
        sql(tx.execute("UPDATE preparation_attempts SET state=?2,reserved_bytes=CASE WHEN ?2='stopped' THEN 0 ELSE reserved_bytes END,temporary_reserved_bytes=CASE WHEN ?2='stopped' THEN 0 ELSE temporary_reserved_bytes END WHERE id=?1",params![id,new]))?;
        Self::public_commit(&tx, op, &receipt)?;
        sql(tx.commit())?;
        Ok(receipt)
    }
    pub fn preparation_check(&self, q: &Check) -> Result<Value> {
        object_keys(&q.options, &["timeColumn", "stride"])?;
        if !["structure", "partition", "profile", "practice", "finalize"].contains(&q.task.as_str())
        {
            return Err("preparation_task");
        }
        let study = self.preparation_study(&q.study_id)?;
        if study["finalizationId"].is_string() {
            return Err("preparation_frozen_intent");
        }
        let info = self.preparation_snapshot(study["snapshotId"].as_str().unwrap())?;
        let p = ExecutionLimits::default();
        if info["bytes"].as_u64().unwrap() > p.max_input_bytes {
            return Err("materialized_input_limit_snapshot_preserved");
        }
        if info["bytes"]
            .as_u64()
            .unwrap()
            .saturating_add(p.max_artifact_bytes)
            > p.temporary_bytes
        {
            return Err("preparation_temporary_reservation_limit");
        }
        if q.task != "structure" && study["definition"]["partition"].is_null() {
            return Err("partition_required");
        }
        if ["profile", "practice", "finalize"].contains(&q.task.as_str())
            && !study["partitionId"].is_string()
        {
            return Err("validated_partition_required");
        }
        if ["practice", "finalize"].contains(&q.task.as_str())
            && !study["definition"]["plan"].is_object()
        {
            return Err("plan_required");
        }
        if ["practice", "finalize"].contains(&q.task.as_str()) {
            plan_shape(&study["definition"]["plan"])?;
        }
        if q.options["stride"].is_number() && q.task != "finalize"
            || q.options["timeColumn"].is_string() && q.task != "structure"
        {
            return Err("preparation_task_options");
        }
        if !q.options["stride"].is_null() && !q.options["stride"].is_u64()
            || !q.options["timeColumn"].is_null()
                && q.options["timeColumn"]
                    .as_str()
                    .is_none_or(|s| s.is_empty() || s.len() > 120)
        {
            return Err("preparation_task_options");
        }
        let stride = q.options["stride"].as_u64().unwrap_or(1);
        if !(1..=100).contains(&stride) {
            return Err("stride_policy");
        }
        let plan_digest = digest(&encoded(&study["definition"]["plan"])?);
        if q.task == "finalize" {
            let db = self.db.lock().unwrap();
            let ready:bool=sql(db.query_row("SELECT EXISTS(SELECT 1 FROM preparation_attempts WHERE study_id=?1 AND task='practice' AND state='completed' AND json_extract(arguments,'$.planDigest')=?2)",params![q.study_id,plan_digest],|r|r.get(0)))?;
            if !ready {
                return Err("successful_current_practice_required");
            }
        }
        let spec = json!({"contract":crate::preparation::CONTRACT,"studyId":q.study_id,"definitionId":study["definitionId"],"partitionId":study["partitionId"],"snapshotId":study["snapshotId"],"task":q.task,"options":q.options,"worker":crate::preparation::worker::identity()});
        let check_digest = digest(&encoded(&spec)?);
        Ok(
            json!({"valid":true,"checkDigest":check_digest,"spec":spec,"planDigest":plan_digest,"contentValidation":"Deferred to bounded trusted worker; this check does not parse, execute, disclose, reserve or admit.","capacityReserved":false,"executionLimits":p,"nativeExecutionBoundaryBytes":crate::local_input::MAX_STAGES}),
        )
    }
    pub fn preparation_admit(
        &self,
        op: &PublicOperation,
        q: &Check,
        expected: &str,
    ) -> Result<Job> {
        self.check_available()?;
        let checked = self.preparation_check(q)?;
        if checked["checkDigest"] != expected {
            return Err("preparation_specification_changed");
        }
        let mut db = self.db.lock().unwrap();
        let p = ExecutionLimits::default();
        let study = self.prep_study_db(&db, &q.study_id)?;
        if study["definitionId"] != checked["spec"]["definitionId"] {
            return Err("preparation_revision_conflict");
        }
        let active:bool=sql(db.query_row("SELECT EXISTS(SELECT 1 FROM preparation_attempts WHERE study_id=?1 AND state IN ('queued','paused','running','stop_requested'))",[&q.study_id],|r|r.get(0)))?;
        if active {
            return Err("preparation_study_busy");
        }
        let pending:u64=sql(db.query_row("SELECT COUNT(*) FROM preparation_attempts WHERE state IN ('queued','running','stop_requested')",[],|r|r.get(0)))?;
        if pending >= p.max_pending as u64 {
            return Err("preparation_queue_limit");
        }
        let reserve = p.max_artifact_bytes * if q.task == "finalize" { 16 } else { 4 };
        self.prep_capacity(&db, reserve, false, &p)?;
        self.capacity(&db, 0, reserve as i64)?;
        let raw_bytes: u64 = sql(db.query_row(
            "SELECT bytes FROM raw_snapshots WHERE id=?1",
            [study["snapshotId"].as_str().unwrap()],
            |r| r.get(0),
        ))?;
        let temp = raw_bytes + p.max_artifact_bytes;
        self.prep_temporary(&db, &p, temp)?;
        self.prep_space(&db, &p, reserve, temp)?;
        if ["profile", "practice", "finalize"].contains(&q.task.as_str()) {
            let index = self.preparation_read(
                study["partitionId"]
                    .as_str()
                    .ok_or("validated_partition_required")?,
            )?;
            self.prep_exposure_check(
                &db,
                study["snapshotId"].as_str().unwrap(),
                &index,
                study["definition"]["researchUse"].as_str().unwrap(),
                &q.study_id,
            )?;
        }

        if q.task == "finalize" {
            let protected: bool = sql(db.query_row(
                "SELECT EXISTS(SELECT 1 FROM preparation_seals WHERE snapshot_id=?1)",
                [study["snapshotId"].as_str().unwrap()],
                |r| r.get(0),
            ))?;
            if protected {
                return Err("snapshot_predictive_seal_already_committed");
            }
        }
        let implementation = self.preserve_hybrid(&db)?;
        self.prep_capacity(&db, reserve, false, &p)?;
        self.capacity(&db, 0, reserve as i64)?;
        self.prep_space(&db, &p, reserve, temp)?;
        let id = uid()?;
        let hopper = uid()?;
        let hopper_id = format!(
            "{}-{}-4{}-8{}-{}",
            &hopper[..8],
            &hopper[8..12],
            &hopper[12..15],
            &hopper[16..19],
            &hopper[20..32]
        );
        let created: String = sql(db.query_row(
            "SELECT strftime('%Y-%m-%dT%H:%M:%fZ','now')",
            [],
            |r| r.get(0),
        ))?;
        let args = json!({"snapshotId":study["snapshotId"],"definitionId":study["definitionId"],"partitionId":study["partitionId"],"partition":study["definition"]["partition"],"plan":study["definition"]["plan"],"planDigest":checked["planDigest"],"options":q.options,"hopperId":hopper_id,"createdAt":created,"checkDigest":expected});
        let tx = sql(db.transaction())?;
        if q.task == "finalize" {
            let intent = digest(&encoded(
                &json!({"snapshotId":args["snapshotId"],"partition":args["partition"],"plan":args["plan"],"options":args["options"]}),
            )?);
            let protected: bool = sql(tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM preparation_seals WHERE snapshot_id=?1)",
                [study["snapshotId"].as_str().unwrap()],
                |r| r.get(0),
            ))?;
            if protected {
                return Err("snapshot_predictive_seal_already_committed");
            }
            if study["definition"]["researchUse"] == "predictive" {
                let prior_exploratory:bool=sql(tx.query_row("SELECT EXISTS(SELECT 1 FROM preparation_attempts a JOIN preparation_studies s ON s.id=a.study_id WHERE s.snapshot_id=?1 AND a.task='finalize' AND json_extract(a.arguments,'$.partition.researchUse')='exploratory')",[study["snapshotId"].as_str().unwrap()],|r|r.get(0)))?;
                if prior_exploratory {
                    return Err("snapshot_has_exploratory_finalization_history");
                }
                let old: Option<String> = sql(tx
                    .query_row(
                        "SELECT commitment FROM preparation_seals WHERE snapshot_id=?1",
                        [study["snapshotId"].as_str().unwrap()],
                        |r| r.get(0),
                    )
                    .optional())?;
                if old.is_some() {
                    return Err("snapshot_predictive_seal_already_committed");
                }
                sql(tx.execute("INSERT INTO preparation_seals(snapshot_id,study_id,commitment) VALUES(?1,?2,?3)",params![study["snapshotId"].as_str(),q.study_id,intent]))?;
            }
            let freeze=self.put(&tx,&encoded(&json!({"format":"preparation-finalization-intent-v2","intentDigest":intent,"arguments":args,"implementationId":implementation}))?,"preparation-finalization-intent-v2")?;
            sql(tx.execute("UPDATE preparation_studies SET finalization_hash=?2,state='finalizing' WHERE id=?1",params![q.study_id,freeze]))?;
        }
        Self::public_commit(
            &tx,
            op,
            &json!({"attemptId":id,"studyId":q.study_id,"task":q.task,"completionEstablished":false}),
        )?;
        sql(tx.execute("INSERT INTO preparation_attempts(id,study_id,task,operation_key,policy,arguments,state,reserved_bytes,implementation_id) VALUES(?1,?2,?3,?4,?5,?6,'queued',?7,?8)",params![id,q.study_id,q.task,op.key(),serde_json::to_string(&p).unwrap(),args.to_string(),reserve,implementation]))?;
        sql(tx.execute(
            "UPDATE preparation_attempts SET temporary_reserved_bytes=?2 WHERE id=?1",
            params![id, temp],
        ))?;
        if ["profile", "practice", "finalize"].contains(&q.task.as_str()) {
            self.observation_development(&tx, study["snapshotId"].as_str().unwrap(), "practice")?;
            // Conservative scientific use starts at acceptance, even if a worker
            // later fails, is cancelled, or produces no inspectable artifact.
            let reserved_job = Job {
                id: id.clone(),
                study: Some(q.study_id.clone()),
                task: q.task.clone(),
                arguments: args.clone(),
                limits: p.clone(),
                implementation: implementation.clone(),
            };
            self.prep_record_exposure(
                &tx,
                &reserved_job,
                &json!({"partition":study["partitionId"]}),
            )?;
            sql(tx.execute("INSERT OR IGNORE INTO preparation_disclosures(study_id,snapshot_id,partition_hash) VALUES(?1,?2,?3)",params![q.study_id,study["snapshotId"].as_str(),study["partitionId"].as_str()]))?;
        }
        sql(tx.commit())?;
        Ok(Job {
            id,
            study: Some(q.study_id.clone()),
            task: q.task.clone(),
            arguments: args,
            limits: p,
            implementation,
        })
    }
    pub fn preparation_job(&self, id: &str) -> Result<Job> {
        let db = self.db.lock().unwrap();
        let row:Option<JobRow>=sql(db.query_row("SELECT study_id,task,arguments,policy,implementation_id FROM preparation_attempts WHERE id=?1",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).optional())?;
        let (study, task, args, p, implementation) = row.ok_or("unknown_preparation_attempt")?;
        Ok(Job {
            id: id.into(),
            study,
            task,
            arguments: parse(args.as_bytes())?,
            limits: serde_json::from_str(&p).map_err(|_| "preparation_policy_corrupt")?,
            implementation: implementation.unwrap_or_default(),
        })
    }
    pub fn preparation_attempt(&self, id: &str) -> Result<Value> {
        let db = self.db.lock().unwrap();
        let row:Option<AttemptRow>=sql(db.query_row("SELECT study_id,task,state,error_class,error,result,measurement,retry_of FROM preparation_attempts WHERE id=?1",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?,r.get(7)?))).optional())?;
        let (study, task, state, class, error, result, measurement, retry_of) =
            row.ok_or("unknown_preparation_attempt")?;
        let decision: Option<String> = sql(db.query_row("SELECT o.decision_id FROM preparation_attempts a LEFT JOIN operations o ON o.id=a.operation_key WHERE a.id=?1",[id],|r|r.get(0)))?;
        Ok(
            json!({"decisionId":decision,"attemptId":id,"studyId":study,"task":task,"state":state,"errorClass":class,"error":error,"result":result.map(|s|parse(s.as_bytes())).transpose()?,"measurement":measurement.map(|s|parse(s.as_bytes())).transpose()?,"retryOf":retry_of,"pollAfterMs":1000,"workerAliveIsScientificProgress":false}),
        )
    }
    pub fn preparation_state(&self, id: &str, state: &str) -> Result<()> {
        let db = self.db.lock().unwrap();
        sql(db.execute(
            "UPDATE preparation_attempts SET state=?2 WHERE id=?1",
            params![id, state],
        ))?;
        Ok(())
    }
    pub fn preparation_measurement(&self, id: &str, measurement: &Value) -> Result<()> {
        let db = self.db.lock().unwrap();
        sql(db.execute("UPDATE preparation_attempts SET measurement=?2 WHERE id=?1 AND state IN ('running','stop_requested')",params![id,measurement.to_string()]))?;
        Ok(())
    }
    pub fn preparation_artifact(&self, job: &Job, bytes: &[u8], name: &str) -> Result<String> {
        if bytes.len() as u64 > job.limits.max_artifact_bytes {
            return Err("preparation_artifact_limit");
        }
        let db = self.db.lock().unwrap();
        let hash = self.put_reserved(
            &db,
            bytes,
            &format!("preparation-{name}-v2"),
            -(bytes.len() as i64),
        )?;
        sql(db.execute(
            "UPDATE preparation_attempts SET reserved_bytes=MAX(0,reserved_bytes-?2) WHERE id=?1",
            params![job.id, bytes.len()],
        ))?;
        Ok(hash)
    }
    pub fn preparation_read(&self, id: &str) -> Result<Value> {
        parse(&self.read_hash(id)?)
    }
    fn prep_exposure_check(
        &self,
        db: &Connection,
        snapshot: &str,
        index: &Value,
        research: &str,
        study: &str,
    ) -> Result<()> {
        let n = index["sourceRows"]
            .as_u64()
            .filter(|n| *n > 0)
            .ok_or("partition_index")?;
        let mut all = Vec::new();
        for stage in ["practice", "championship", "exhibition"] {
            let rs = index_ranges(index, &[stage])?;
            let count = rs.iter().try_fold(0u64, |sum, (lo, hi)| {
                if lo > hi || *hi >= n {
                    Err("partition_index")
                } else {
                    sum.checked_add(hi - lo + 1).ok_or("partition_index")
                }
            })?;
            if index["stages"][stage]["count"] != count {
                return Err("partition_index");
            }
            all.extend(rs);
        }
        all.sort();
        let mut cursor = 0;
        for (lo, hi) in all {
            if lo != cursor {
                return Err("partition_index");
            }
            cursor = hi + 1;
        }
        if cursor != n {
            return Err("partition_index");
        }
        let practice = index_ranges(index, &["practice"])?;
        let protected:Option<String>=sql(db.query_row("SELECT s.partition_hash FROM preparation_seals x JOIN preparation_studies s ON s.id=x.study_id WHERE x.snapshot_id=?1 AND x.study_id<>?2",params![snapshot,study],|r|r.get(0)).optional())?;
        if let Some(h) = protected {
            let prior = self.preparation_read(&h)?;
            if prior["observationIdentityContract"] != index["observationIdentityContract"]
                || prior["sourceRows"] != index["sourceRows"]
            {
                return Err("observation_identity_contract_conflict");
            }
            if ranges_overlap(
                &practice,
                &index_ranges(&prior, &["championship", "exhibition"])?,
            ) {
                return Err("existing_predictive_holdout_protected");
            }
        }
        let old:Option<(String,u64,String,String)>=sql(db.query_row("SELECT roles,source_rows,identity_contract,ranges_hash FROM preparation_exposure_state WHERE snapshot_id=?1",[snapshot],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).optional())?;
        if let Some((roles, rows, contract, h)) = old {
            if parse(roles.as_bytes())? != index["roles"] {
                return Err("snapshot_disclosure_roles_locked");
            }
            if rows != n || index["observationIdentityContract"] != contract {
                return Err("observation_identity_contract_conflict");
            }
            let prior = self.preparation_read(&h)?;
            let exposed = read_ranges(&prior["ranges"])?;
            if research != "exploratory"
                && ranges_overlap(
                    &exposed,
                    &index_ranges(index, &["championship", "exhibition"])?,
                )
            {
                return Err("previously_disclosed_holdout");
            }
        }
        Ok(())
    }
    fn prep_record_exposure(&self, db: &Connection, job: &Job, outputs: &Value) -> Result<()> {
        let snapshot = job.arguments["snapshotId"].as_str().ok_or("raw_manifest")?;
        let index =
            self.preparation_read(outputs["partition"].as_str().ok_or("partition_index")?)?;
        let old: Option<String> = sql(db
            .query_row(
                "SELECT ranges_hash FROM preparation_exposure_state WHERE snapshot_id=?1",
                [snapshot],
                |r| r.get(0),
            )
            .optional())?;
        let mut ranges = index_ranges(&index, &["practice"])?;
        if let Some(h) = old {
            ranges.extend(read_ranges(&self.preparation_read(&h)?["ranges"])?);
        }
        ranges.sort();
        let mut union: Vec<(u64, u64)> = Vec::new();
        for (lo, hi) in ranges {
            if let Some(last) = union.last_mut() {
                if lo <= last.1.saturating_add(1) {
                    last.1 = last.1.max(hi);
                    continue;
                }
            }
            union.push((lo, hi));
        }
        let bytes = encoded(&json!({"format":"raw-exposure-union-v1","ranges":union}))?;
        let hash = self.put_reserved(
            db,
            &bytes,
            "preparation-exposure-union-v1",
            -(bytes.len() as i64),
        )?;
        sql(db.execute(
            "UPDATE preparation_attempts SET reserved_bytes=MAX(0,reserved_bytes-?2) WHERE id=?1",
            params![job.id, bytes.len()],
        ))?;
        sql(db.execute("INSERT INTO preparation_exposure_state(snapshot_id,roles,source_rows,identity_contract,ranges_hash) VALUES(?1,?2,?3,?4,?5) ON CONFLICT(snapshot_id) DO UPDATE SET ranges_hash=excluded.ranges_hash",params![snapshot,index["roles"].to_string(),index["sourceRows"].as_u64(),index["observationIdentityContract"].as_str(),hash]))?;
        Ok(())
    }
    pub fn preparation_finish(
        &self,
        job: &Job,
        result: Result<Value>,
        measurement: Value,
        error_class: Option<&str>,
    ) -> Result<()> {
        let mut db = self.db.lock().unwrap();
        let mut outcome = result;
        let current: String = sql(db.query_row(
            "SELECT state FROM preparation_attempts WHERE id=?1",
            [&job.id],
            |r| r.get(0),
        ))?;
        if ["stopped", "stop_requested"].contains(&current.as_str()) {
            outcome = Err("cancelled");
        }
        if let (Ok(outputs), Some(study)) = (&outcome, &job.study) {
            if let Some(id) = outputs["partition"].as_str() {
                let index = self.preparation_read(id)?;
                let s = self.prep_study_db(&db, study)?;
                if let Err(e) = self.prep_exposure_check(
                    &db,
                    s["snapshotId"].as_str().unwrap(),
                    &index,
                    s["definition"]["researchUse"].as_str().unwrap(),
                    study,
                ) {
                    outcome = Err(e);
                }
            }
        }
        let tx = sql(db.transaction())?;
        if let (Ok(outputs), Some(_)) = (&outcome, &job.study) {
            if let Some(hash) = outputs["identities"].as_str() {
                self.record_observation_keys(
                    &tx,
                    job.arguments["snapshotId"].as_str().ok_or("raw_manifest")?,
                    hash,
                )?;
            }
            if ["profile", "practice", "finalize"].contains(&job.task.as_str()) {
                self.observation_development(
                    &tx,
                    job.arguments["snapshotId"].as_str().ok_or("raw_manifest")?,
                    "practice",
                )?;
            }
        }
        if job.task == "finalize" {
            if let Ok(outputs) = &mut outcome {
                sql(tx.execute_batch("SAVEPOINT preparation_publish"))?;
                match self.prep_hopper(&tx, job, outputs) {
                    Ok(v) => {
                        outputs["publication"] = v;
                        sql(tx.execute_batch("RELEASE preparation_publish"))?;
                    }
                    Err(e) => {
                        sql(tx.execute_batch(
                            "ROLLBACK TO preparation_publish; RELEASE preparation_publish",
                        ))?;
                        outcome = Err(e);
                    }
                }
            }
        }
        let (state, error, class) = match &outcome {
            Ok(_) => ("completed", None, None),
            Err(e) if *e == "cancelled" => ("stopped", Some(*e), Some("operational")),
            Err(e) => (
                "failed",
                Some(*e),
                Some(error_class.unwrap_or("operational")),
            ),
        };
        if let (Ok(outputs), Some(study)) = (&outcome, &job.study) {
            if job.task == "structure" {
                sql(tx.execute(
                    "UPDATE preparation_studies SET structure_hash=?2 WHERE id=?1",
                    params![study, outputs["structure"].as_str()],
                ))?;
            }
            if job.task == "partition" {
                sql(tx.execute("UPDATE preparation_studies SET partition_hash=?2,state='partitioned' WHERE id=?1",params![study,outputs["partition"].as_str()]))?;
            }
            if ["profile", "practice", "finalize"].contains(&job.task.as_str()) {
                self.prep_record_exposure(&tx, job, outputs)?;
                sql(tx.execute("INSERT OR IGNORE INTO preparation_disclosures(study_id,snapshot_id,partition_hash) VALUES(?1,?2,?3)",params![study,job.arguments["snapshotId"].as_str(),outputs["partition"].as_str()]))?;
            }
        }
        if let Some(study) = &job.study {
            if job.task == "finalize" {
                sql(tx.execute(
                    "UPDATE preparation_seals SET verdict=?2 WHERE study_id=?1",
                    params![
                        study,
                        if class == Some("scientific") {
                            "scientific_failed"
                        } else {
                            state
                        }
                    ],
                ))?;
                sql(tx.execute(
                    "UPDATE preparation_studies SET state=?2 WHERE id=?1",
                    params![
                        study,
                        if state == "completed" {
                            "frozen"
                        } else {
                            "finalization_failed"
                        }
                    ],
                ))?;
            }
        }
        sql(tx.execute("UPDATE preparation_attempts SET state=?2,error_class=?3,error=?4,result=?5,measurement=?6,reserved_bytes=0,temporary_reserved_bytes=0 WHERE id=?1",params![job.id,state,class,error,outcome.ok().map(|v|v.to_string()),measurement.to_string()]))?;
        sql(tx.commit())?;
        Ok(())
    }
    fn prep_hopper(&self, db: &Connection, job: &Job, outputs: &Value) -> Result<Value> {
        let mut m = self.preparation_read(outputs["hopper"].as_str().ok_or("worker_hopper")?)?;
        let mut source = Sha256::new();
        source.update(b"[");
        let mut total = 0u64;
        for (i, s) in ["practice", "championship", "exhibition"]
            .iter()
            .enumerate()
        {
            let hash = outputs[*s].as_str().ok_or("worker_hopper")?;
            if m["stageFiles"][*s]["sha256"] != hash {
                return Err("worker_hopper_integrity");
            }
            let bytes = self.read_hash(hash)?;
            if m["stageFiles"][*s]["bytes"] != bytes.len() {
                return Err("worker_hopper_integrity");
            }
            let balls: Value = parse(&bytes)?;
            let count = balls.as_array().ok_or("worker_hopper")?.len() as u64;
            if m["stageFiles"][*s]["count"] != count {
                return Err("worker_hopper_integrity");
            }
            total += count;
            if i > 0 {
                source.update(b",");
            }
            source.update(&bytes[1..bytes.len() - 1]);
        }
        source.update(b"]");
        if m["sourceSha256"] != format!("{:x}", source.finalize())
            || m["totalBalls"] != total
            || m["rawSha256"] != job.arguments["snapshotId"]
            || m["hopperId"] != job.arguments["hopperId"]
        {
            return Err("worker_hopper_integrity");
        }
        m["studyId"] = json!(job.study);
        m["implementationId"] = json!(job.implementation);
        m["finalizationArguments"] = job.arguments.clone();
        let frozen = json!({"format":"frozen-preparation-dataset-v2","snapshotId":job.arguments["snapshotId"],"definitionId":job.arguments["definitionId"],"partitionId":job.arguments["partitionId"],"planDigest":job.arguments["planDigest"],"implementationId":job.implementation,"datasets":{"practice":outputs["practice-dataset"],"championship":outputs["championship-dataset"],"exhibition":outputs["exhibition-dataset"]},"reconciliations":{"practice":outputs["practice-reconciliation"],"championship":outputs["championship-reconciliation"],"exhibition":outputs["exhibition-reconciliation"]}});
        let frozen_id = self.put(db, &encoded(&frozen)?, "frozen-preparation-dataset-v2")?;
        let recipe_id=self.put(db,&encoded(&json!({"format":"preparation-recipe-v2","frozenDatasetId":frozen_id,"recipe":m["recipe"],"partition":job.arguments["partition"],"stride":job.arguments["options"]["stride"].as_u64().unwrap_or(1)}))?,"preparation-recipe-v2")?;
        m["frozenDatasetId"] = json!(frozen_id);
        m["recipeId"] = json!(recipe_id);
        let mut projection = Value::Null;
        let mut reason = Value::Null;
        if m["nativeCompatible"] == true {
            let pm = json!({"schema":"tournamentai-local-stage-pair-v1","hopperId":m["hopperId"],"name":"Local prepared Hopper","createdAt":m["createdAt"],"totalBalls":m["totalBalls"],"exhibitionBalls":m["stageFiles"]["exhibition"]["count"],"practiceProfile":m["practiceProfile"],"sourceSha256":m["sourceSha256"],"practice":m["stageFiles"]["practice"],"championship":m["stageFiles"]["championship"]});
            let config = json!({"seed":"00000000000000000000000000000000","cycles":1,"shape":{"codeLines":4,"constants":2,"variables":2},"diversityPasses":0});
            let manifest = encoded(&pm)?;
            let attempt = (|| {
                let bytes = crate::local_input::encode(
                    &digest(&manifest),
                    &config,
                    &manifest,
                    &self.read_hash(outputs["practice"].as_str().unwrap())?,
                    &self.read_hash(outputs["championship"].as_str().unwrap())?,
                )?;
                self.dataset(db, &bytes)
            })();
            match attempt {
                Ok(v) => projection = v,
                Err(e) => reason = json!(e),
            }
        } else {
            reason = json!("native_pair_16mib_implementation_limit");
        }
        m["nativeProjection"] = projection.clone();
        m["nativeCompatibilityReason"] = reason.clone();
        let id = self.put(db, &encoded(&m)?, "preparation-hopper-manifest-v2")?;
        sql(db.execute("INSERT OR IGNORE INTO preparation_hoppers(id,study_id,dataset_version_id,implementation_id) VALUES(?1,?2,?3,?4)",params![id,job.study,projection["datasetVersionId"].as_str(),job.implementation]))?;
        Ok(
            json!({"hopperId":id,"frozenDatasetId":frozen_id,"recipeId":recipe_id,"nativeProjection":projection,"nativeCompatibilityReason":reason,"researchUse":job.arguments["partition"]["researchUse"]}),
        )
    }
    pub fn preparation_inspect(&self, q: &crate::preparation::Inspect) -> Result<Value> {
        let limit = q.limit.unwrap_or(10);
        if limit == 0 || limit > 10 {
            return Err("preparation_page_limit");
        }
        if q.view == "guide" {
            if q.topic.as_deref() == Some("dataplan") {
                return serde_json::from_str(include_str!(
                    "../../../../tools/preparation-worker/src/dataplan-schema.json"
                ))
                .map_err(|_| "preparation_guide");
            }
            if q.topic.as_deref().is_some_and(|s| s != "overview") {
                return Err("preparation_guide_topic");
            }
            return Ok(crate::preparation::guide());
        }
        if q.view == "status" {
            return self.preparation_status();
        }
        if ["snapshots", "studies", "attempts", "hoppers"].contains(&q.view.as_str()) {
            let (table, fields) = match q.view.as_str() {
                "snapshots" => ("raw_snapshots", "id,bytes,filename"),
                "studies" => ("preparation_studies", "id,snapshot_id,state"),
                "attempts" => ("preparation_attempts", "id,task,state"),
                _ => ("preparation_hoppers", "id,study_id,implementation_id"),
            };
            let db = self.db.lock().unwrap();
            let cursor = q.cursor.as_deref().unwrap_or("");
            if !cursor.is_empty() && !package::valid_digest(cursor) {
                return Err("preparation_cursor");
            }
            let query = format!("SELECT {fields} FROM {table} WHERE id>?1 ORDER BY id LIMIT ?2");
            let mut stmt = sql(db.prepare(&query))?;
            let values = sql(stmt.query_map(params![cursor, limit + 1], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get_ref(1)?
                        .as_str()
                        .map(str::to_string)
                        .unwrap_or_else(|_| r.get::<_, i64>(1).unwrap_or(0).to_string()),
                    r.get::<_, String>(2)?,
                ))
            }))?;
            let mut rows = Vec::new();
            for v in values {
                let (id, a, b) = sql(v)?;
                rows.push(json!({"id":id,"detail":a,"statusOrLabel":b}));
            }
            let next = if rows.len() > limit {
                rows.truncate(limit);
                rows.last().map(|v| v["id"].clone())
            } else {
                None
            };
            return Ok(
                json!({"kind":q.view,"records":rows,"nextCursor":next,"pagination":"append-only ID order; repeat discovery to include newly added lower IDs"}),
            );
        }
        let id = q.id.as_deref().ok_or("preparation_record_id")?;
        if q.view == "structure" {
            let s = self.preparation_study(id)?;
            let h = s["structureId"].as_str().ok_or("structure_unavailable")?;
            let mut data = self.preparation_read(h)?;
            let all = data["columns"].as_array().ok_or("structure_schema")?;
            let offset = q
                .cursor
                .as_deref()
                .unwrap_or("0")
                .parse::<usize>()
                .map_err(|_| "preparation_cursor")?;
            if offset > all.len() {
                return Err("preparation_cursor");
            }
            let total = all.len();
            let columns = all
                .iter()
                .skip(offset)
                .take(25)
                .cloned()
                .collect::<Vec<_>>();
            let end = offset + columns.len();
            data["columns"] = json!(columns);
            data["nextCursor"] = if end < total {
                json!(end.to_string())
            } else {
                Value::Null
            };
            data["columnCount"] = json!(total);
            return Ok(data);
        }
        if q.view == "study" {
            let mut v = self.preparation_study(id)?;
            let plan = &v["definition"]["plan"];
            let summary = if plan.is_object() {
                json!({"planVersion":plan["planVersion"],"digest":digest(&encoded(plan)?),"operations":plan["operations"].as_array().map(Vec::len),"expectedOutput":plan["expectedOutput"]})
            } else {
                Value::Null
            };
            v["definition"]["plan"] = summary;
            if let Some(items) = v["definition"]["findings"].as_array_mut() {
                let count = items.len();
                items.clear();
                v["findingsCount"] = json!(count);
            }
            if let Some(h) = v["structureId"].as_str() {
                let mut structure = self.preparation_read(h)?;
                if let Some(cols) = structure["columns"].as_array_mut() {
                    let count = cols.len();
                    cols.truncate(10);
                    let returned = cols.len();
                    structure["columnCount"] = json!(count);
                    structure["columnsReturned"] = json!(returned);
                }
                v["structure"] = structure;
            }
            return Ok(v);
        }
        if q.view == "attempt" {
            return self.preparation_attempt(id);
        }
        if q.view == "hopper" {
            let db = self.db.lock().unwrap();
            let exists: bool = sql(db.query_row(
                "SELECT EXISTS(SELECT 1 FROM preparation_hoppers WHERE id=?1)",
                [id],
                |r| r.get(0),
            ))?;
            if !exists {
                return Err("unknown_preparation_hopper");
            }
            drop(db);
            let m = self.preparation_read(id)?;
            return Ok(
                json!({"hopperId":id,"frozenDatasetId":m["frozenDatasetId"],"recipeId":m["recipeId"],"studyId":m["studyId"],"implementationId":m["implementationId"],"rawSnapshotId":m["rawSha256"],"stageFiles":m["stageFiles"],"totalBalls":m["totalBalls"],"recipe":m["recipe"],"nativeProjection":m["nativeProjection"],"nativeCompatibilityReason":m["nativeCompatibilityReason"],"PracticeProfileAvailable":true,"sealedValuesExposed":false}),
            );
        }
        if !["profile", "sample", "reconciliation"].contains(&q.view.as_str()) {
            return Err("preparation_view");
        }
        let job = self.preparation_job(id)?;
        if !["profile", "practice"].contains(&job.task.as_str()) {
            return Err("practice_view_only");
        }
        let a = self.preparation_attempt(id)?;
        if a["state"] != "completed" {
            return Err("preparation_result_unavailable");
        }
        let field = if q.view == "reconciliation" {
            "reconciliation"
        } else {
            "profile"
        };
        let artifact = a["result"][field]
            .as_str()
            .ok_or("preparation_view_unavailable")?;
        let mut data = self.preparation_read(artifact)?;
        let cols = q.columns.clone().unwrap_or_default();
        if cols.len() > 8 {
            return Err("preparation_column_page_limit");
        }
        if field == "profile" {
            let chosen: Vec<String> = if cols.is_empty() {
                data["columns"]
                    .as_array()
                    .ok_or("profile_schema")?
                    .iter()
                    .take(8)
                    .filter_map(|c| c["name"].as_str().map(str::to_string))
                    .collect()
            } else {
                cols
            };
            if q.view == "sample" {
                let rows = data["sampleRows"]
                    .as_array()
                    .ok_or("profile_schema")?
                    .iter()
                    .take(8)
                    .map(|r| {
                        Value::Object(chosen.iter().map(|c| (c.clone(), r[c].clone())).collect())
                    })
                    .collect::<Vec<_>>();
                data = json!({"columns":chosen,"sampleRows":rows,"sampleExecutionLimits":"fixed deterministic Practice sample; not computation sampling"});
            } else {
                data.as_object_mut().unwrap().remove("sampleRows");
                data["columns"] = json!(data["columns"]
                    .as_array()
                    .ok_or("profile_schema")?
                    .iter()
                    .filter(|c| chosen.iter().any(|n| c["name"] == *n))
                    .cloned()
                    .collect::<Vec<_>>());
            }
        }
        let study = job.study.ok_or("preparation_view_unavailable")?;
        Ok(
            json!({"scope":"practice","studyId":study,"data":data,"displayStringsMayBeClipped":true,"entirePracticeCohortUsedForDevelopment":true}),
        )
    }

    pub fn preparation_busy(&self) -> Result<bool> {
        let db = self.db.lock().unwrap();
        Ok(sql(db.query_row("SELECT (SELECT COUNT(*) FROM preparation_attempts WHERE state IN ('queued','running','stop_requested'))+(SELECT COUNT(*) FROM evaluation_attempts WHERE state IN ('queued','running','stop_requested'))+(SELECT COUNT(*) FROM acquisition_attempts WHERE state IN ('queued','running','stop_requested'))",[],|r|r.get::<_,i64>(0)))?>0)
    }
    pub fn preparation_status(&self) -> Result<Value> {
        Ok(
            json!({"supported":true,"contract":crate::preparation::CONTRACT,"executionLimits":ExecutionLimits::default(),"implementationLimits":{"materializedWorker":true,"noOutOfCoreTransforms":true}}),
        )
    }

    fn prep_capacity(
        &self,
        db: &Connection,
        additional: u64,
        _raw: bool,
        _p: &ExecutionLimits,
    ) -> Result<()> {
        self.capacity(db, additional, 0)
    }
    pub fn preparation_snapshot(&self, id: &str) -> Result<Value> {
        let db = self.db.lock().unwrap();
        let row: Option<(String, u64, String)> = sql(db
            .query_row(
                "SELECT manifest_hash,bytes,filename FROM raw_snapshots WHERE id=?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional())?;
        let (manifest, bytes, filename) = row.ok_or("unknown_raw_snapshot")?;
        // Interpretation belongs to the immutable snapshot, never the latest
        // retrieval of the same bytes. Fresh snapshots require explicit format metadata.
        let public_format = parse(&self.read_hash(&manifest)?)?["publicFileFormat"].clone();
        if !matches!(public_format.as_str(), Some("csv" | "tsv" | "json-records")) {
            return Err("raw_snapshot_format_corrupt");
        }
        Ok(
            json!({"snapshotId":id,"sha256":id,"manifestId":manifest,"bytes":bytes,"filename":filename,"publicFileFormat":public_format}),
        )
    }

    pub fn preparation_materialize(
        &self,
        snapshot: &str,
        destination: &Path,
        max: u64,
        cancel: &AtomicBool,
    ) -> Result<Value> {
        let info = self.preparation_snapshot(snapshot)?;
        if info["bytes"].as_u64().ok_or("raw_manifest")? > max {
            return Err("materialized_input_limit_snapshot_preserved");
        }
        let manifest = parse(&self.read_hash(info["manifestId"].as_str().unwrap())?)?;
        let mut output = io(platform::create(destination))?;
        let mut sha = Sha256::new();
        let mut total = 0u64;
        for part in manifest["chunks"].as_array().ok_or("raw_manifest")? {
            if cancel.load(Ordering::Acquire) {
                return Err("cancelled");
            }
            let bytes = self.read_hash(part["sha256"].as_str().ok_or("raw_manifest")?)?;
            if part["bytes"] != bytes.len() {
                return Err("raw_snapshot_integrity");
            }
            sha.update(&bytes);
            io(output.write_all(&bytes))?;
            total += bytes.len() as u64;
        }
        if total != info["bytes"].as_u64().unwrap() || format!("{:x}", sha.finalize()) != snapshot {
            return Err("raw_snapshot_integrity");
        }
        io(output.sync_all())?;
        Ok(info)
    }
    pub fn preparation_study(&self, id: &str) -> Result<Value> {
        let db = self.db.lock().unwrap();
        self.prep_study_db(&db, id)
    }
    fn prep_study_db(&self, db: &Connection, id: &str) -> Result<Value> {
        let row:Option<StudyRow>=sql(db.query_row("SELECT snapshot_id,revision,state,head_hash,partition_hash,structure_hash,finalization_hash FROM preparation_studies WHERE id=?1",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?))).optional())?;
        let (snapshot, revision, state, head, partition, structure, freeze) =
            row.ok_or("unknown_preparation_study")?;
        Ok(
            json!({"studyId":id,"snapshotId":snapshot,"revision":revision,"state":state,"definitionId":head,"definition":parse(&self.read_hash(&head)?)?,"partitionId":partition,"structureId":structure,"finalizationId":freeze}),
        )
    }
    pub fn preparation_define(&self, op: &PublicOperation, q: &Define) -> Result<Value> {
        self.check_available()?;
        let policy = ExecutionLimits::default();
        if encoded(&q.definition)?.len() > 24 * 1024 {
            return Err("preparation_definition_limit");
        }
        let mut db = self.db.lock().unwrap();
        if let Some(old) = Self::lookup(&db, &op.key(), &op.commitment)? {
            return Ok(old);
        }
        let (id, snapshot, revision, mut head) = if q.action == "study" {
            object_keys(&q.definition, &["title", "goal", "researchUse"])?;
            text(&q.definition, "title", 200)?;
            text(&q.definition, "goal", 1200)?;
            let research = text(&q.definition, "researchUse", 20)?;
            if research != "predictive" && research != "exploratory" {
                return Err("preparation_research_use");
            }
            let snapshot = q
                .snapshot_id
                .as_ref()
                .filter(|s| package::valid_digest(s))
                .ok_or("raw_snapshot_required")?;
            let exists: bool = sql(db.query_row(
                "SELECT EXISTS(SELECT 1 FROM raw_snapshots WHERE id=?1)",
                [snapshot],
                |r| r.get(0),
            ))?;
            if !exists {
                return Err("unknown_raw_snapshot");
            }
            (
                uid()?,
                snapshot.clone(),
                0,
                json!({"title":q.definition["title"],"goal":q.definition["goal"],"researchUse":research,"partition":null,"plan":null,"findings":[]}),
            )
        } else {
            let id = q.study_id.as_ref().ok_or("study_required")?;
            let study = self.prep_study_db(&db, id)?;
            if q.expected_revision != study["revision"].as_u64() {
                return Err("preparation_revision_conflict");
            }
            if study["finalizationId"].is_string() {
                return Err("preparation_frozen_intent");
            }
            let active:bool=sql(db.query_row("SELECT EXISTS(SELECT 1 FROM preparation_attempts WHERE study_id=?1 AND state IN ('queued','paused','running','stop_requested'))",[id],|r|r.get(0)))?;
            if active {
                return Err("preparation_study_busy");
            }
            let mut h = study["definition"].clone();
            match q.action.as_str() {
                "partition" => {
                    let disclosed: bool = sql(db.query_row(
                        "SELECT EXISTS(SELECT 1 FROM preparation_disclosures WHERE study_id=?1)",
                        [id],
                        |r| r.get(0),
                    ))?;
                    if disclosed {
                        return Err("partition_locked_after_disclosure");
                    }
                    object_keys(
                        &q.definition,
                        &[
                            "contract",
                            "researchUse",
                            "timeColumn",
                            "targetColumn",
                            "groupColumns",
                            "practiceEnd",
                            "championshipEnd",
                            "availability",
                            "bucketFrequency",
                            "cadence",
                            "observationUnit",
                            "sourceVintage",
                        ],
                    )?;
                    if q.definition["contract"] != crate::preparation::CONTRACT
                        || q.definition["researchUse"] != h["researchUse"]
                    {
                        return Err("partition_contract");
                    }
                    for k in [
                        "timeColumn",
                        "targetColumn",
                        "practiceEnd",
                        "championshipEnd",
                        "availability",
                        "cadence",
                        "observationUnit",
                        "sourceVintage",
                    ] {
                        text(&q.definition, k, 1200)?;
                    }
                    h["partition"] = q.definition.clone();
                    h["plan"] = Value::Null;
                }
                "plan" => {
                    if !study["partitionId"].is_string() {
                        return Err("validated_partition_required");
                    }
                    plan_shape(&q.definition)?;
                    h["plan"] = q.definition.clone();
                }
                "findings" => {
                    object_keys(&q.definition, &["summary", "uncertainties"])?;
                    text(&q.definition, "summary", 1200)?;
                    if q.definition["uncertainties"].as_array().is_none_or(|a| {
                        a.len() > 10 || a.iter().any(|s| s.as_str().is_none_or(|s| s.len() > 300))
                    }) {
                        return Err("preparation_findings_schema");
                    }
                    h["findings"]
                        .as_array_mut()
                        .unwrap()
                        .push(q.definition.clone());
                    if h["findings"].as_array().unwrap().len() > 20 {
                        return Err("findings_limit");
                    }
                }
                _ => return Err("preparation_definition_action"),
            }
            (
                id.clone(),
                study["snapshotId"].as_str().unwrap().to_string(),
                study["revision"].as_u64().unwrap(),
                h,
            )
        };
        head["contract"] = json!(crate::preparation::CONTRACT);
        let bytes = encoded(&head)?;
        if bytes.len() > 96 * 1024 {
            return Err("preparation_definition_limit");
        }
        self.prep_capacity(&db, bytes.len() as u64, false, &policy)?;
        let hash = self.put(&db, &bytes, "preparation-definition-v2")?;
        let tx = sql(db.transaction())?;
        let rev = revision + 1;
        if revision == 0 {
            sql(tx.execute("INSERT INTO preparation_studies(id,snapshot_id,revision,state,head_hash) VALUES(?1,?2,?3,'draft',?4)",params![id,snapshot,rev,hash]))?;
        } else {
            sql(tx.execute(
                "UPDATE preparation_studies SET revision=?2,head_hash=?3 WHERE id=?1",
                params![id, rev, hash],
            ))?;
            if q.action == "partition" {
                sql(tx.execute(
                    "UPDATE preparation_studies SET partition_hash=NULL,state='draft' WHERE id=?1",
                    [&id],
                ))?;
            }
        }
        sql(tx.execute(
            "INSERT INTO preparation_revisions VALUES(?1,?2,?3)",
            params![id, rev, hash],
        ))?;
        let receipt = json!({"studyId":id,"revision":rev,"definitionId":hash});
        Self::public_commit(&tx, op, &receipt)?;
        sql(tx.commit())?;
        Ok(receipt)
    }
}
