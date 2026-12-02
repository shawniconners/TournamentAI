//! Immutable evaluation definitions, atomic authority and append-only disclosure.
use super::*;
use crate::exhibition::{self, Job, Policy, Spec, DEFINITION_LIMIT, RESULT_LIMIT};
use crate::research::PublicOperation;
use tournamentai_exhibition_v1::{canonical as scientific_json, fingerprint};
#[cfg(test)]
mod tests;
type AttemptRow = (
    String,
    String,
    String,
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);
fn policy(db: &Connection) -> Result<Policy> {
    let s:Option<String>=sql(db.query_row("SELECT policy FROM evaluation_grants g JOIN evaluation_owner o ON o.grant_id=g.id WHERE o.singleton=1",[],|r|r.get(0)).optional())?;
    serde_json::from_str(&s.ok_or("evaluation_authority_required")?)
        .map_err(|_| "evaluation_policy_corrupt")
}
fn history_unknown(db: &Connection) -> Result<bool> {
    sql(db.query_row("SELECT EXISTS(SELECT 1 FROM observation_history_gaps) OR EXISTS(SELECT 1 FROM preparation_exposure_state x WHERE NOT EXISTS(SELECT 1 FROM observation_coverage c WHERE c.snapshot_id=x.snapshot_id)) OR EXISTS(SELECT 1 FROM experiments e WHERE NOT EXISTS(SELECT 1 FROM preparation_hoppers h JOIN preparation_studies s ON s.id=h.study_id JOIN observation_coverage c ON c.snapshot_id=s.snapshot_id WHERE h.dataset_version_id=e.dataset_version_id))",[],|r|r.get(0)))
}
fn event(
    db: &Connection,
    evaluation: &str,
    attempt: Option<&str>,
    kind: &str,
    detail: Value,
) -> Result<()> {
    sql(db.execute(
        "INSERT INTO evaluation_events(evaluation_id,attempt_id,kind,detail) VALUES(?1,?2,?3,?4)",
        params![evaluation, attempt, kind, detail.to_string()],
    ))?;
    Ok(())
}
fn validate_summary(v: &Value, definition: &Value) -> Result<()> {
    let allowed = |v: &Value, keys: &[&str]| {
        v.as_object()
            .is_some_and(|m| m.keys().all(|k| keys.contains(&k.as_str())))
    };
    if !allowed(
        v,
        &[
            "version",
            "baselineVersion",
            "metricVersion",
            "comparisonVersion",
            "evaluationId",
            "totalBalls",
            "candidates",
            "interpretation",
        ],
    ) || v["version"] != exhibition::VERSION
        || v["baselineVersion"] != exhibition::BASELINE_VERSION
        || v["metricVersion"] != exhibition::METRIC_VERSION
        || v["comparisonVersion"] != exhibition::COMPARISON_VERSION
    {
        return Err("evaluation_result_integrity");
    }
    let count = definition["exhibition"]["count"]
        .as_u64()
        .ok_or("evaluation_result_integrity")?;
    if v["totalBalls"] != count {
        return Err("evaluation_result_integrity");
    }
    let metrics = |v: &Value| -> Result<tournamentai_exhibition_v1::Metrics> {
        let m: tournamentai_exhibition_v1::Metrics =
            serde_json::from_value(v.clone()).map_err(|_| "evaluation_result_integrity")?;
        if m.count != count
            || !m.mae.is_finite()
            || m.mae < 0.
            || !m.rmse.is_finite()
            || m.rmse < 0.
            || m.exact_hits > count
            || m.rmse + 1e-12 * m.mae.max(1.) < m.mae
        {
            return Err("evaluation_result_integrity");
        }
        Ok(m)
    };
    let candidates = v["candidates"]
        .as_array()
        .ok_or("evaluation_result_integrity")?;
    let expected = definition["candidates"]
        .as_array()
        .ok_or("evaluation_result_integrity")?;
    if candidates.len() != expected.len() {
        return Err("evaluation_result_integrity");
    }
    for (c, d) in candidates.iter().zip(expected) {
        if !allowed(
            c,
            &[
                "kind",
                "championId",
                "championFingerprint",
                "controlsSpecificationHash",
                "originalFingerprints",
                "totalBalls",
                "champion",
                "references",
            ],
        ) || c["kind"] != "archived-champion"
            || c["championId"] != d["championId"]
            || c["championFingerprint"] != d["championFingerprint"]
            || c["controlsSpecificationHash"] != d["controlsSpecificationHash"]
            || c["totalBalls"] != count
        {
            return Err("evaluation_result_integrity");
        }
        if c["originalFingerprints"].as_array().is_none_or(|a| {
            a.len() != 2
                || a.iter()
                    .any(|h| h.as_str().is_none_or(|h| !package::valid_digest(h)))
        }) {
            return Err("evaluation_result_integrity");
        }
        let champion = metrics(&c["champion"])?;
        let refs = c["references"]
            .as_array()
            .filter(|a| a.len() == 5)
            .ok_or("evaluation_result_integrity")?;
        for (r, name) in refs.iter().zip(tournamentai_exhibition_v1::REFERENCES) {
            if !allowed(
                r,
                &[
                    "name",
                    "metrics",
                    "wins",
                    "ties",
                    "losses",
                    "maeImprovementPct",
                    "rmseImprovementPct",
                    "meanPairedAbsoluteErrorDifference",
                    "meanPairedSquaredErrorDifference",
                ],
            ) || r["name"] != name
            {
                return Err("evaluation_result_integrity");
            }
            let m = metrics(&r["metrics"])?;
            let n = ["wins", "ties", "losses"]
                .iter()
                .try_fold(0u64, |sum, key| {
                    sum.checked_add(r[*key].as_u64()?).filter(|n| *n <= count)
                })
                .ok_or("evaluation_result_integrity")?;
            if n != count
                || (m.mae == 0. && !r["maeImprovementPct"].is_null())
                || (m.rmse == 0. && !r["rmseImprovementPct"].is_null())
                || r["maeImprovementPct"].as_f64()
                    != tournamentai_exhibition_v1::improvement(champion.mae, m.mae)
                || r["rmseImprovementPct"].as_f64()
                    != tournamentai_exhibition_v1::improvement(champion.rmse, m.rmse)
                || [
                    "meanPairedAbsoluteErrorDifference",
                    "meanPairedSquaredErrorDifference",
                ]
                .iter()
                .any(|k| r[*k].as_f64().is_none_or(|n| !n.is_finite()))
            {
                return Err("evaluation_result_integrity");
            }
        }
    }
    Ok(())
}
impl Archive {
    fn evaluation_player_artifact(&self, id: &str) -> Result<String> {
        let db = self.db.lock().unwrap();
        sql(
            db.query_row("SELECT player_hash FROM champions WHERE id=?1", [id], |r| {
                r.get(0)
            }),
        )
    }
    pub fn evaluation_status(&self) -> Result<Value> {
        self.check_available()?;
        let db = self.db.lock().unwrap();
        let p = policy(&db).ok();
        let history_complete = !history_unknown(&db)?;
        let mut used = 0u64;
        let mut work = 0u64;
        if let Some(p) = &p {
            (used, work) = sql(db.query_row(
                "SELECT attempts_used,work_used FROM evaluation_grants WHERE id=?1",
                [&p.grant_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            ))?;
        }
        let pending:u64=sql(db.query_row("SELECT COUNT(*) FROM evaluation_attempts WHERE state IN ('queued','running','stop_requested')",[],|r|r.get(0)))?;
        Ok(
            json!({"supported":true,"historyCoverageComplete":history_complete,"evaluationApi":1,"contract":exhibition::VERSION,"configured":p.is_some(),"ownerPolicy":p,"defaultPolicy":Policy::default(),"attemptsUsed":used,"workUnitsUsed":work,"attemptsRemaining":p.as_ref().map(|p|p.max_attempts.saturating_sub(used)),"workUnitsRemaining":p.as_ref().map(|p|p.max_work_units.saturating_sub(work)),"pending":pending,"implementationLimits":{"artifactObjectBytes":package::MAX_PACKAGE,"definitionBytes":DEFINITION_LIMIT,"resultBytes":RESULT_LIMIT,"maxCandidates":64,"inputBytes":128*1024*1024,"concurrentEvaluations":1,"verifiedPlatforms":["windows-x64"]},"replenishment":"Owner CLI only; new immutable grants preserve consumption. Replay and funded paused activation are free; fresh retries spend; no refunds."}),
        )
    }
    pub fn set_evaluation_policy(&self, p: &Policy) -> Result<Value> {
        self.check_available()?;
        p.validate()?;
        if self.preparation_busy()? {
            return Err("runtime_busy");
        }
        let mut db = self.db.lock().unwrap();
        let text = serde_json::to_string(p).map_err(|_| "evaluation_schema")?;
        let old: Option<String> = sql(db
            .query_row(
                "SELECT policy FROM evaluation_grants WHERE id=?1",
                [&p.grant_id],
                |r| r.get(0),
            )
            .optional())?;
        if old.as_ref().is_some_and(|v| v != &text) {
            return Err("grant_conflict");
        }
        let current: Option<String> = sql(db
            .query_row(
                "SELECT grant_id FROM evaluation_owner WHERE singleton=1",
                [],
                |r| r.get(0),
            )
            .optional())?;
        if old.is_some() && current.as_deref() != Some(&p.grant_id) {
            return Err("grant_already_used");
        }
        let tx = sql(db.transaction())?;
        sql(tx.execute(
            "INSERT OR IGNORE INTO evaluation_grants(id,policy) VALUES(?1,?2)",
            params![p.grant_id, text],
        ))?;
        sql(tx.execute("INSERT INTO evaluation_owner VALUES(1,?1) ON CONFLICT(singleton) DO UPDATE SET grant_id=excluded.grant_id",[&p.grant_id]))?;
        sql(tx.commit())?;
        drop(db);
        self.evaluation_status()
    }
    /// Separate operational keys. They never replace original scientific artifacts.
    pub(super) fn record_observation_keys(
        &self,
        db: &Connection,
        snapshot: &str,
        hash: &str,
    ) -> Result<()> {
        // New metadata cannot retroactively certify an earlier exposure ledger.
        sql(db.execute("INSERT OR IGNORE INTO observation_history_gaps(snapshot_id,reason) SELECT ?1,'legacy_missing_observation_identity' WHERE NOT EXISTS(SELECT 1 FROM observation_coverage WHERE snapshot_id=?1) AND EXISTS(SELECT 1 FROM preparation_exposure_state WHERE snapshot_id=?1)",[snapshot]))?;
        let v = self.preparation_read(hash)?;
        if v["format"] != "raw-observation-overlap-v1" {
            return Err("observation_identity_format");
        }
        let mut count = 0u64;
        for stage in ["practice", "championship", "exhibition"] {
            for item in v["stages"][stage]
                .as_array()
                .ok_or("observation_identity_format")?
            {
                let origin = item["origin"]
                    .as_str()
                    .filter(|s| package::valid_digest(s))
                    .ok_or("observation_identity_format")?;
                let content = item["content"]
                    .as_str()
                    .filter(|s| package::valid_digest(s))
                    .ok_or("observation_identity_format")?;
                sql(db.execute("INSERT OR IGNORE INTO observation_roles(snapshot_id,stage,origin,content) VALUES(?1,?2,?3,?4)",params![snapshot,stage,origin,content]))?;
                count += 1;
            }
        }
        if v["sourceRows"] != count {
            return Err("observation_identity_count");
        }
        sql(db.execute("INSERT INTO observation_coverage VALUES(?1,?2) ON CONFLICT(snapshot_id) DO UPDATE SET identity_hash=excluded.identity_hash",params![snapshot,hash]))?;
        Ok(())
    }
    pub(super) fn observation_development(
        &self,
        db: &Connection,
        snapshot: &str,
        stage: &str,
    ) -> Result<()> {
        let protected:bool=sql(db.query_row("SELECT EXISTS(SELECT 1 FROM observation_roles o JOIN evaluation_seals s ON o.origin=s.origin WHERE o.snapshot_id=?1 AND o.stage=?2)",params![snapshot,stage],|r|r.get(0)))?;
        if protected {
            return Err("evaluation_holdout_protected");
        }
        sql(db.execute(
            "UPDATE observation_roles SET used=1 WHERE snapshot_id=?1 AND stage=?2",
            params![snapshot, stage],
        ))?;
        Ok(())
    }
    fn eval_exposure(&self, db: &Connection, source: &str) -> Result<&'static str> {
        let unknown: bool = sql(db.query_row(
            "SELECT NOT EXISTS(SELECT 1 FROM observation_coverage WHERE snapshot_id=?1)",
            [source],
            |r| r.get(0),
        ))?;
        if unknown || history_unknown(db)? {
            return Ok("unknown");
        }
        let used:bool=sql(db.query_row("SELECT EXISTS(SELECT 1 FROM observation_roles a JOIN observation_roles b ON a.origin=b.origin WHERE a.snapshot_id=?1 AND a.stage='exhibition' AND b.used=1) OR EXISTS(SELECT 1 FROM observation_roles a JOIN evaluation_seals s ON a.origin=s.origin WHERE a.snapshot_id=?1 AND a.stage='exhibition')",[source],|r|r.get(0)))?;
        Ok(if used { "exploratory" } else { "first-use" })
    }
    pub fn evaluation_check(&self, spec: &Spec) -> Result<Value> {
        self.check_available()?;
        if spec.evaluation_version != exhibition::VERSION
            || !package::valid_digest(&spec.hopper_id)
            || spec.candidates.is_empty()
            || spec.candidates.len() > 64
            || !["first-use", "repeated", "exploratory", "unknown"]
                .contains(&spec.research_use.as_str())
        {
            return Err("evaluation_specification");
        }
        let m = self.preparation_read(&spec.hopper_id)?;
        let (source, partition, recipe) = (
            m["rawSha256"].as_str().ok_or("evaluation_hopper")?,
            m["finalizationArguments"]["partitionId"]
                .as_str()
                .ok_or("evaluation_hopper")?,
            m["recipeId"].as_str().ok_or("evaluation_hopper")?,
        );
        {
            let db = self.db.lock().unwrap();
            let registered: bool = sql(db.query_row(
                "SELECT EXISTS(SELECT 1 FROM preparation_hoppers WHERE id=?1)",
                [&spec.hopper_id],
                |r| r.get(0),
            ))?;
            if !registered {
                return Err("evaluation_hopper");
            }
        }
        let stage = &m["stageFiles"]["exhibition"];
        let balls = stage["count"]
            .as_u64()
            .filter(|n| *n > 0)
            .ok_or("evaluation_stage")?;
        let bytes = stage["bytes"].as_u64().ok_or("evaluation_stage")?;
        let mut seen = std::collections::BTreeSet::new();
        let mut candidates = Vec::new();
        let mut work = 0u64;
        let mut input = bytes;
        for c in &spec.candidates {
            if c.kind != "archived-champion" || !seen.insert(&c.champion_id) {
                return Err("evaluation_candidate");
            }
            let champion = self.champion(&c.champion_id)?;
            if champion["microVersion"] != "micro-league-v2"
                || champion["engineVersion"] != "tai-engine-v8"
                || champion["tennisVersion"] != "tai-tennis-v9"
            {
                return Err("evaluation_scientific_version");
            }
            let attempt = self.attempt(
                champion["attemptId"]
                    .as_str()
                    .ok_or("evaluation_candidate")?,
            )?;
            // First protocol requires a source-linked training pair; future candidate kinds
            // can introduce other algorithms without changing existing immutable records.
            let input_hash = attempt["inputHash"]
                .as_str()
                .ok_or("evaluation_candidate")?;
            let dataset: Option<String> = {
                let db = self.db.lock().unwrap();
                sql(db.query_row("SELECT e.dataset_version_id FROM leagues l JOIN experiments e ON e.id=l.experiment_id WHERE l.id=?1",[champion["leagueId"].as_str().ok_or("evaluation_candidate")?],|r|r.get(0)).optional())?
            };
            if dataset.as_deref() != m["nativeProjection"]["datasetVersionId"].as_str() {
                return Err("evaluation_candidate_source");
            }
            let shape = &champion["config"]["shape"];
            let n = shape["codeLines"].as_u64().ok_or("evaluation_shape")?
                + shape["constants"].as_u64().ok_or("evaluation_shape")?
                + shape["variables"].as_u64().ok_or("evaluation_shape")?;
            let passes = champion["config"]["diversityPasses"]
                .as_u64()
                .ok_or("evaluation_shape")?;
            let units = 3u64
                .checked_mul(balls)
                .and_then(|v| v.checked_mul(n + 100))
                .and_then(|v| v.checked_add(8 * passes * n))
                .ok_or("evaluation_work_limit")?;
            work = work.checked_add(units).ok_or("evaluation_work_limit")?;
            let player_hash = self.evaluation_player_artifact(&c.champion_id)?;
            let player_bytes = self.read_hash(&player_hash)?;
            if parse(&player_bytes)? != champion["player"] {
                return Err("evaluation_champion_integrity");
            }
            input = input
                .checked_add(
                    player_bytes.len() as u64 + encoded(&champion["birth"])?.len() as u64 + 4096,
                )
                .ok_or("evaluation_input_limit")?;
            let controls = json!({"kind":"gen0-v2","seed":champion["config"]["seed"],"shape":shape,"birth":champion["birth"],"indices":[0,1],"felt":"felt-v1"});
            candidates.push(json!({"kind":c.kind,"championId":c.champion_id,"attemptId":champion["attemptId"],"playerArtifactHash":player_hash,"championFingerprint":champion["championFingerprint"],"provenanceFingerprint":champion["provenanceFingerprint"],"inputHash":input_hash,"scientificVersions":{"micro":champion["microVersion"],"engine":champion["engineVersion"],"tennis":champion["tennisVersion"]},"controls":controls,"controlsSpecificationHash":fingerprint(&controls),"workUnits":units}));
        }
        let definition = json!({"format":exhibition::VERSION,"baselineVersion":exhibition::BASELINE_VERSION,"metricVersion":exhibition::METRIC_VERSION,"comparisonVersion":exhibition::COMPARISON_VERSION,"hopperId":spec.hopper_id,"sourceSnapshotId":source,"partitionId":partition,"recipeId":recipe,"frozenDatasetId":m["frozenDatasetId"],"exhibition":stage,"order":"exact archived array order","candidates":candidates,"workUnits":work,"inputBytesUpperBound":input,"conventions":tournamentai_exhibition_v1::conventions()});
        let encoded = scientific_json(&definition).into_bytes();
        if encoded.len() as u64 > DEFINITION_LIMIT {
            return Err("evaluation_definition_limit");
        }
        let evaluation_id = digest(&encoded);
        let db = self.db.lock().unwrap();
        let p = policy(&db)?;
        let prior: Option<String> = sql(db
            .query_row(
                "SELECT id FROM evaluations WHERE id=?1",
                [&evaluation_id],
                |r| r.get(0),
            )
            .optional())?;
        let mut exposure = if prior.is_some() {
            "repeated"
        } else {
            self.eval_exposure(&db, source)?
        };
        if m["recipe"]["partition"]["researchUse"] == "exploratory" && exposure == "first-use" {
            exposure = "exploratory";
        }
        let mut reason = None;
        if spec.candidates.len() as u64 > p.max_candidates
            || balls > p.max_balls
            || bytes > p.max_stage_bytes
            || input > p.max_input_bytes
            || work > p.max_work_per_attempt
        {
            reason = Some("evaluation_workload_policy");
        }
        if exposure == "repeated" {
            if spec.research_use != "repeated" {
                reason = Some("evaluation_already_committed_use_repeated");
            }
        } else if spec.research_use == "first-use" && exposure != "first-use" {
            reason = Some("evaluation_holdout_not_first_use");
        } else if spec.research_use == "repeated" {
            reason = Some("evaluation_no_prior_definition");
        } else if spec.research_use != "first-use" && !p.allow_exploratory {
            reason = Some("evaluation_exploratory_authority_required");
        }
        let (used, used_work): (u64, u64) = sql(db.query_row(
            "SELECT attempts_used,work_used FROM evaluation_grants WHERE id=?1",
            [&p.grant_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        ))?;
        if exposure != "repeated"
            && (used >= p.max_attempts || used_work.saturating_add(work) > p.max_work_units)
        {
            reason = Some("evaluation_credit_limit");
        }
        let check_digest = fingerprint(
            &json!({"definitionHash":evaluation_id,"researchUse":spec.research_use,"exposure":exposure}),
        );
        Ok(
            json!({"valid":true,"checkDigest":check_digest,"evaluationId":evaluation_id,"definition":definition,"exposure":exposure,"plannedWorkUnits":work,"workUnitsChargedAtAcceptance":if exposure=="repeated"{0}else{work},"candidateCount":spec.candidates.len(),"totalBalls":balls,"exhibitionBytes":bytes,"inputBytesUpperBound":input,"externalExposure":"unknown","admissionAllowedByBudgetAndExposureNow":reason.is_none(),"admissionReason":reason,"capacityReserved":false,"ownerPolicy":p,"contentValidation":"No sealed observations are read, scored or disclosed by this check. Exact stage schema/order validation occurs in contained execution."}),
        )
    }
    fn evaluation_capacity(&self, db: &Connection, p: &Policy, input: u64) -> Result<()> {
        let pending:u64=sql(db.query_row("SELECT COUNT(*) FROM evaluation_attempts WHERE state IN ('queued','running','stop_requested')",[],|r|r.get(0)))?;
        if pending >= p.max_pending {
            return Err("evaluation_queue_limit");
        }
        let reserved:u64=sql(db.query_row("SELECT COALESCE(SUM(reserved_bytes),0) FROM evaluation_attempts WHERE state IN ('queued','paused','running','stop_requested')",[],|r|r.get(0)))?;
        let temporary:u64=sql(db.query_row("SELECT COALESCE(SUM(temporary_reserved_bytes),0) FROM (SELECT temporary_reserved_bytes FROM evaluation_attempts WHERE state IN ('queued','paused','running','stop_requested') UNION ALL SELECT temporary_reserved_bytes FROM preparation_attempts WHERE state IN ('queued','paused','running','stop_requested') UNION ALL SELECT temporary_reserved_bytes FROM acquisition_attempts)",[],|r|r.get(0)))?;
        let used: u64 = sql(db.query_row(
            "SELECT COALESCE(SUM(bytes),0) FROM artifacts WHERE kind LIKE 'evaluation-%'",
            [],
            |r| r.get(0),
        ))?;
        if used
            .saturating_add(reserved)
            .saturating_add(RESULT_LIMIT + DEFINITION_LIMIT)
            > p.storage_bytes
        {
            return Err("evaluation_storage_limit");
        }
        if temporary.saturating_add(input) > p.temporary_storage_bytes {
            return Err("evaluation_temporary_limit");
        }
        self.capacity(db, RESULT_LIMIT + DEFINITION_LIMIT + input, 0)?;
        if io(platform::free(&self.root))?
            < reserved
                .saturating_add(temporary)
                .saturating_add(input)
                .saturating_add(RESULT_LIMIT + DEFINITION_LIMIT)
                .saturating_add(p.physical_headroom_bytes)
        {
            return Err("insufficient_storage");
        }
        Ok(())
    }
    pub fn evaluation_admit(
        &self,
        op: &PublicOperation,
        spec: &Spec,
        expected: &str,
    ) -> Result<Option<Job>> {
        let checked = self.evaluation_check(spec)?;
        if checked["checkDigest"] != expected {
            return Err("evaluation_check_changed");
        }
        if let Some(e) = checked["admissionReason"].as_str() {
            return Err(match e {
                "evaluation_workload_policy" => "evaluation_workload_policy",
                "evaluation_already_committed_use_repeated" => {
                    "evaluation_already_committed_use_repeated"
                }
                "evaluation_holdout_not_first_use" => "evaluation_holdout_not_first_use",
                "evaluation_no_prior_definition" => "evaluation_no_prior_definition",
                "evaluation_exploratory_authority_required" => {
                    "evaluation_exploratory_authority_required"
                }
                _ => "evaluation_credit_limit",
            });
        }
        let evaluation = checked["evaluationId"].as_str().unwrap();
        let definition = &checked["definition"];
        let source = definition["sourceSnapshotId"].as_str().unwrap();
        let mut db = self.db.lock().unwrap();
        let p = policy(&db)?;
        if checked["exposure"] == "repeated" {
            let tx = sql(db.transaction())?;
            let receipt = json!({"evaluationId":evaluation,"exposure":"repeated","reused":true,"completionEstablished":false});
            Self::public_commit(&tx, op, &receipt)?;
            event(
                &tx,
                evaluation,
                None,
                "repeated_reference",
                json!({"operationId":op.key()}),
            )?;
            sql(tx.commit())?;
            return Ok(None);
        }
        self.evaluation_capacity(
            &db,
            &p,
            definition["inputBytesUpperBound"].as_u64().unwrap(),
        )?;
        let implementation = self.preserve_current(&db)?;
        let bytes = scientific_json(definition).into_bytes();
        let definition_id = self.put(&db, &bytes, "evaluation-definition-v1")?;
        if definition_id != evaluation {
            return Err("evaluation_definition_integrity");
        }
        let id = uid()?;
        let exposure = if spec.research_use == "first-use" {
            "first-use"
        } else if checked["exposure"] == "unknown" {
            "unknown"
        } else {
            "exploratory"
        };
        let tx = sql(db.transaction())?;
        if exposure == "first-use" && self.eval_exposure(&tx, source)? != "first-use" {
            return Err("evaluation_holdout_not_first_use");
        }
        sql(tx.execute(
            "INSERT INTO evaluations(id,hopper_id,snapshot_id,exposure) VALUES(?1,?2,?3,?4)",
            params![evaluation, spec.hopper_id, source, exposure],
        ))?;
        if exposure == "first-use" {
            sql(tx.execute("INSERT INTO evaluation_seals(origin,evaluation_id,snapshot_id) SELECT DISTINCT origin,?2,snapshot_id FROM observation_roles WHERE snapshot_id=?1 AND stage='exhibition'",params![source,evaluation]))?;
        }
        Self::public_commit(
            &tx,
            op,
            &json!({"evaluationId":evaluation,"attemptId":id,"exposure":exposure,"completionEstablished":false}),
        )?;
        sql(tx.execute("INSERT INTO evaluation_attempts(id,evaluation_id,operation_key,grant_id,policy,implementation_id,state,reserved_bytes,temporary_reserved_bytes) VALUES(?1,?2,?3,?4,?5,?6,'queued',?7,?8)",params![id,evaluation,op.key(),p.grant_id,serde_json::to_string(&p).unwrap(),implementation,RESULT_LIMIT,definition["inputBytesUpperBound"].as_u64()]))?;
        self.evaluation_charge(&tx, &p, definition["workUnits"].as_u64().unwrap())?;
        event(
            &tx,
            evaluation,
            Some(&id),
            "committed",
            json!({"cohortCount":spec.candidates.len(),"exposure":exposure,"externalExposure":"unknown"}),
        )?;
        sql(tx.commit())?;
        Ok(Some(Job {
            id,
            evaluation_id: evaluation.into(),
            policy: p,
            implementation,
        }))
    }
    fn evaluation_charge(&self, db: &Connection, p: &Policy, work: u64) -> Result<()> {
        let changed=sql(db.execute("UPDATE evaluation_grants SET attempts_used=attempts_used+1,work_used=work_used+?2 WHERE id=?1 AND attempts_used<?3 AND work_used<=?4",params![p.grant_id,work,p.max_attempts,p.max_work_units.checked_sub(work).ok_or("evaluation_credit_limit")?]))?;
        if changed != 1 {
            return Err("evaluation_credit_limit");
        }
        Ok(())
    }
    pub fn evaluation_job(&self, id: &str) -> Result<Job> {
        let db = self.db.lock().unwrap();
        let (evaluation, p, implementation): (String, String, String) = sql(db.query_row(
            "SELECT evaluation_id,policy,implementation_id FROM evaluation_attempts WHERE id=?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        ))?;
        Ok(Job {
            id: id.into(),
            evaluation_id: evaluation,
            policy: serde_json::from_str(&p).map_err(|_| "evaluation_policy_corrupt")?,
            implementation,
        })
    }
    pub fn evaluation_state(&self, job: &Job, state: &str) -> Result<()> {
        let mut db = self.db.lock().unwrap();
        let tx = sql(db.transaction())?;
        let changed = sql(tx.execute(
            "UPDATE evaluation_attempts SET state=?2 WHERE id=?1 AND state='queued'",
            params![job.id, state],
        ))?;
        if changed != 1 {
            return Err("evaluation_transition");
        }
        event(&tx, &job.evaluation_id, Some(&job.id), state, json!({}))?;
        sql(tx.commit())?;
        Ok(())
    }
    pub fn evaluation_turn(&self, id: &str) -> Result<bool> {
        let db = self.db.lock().unwrap();
        sql(db.query_row("SELECT NOT EXISTS(SELECT 1 FROM evaluation_attempts WHERE rowid<(SELECT rowid FROM evaluation_attempts WHERE id=?1) AND state IN ('queued','running','stop_requested'))",[id],|r|r.get(0)))
    }
    pub fn evaluation_interrupt(&self, id: &str) -> Result<()> {
        let db = self.db.lock().unwrap();
        sql(db.execute("UPDATE evaluation_attempts SET state='interrupted',error='publication_failed',error_class='operational',reserved_bytes=0,temporary_reserved_bytes=0 WHERE id=?1 AND state IN ('running','queued','stop_requested')",[id]))?;
        Ok(())
    }
    pub fn evaluation_measurement(&self, id: &str, m: &Value) -> Result<()> {
        let db = self.db.lock().unwrap();
        sql(db.execute("UPDATE evaluation_attempts SET measurement=?2 WHERE id=?1 AND state IN ('running','stop_requested')",params![id,m.to_string()]))?;
        Ok(())
    }
    pub fn evaluation_request(&self, job: &Job) -> Result<Value> {
        let definition = parse(&self.read_hash(&job.evaluation_id)?)?;
        let m = self.preparation_read(definition["hopperId"].as_str().unwrap())?;
        let bytes = self.read_hash(
            definition["exhibition"]["sha256"]
                .as_str()
                .ok_or("evaluation_stage")?,
        )?;
        if bytes.len() as u64
            != definition["exhibition"]["bytes"]
                .as_u64()
                .ok_or("evaluation_stage")?
        {
            return Err("evaluation_stage_integrity");
        }
        let balls = parse(&bytes)?;
        if balls.as_array().map(|a| a.len() as u64) != definition["exhibition"]["count"].as_u64() {
            return Err("evaluation_stage_integrity");
        }
        let mut candidates = Vec::new();
        for c in definition["candidates"].as_array().unwrap() {
            let p = self.champion(c["championId"].as_str().unwrap())?;
            if p["championFingerprint"] != c["championFingerprint"]
                || self.evaluation_player_artifact(c["championId"].as_str().unwrap())?
                    != c["playerArtifactHash"]
            {
                return Err("evaluation_champion_integrity");
            }
            candidates.push(json!({"championId":c["championId"],"shape":c["controls"]["shape"],"champion":p["player"],"birth":c["controls"]["birth"],"seed":c["controls"]["seed"]}));
        }
        let result = json!({"protocol":1,"evaluationId":job.evaluation_id,"definition":definition,"balls":balls,"candidates":candidates,"targetUnits":m["plan"]["expectedOutput"]["valueColumn"]});
        if encoded(&result)?.len() as u64 > job.policy.max_input_bytes {
            return Err("evaluation_input_limit");
        }
        Ok(result)
    }
    pub fn evaluation_finish(
        &self,
        job: &Job,
        outcome: Result<Value>,
        measurement: Value,
        class: Option<&str>,
    ) -> Result<()> {
        let mut db = self.db.lock().unwrap();
        let current: String = sql(db.query_row(
            "SELECT state FROM evaluation_attempts WHERE id=?1",
            [&job.id],
            |r| r.get(0),
        ))?;
        if !["running", "queued", "stop_requested", "stopped"].contains(&current.as_str()) {
            return Err("evaluation_transition");
        }
        let outcome = if ["stop_requested", "stopped"].contains(&current.as_str()) {
            Err("cancelled")
        } else {
            outcome
        };
        let (state, error, error_class, result) = match outcome {
            Ok(v) => {
                let definition = parse(&self.read_hash(&job.evaluation_id)?)?;
                if v["evaluationId"] != job.evaluation_id
                    || v["candidates"].as_array().map(|a| a.len())
                        != definition["candidates"].as_array().map(|a| a.len())
                {
                    return Err("evaluation_result_integrity");
                }
                validate_summary(&v, &definition)?;
                let bytes = scientific_json(&v).into_bytes();
                if bytes.len() as u64 > RESULT_LIMIT {
                    return Err("evaluation_result_limit");
                }
                let hash = self.put_with_credit(
                    &db,
                    &bytes,
                    "evaluation-result-v1",
                    -(RESULT_LIMIT as i64),
                )?;
                ("completed", None, None, Some(hash))
            }
            Err(e) => (
                if e == "cancelled" {
                    "stopped"
                } else {
                    "failed"
                },
                Some(e),
                Some(class.unwrap_or("operational")),
                None,
            ),
        };
        let tx = sql(db.transaction())?;
        sql(tx.execute("UPDATE evaluation_attempts SET state=?2,error=?3,error_class=?4,result_hash=?5,measurement=?6,reserved_bytes=0,temporary_reserved_bytes=0 WHERE id=?1",params![job.id,state,error,error_class,result,measurement.to_string()]))?;
        if state == "completed" {
            sql(tx.execute("UPDATE observation_roles SET used=1 WHERE snapshot_id=(SELECT snapshot_id FROM evaluations WHERE id=?1) AND stage='exhibition'",[&job.evaluation_id]))?;
            event(
                &tx,
                &job.evaluation_id,
                Some(&job.id),
                "published",
                json!({"resultHash":result,"disclosedAtPublication":true}),
            )?;
        } else {
            event(
                &tx,
                &job.evaluation_id,
                Some(&job.id),
                state,
                json!({"error":error,"class":error_class,"scientificCommitmentRetained":true}),
            )?;
        }
        sql(tx.commit())?;
        Ok(())
    }
    pub fn evaluation_control(
        &self,
        op: &PublicOperation,
        id: &str,
        action: &str,
    ) -> Result<Option<Job>> {
        self.check_available()?;
        let mut job = self.evaluation_job(id)?;
        let definition = parse(&self.read_hash(&job.evaluation_id)?)?;
        let mut db = self.db.lock().unwrap();
        let (state, class): (String, Option<String>) = sql(db.query_row(
            "SELECT state,error_class FROM evaluation_attempts WHERE id=?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        ))?;
        if action == "cancel" {
            let new = if ["queued", "paused"].contains(&state.as_str()) {
                "stopped"
            } else if state == "running" {
                "stop_requested"
            } else {
                &state
            };
            let tx = sql(db.transaction())?;
            sql(tx.execute("UPDATE evaluation_attempts SET state=?2,reserved_bytes=CASE WHEN ?2='stopped' THEN 0 ELSE reserved_bytes END,temporary_reserved_bytes=CASE WHEN ?2='stopped' THEN 0 ELSE temporary_reserved_bytes END,error_class=CASE WHEN ?2='stopped' THEN 'operational' ELSE error_class END WHERE id=?1",params![id,new]))?;
            Self::public_commit(
                &tx,
                op,
                &json!({"attemptId":id,"evaluationId":job.evaluation_id,"state":new,"cancellationRequested":true}),
            )?;
            event(
                &tx,
                &job.evaluation_id,
                Some(id),
                "cancellation_requested",
                json!({"state":new}),
            )?;
            sql(tx.commit())?;
            return Ok(None);
        }
        let p = policy(&db)?;
        let input = definition["inputBytesUpperBound"].as_u64().unwrap();
        if input > p.max_input_bytes
            || definition["exhibition"]["bytes"]
                .as_u64()
                .is_some_and(|n| n > p.max_stage_bytes)
            || definition["exhibition"]["count"].as_u64().unwrap() > p.max_balls
            || definition["candidates"].as_array().unwrap().len() as u64 > p.max_candidates
            || definition["workUnits"].as_u64().unwrap() > p.max_work_per_attempt
        {
            return Err("evaluation_workload_policy");
        }
        if action == "start_paused" {
            if state != "paused" {
                return Err("evaluation_recovery_state");
            }
            let current = self.preserve_current(&db)?;
            if current != job.implementation {
                return Err("evaluation_implementation_changed");
            }
            let pending:u64=sql(db.query_row("SELECT COUNT(*) FROM evaluation_attempts WHERE state IN ('queued','running','stop_requested')",[],|r|r.get(0)))?;
            if pending >= p.max_pending {
                return Err("evaluation_queue_limit");
            }
            let tx = sql(db.transaction())?;
            sql(tx.execute(
                "UPDATE evaluation_attempts SET state='queued',policy=?2 WHERE id=?1",
                params![id, serde_json::to_string(&p).unwrap()],
            ))?;
            self.capacity(&tx, 0, 0)?;
            let storage:u64=sql(tx.query_row("SELECT (SELECT COALESCE(SUM(bytes),0) FROM artifacts WHERE kind LIKE 'evaluation-%')+(SELECT COALESCE(SUM(reserved_bytes),0) FROM evaluation_attempts WHERE state IN ('queued','paused','running','stop_requested'))",[],|r|r.get(0)))?;
            let temporary:u64=sql(tx.query_row("SELECT COALESCE(SUM(temporary_reserved_bytes),0) FROM (SELECT temporary_reserved_bytes FROM preparation_attempts WHERE state IN ('queued','paused','running','stop_requested') UNION ALL SELECT temporary_reserved_bytes FROM evaluation_attempts WHERE state IN ('queued','paused','running','stop_requested') UNION ALL SELECT temporary_reserved_bytes FROM acquisition_attempts)",[],|r|r.get(0)))?;
            if storage > p.storage_bytes {
                return Err("evaluation_storage_limit");
            }
            if temporary > p.temporary_storage_bytes {
                return Err("evaluation_temporary_limit");
            }
            Self::public_commit(
                &tx,
                op,
                &json!({"attemptId":id,"evaluationId":job.evaluation_id,"fundedPausedActivation":true}),
            )?;
            event(&tx, &job.evaluation_id, Some(id), "activated", json!({}))?;
            sql(tx.commit())?;
            job.policy = p;
            return Ok(Some(job));
        }
        if action != "retry"
            || !["failed", "stopped", "interrupted"].contains(&state.as_str())
            || class.as_deref() == Some("scientific")
        {
            return Err("evaluation_recovery_state");
        }
        self.evaluation_capacity(&db, &p, input)?;
        let implementation = self.preserve_current(&db)?;
        if implementation != job.implementation {
            return Err("evaluation_implementation_changed");
        }
        let fresh = uid()?;
        let tx = sql(db.transaction())?;
        self.evaluation_charge(&tx, &p, definition["workUnits"].as_u64().unwrap())?;
        Self::public_commit(
            &tx,
            op,
            &json!({"evaluationId":job.evaluation_id,"attemptId":fresh,"retryOf":id,"completionEstablished":false}),
        )?;
        sql(tx.execute("INSERT INTO evaluation_attempts(id,evaluation_id,operation_key,retry_of,grant_id,policy,implementation_id,state,reserved_bytes,temporary_reserved_bytes) VALUES(?1,?2,?3,?4,?5,?6,?7,'queued',?8,?9)",params![fresh,job.evaluation_id,op.key(),id,p.grant_id,serde_json::to_string(&p).unwrap(),implementation,RESULT_LIMIT,input]))?;
        event(
            &tx,
            &job.evaluation_id,
            Some(&fresh),
            "retry_committed",
            json!({"retryOf":id}),
        )?;
        sql(tx.commit())?;
        Ok(Some(Job {
            id: fresh,
            evaluation_id: job.evaluation_id,
            policy: p,
            implementation,
        }))
    }
    pub fn evaluation_attempt(&self, id: &str) -> Result<Value> {
        let db = self.db.lock().unwrap();
        let row:AttemptRow=sql(db.query_row("SELECT evaluation_id,state,policy,implementation_id,operation_key,retry_of,error,error_class,measurement FROM evaluation_attempts WHERE id=?1",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?,r.get(7)?,r.get(8)?))))?;
        let exposure: String = sql(db.query_row(
            "SELECT exposure FROM evaluations WHERE id=?1",
            [&row.0],
            |r| r.get(0),
        ))?;
        Ok(
            json!({"attemptId":id,"evaluationId":row.0,"state":row.1,"policy":parse(row.2.as_bytes())?,"implementationId":row.3,"operationKey":row.4,"retryOf":row.5,"error":row.6,"errorClass":row.7,"measurement":row.8.map(|s|parse(s.as_bytes())).transpose()?,"exposure":exposure,"externalExposure":"unknown","resultAvailable":row.1=="completed","partialMetricsAvailable":false}),
        )
    }
    pub fn evaluation_inspect(&self, q: &exhibition::Inspect, results: bool) -> Result<Value> {
        self.check_available()?;
        let id = q.id.as_deref().unwrap_or("");
        match q.view.as_str() {
            "guide" => Ok(exhibition::guide()),
            "status" => self.evaluation_status(),
            "attempt" => self.evaluation_attempt(id),
            "definition" => {
                let db = self.db.lock().unwrap();
                let known: bool = sql(db.query_row(
                    "SELECT EXISTS(SELECT 1 FROM evaluations WHERE id=?1)",
                    [id],
                    |r| r.get(0),
                ))?;
                drop(db);
                if !known {
                    return Err("unknown_evaluation");
                }
                let bytes = self.read_hash(id)?;
                let text = std::str::from_utf8(&bytes).map_err(|_| "evaluation_encoding")?;
                let start = q.offset.unwrap_or(0);
                if start > bytes.len() || !text.is_char_boundary(start) {
                    return Err("evaluation_offset");
                }
                let mut end = (start + 4096).min(bytes.len());
                while !text.is_char_boundary(end) {
                    end -= 1;
                }
                Ok(
                    json!({"evaluationId":id,"sha256":id,"encoding":"utf8","offset":start,"nextOffset":end,"totalBytes":bytes.len(),"content":&text[start..end],"eof":end==bytes.len()}),
                )
            }
            "result" => {
                if !results {
                    return Err("evaluation_results_permission_required");
                }
                let mut db = self.db.lock().unwrap();
                let (evaluation, state, hash): (String, String, Option<String>) = sql(db
                    .query_row(
                    "SELECT evaluation_id,state,result_hash FROM evaluation_attempts WHERE id=?1",
                    [id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                ))?;
                if state != "completed" {
                    return Err("evaluation_result_unavailable");
                }
                let hash = hash.ok_or("evaluation_result_unavailable")?;
                let mut result = parse(&self.read_hash(&hash)?)?;
                let all = result["candidates"]
                    .as_array()
                    .ok_or("evaluation_result_integrity")?;
                let offset = q.offset.unwrap_or(0);
                if offset > all.len() {
                    return Err("evaluation_offset");
                }
                let count = all.len();
                let end = (offset + q.limit.unwrap_or(1).clamp(1, 2)).min(count);
                let page = all[offset..end].to_vec();
                result["candidates"] = json!(page);
                result["candidateCount"] = json!(count);
                result["offset"] = json!(offset);
                result["nextOffset"] = if end < count { json!(end) } else { Value::Null };
                result["resultHash"] = json!(hash);
                let tx = sql(db.transaction())?;
                event(
                    &tx,
                    &evaluation,
                    Some(id),
                    "delivered",
                    json!({"offset":offset,"through":end,"permission":"evaluation-results"}),
                )?;
                sql(tx.commit())?;
                Ok(result)
            }
            "evaluations" | "attempts" | "events" => {
                let query = json!({"view":q.view,"id":q.id});
                let (after, through) =
                    super::catalogue::cursor(q.cursor.as_deref(), &self.id, &query)?;
                let limit = q.limit.unwrap_or(10);
                if limit == 0 || limit > 10 {
                    return Err("evaluation_page_limit");
                }
                let db = self.db.lock().unwrap();
                let table = match q.view.as_str() {
                    "evaluations" => "evaluations",
                    "attempts" => "evaluation_attempts",
                    _ => "evaluation_events",
                };
                let high = through.unwrap_or(sql(db.query_row(
                    &format!("SELECT COALESCE(MAX(rowid),0) FROM {table}"),
                    [],
                    |r| r.get::<_, u64>(0),
                ))?);
                if after > i64::MAX as u64 || high > i64::MAX as u64 {
                    return Err("evaluation_cursor");
                }
                let statement=match q.view.as_str(){"evaluations"=>"SELECT rowid,json_object('evaluationId',id,'hopperId',hopper_id,'exposure',exposure,'createdAt',created_at) FROM evaluations WHERE rowid>?1 AND rowid<=?2 AND (?3 IS NULL OR id=?3) ORDER BY rowid LIMIT ?4","attempts"=>"SELECT rowid,json_object('attemptId',id,'evaluationId',evaluation_id,'state',state,'retryOf',retry_of,'createdAt',created_at) FROM evaluation_attempts WHERE rowid>?1 AND rowid<=?2 AND (?3 IS NULL OR evaluation_id=?3) ORDER BY rowid LIMIT ?4",_=>"SELECT rowid,json_object('sequence',sequence,'evaluationId',evaluation_id,'attemptId',attempt_id,'kind',kind,'detail',json(detail),'createdAt',created_at) FROM evaluation_events WHERE rowid>?1 AND rowid<=?2 AND (?3 IS NULL OR evaluation_id=?3) ORDER BY rowid LIMIT ?4"};
                let mut st = sql(db.prepare(statement))?;
                let rows = sql(st.query_map(params![after, high, q.id, limit + 1], |r| {
                    Ok((r.get::<_, u64>(0)?, r.get::<_, String>(1)?))
                }))?;
                let mut records = sql(rows.collect::<rusqlite::Result<Vec<_>>>())?;
                let more = records.len() > limit;
                records.truncate(limit);
                let end = records.last().map_or(after, |v| v.0);
                Ok(
                    json!({"records":records.iter().map(|v|parse(v.1.as_bytes())).collect::<Result<Vec<_>>>()?,"nextCursor":if more{Some(super::catalogue::next(&self.id,&query,end,high)?)}else{None},"through":high}),
                )
            }
            _ => Err("evaluation_inspect_view"),
        }
    }
}
