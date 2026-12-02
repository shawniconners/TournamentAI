use super::*;
use crate::research::{Authority, PublicOperation};
impl Archive {
    pub fn authority(&self) -> Result<Option<Authority>> {
        Self::policy(&self.db.lock().unwrap())
    }
    fn policy(db: &Connection) -> Result<Option<Authority>> {
        let body:Option<String>=sql(db.query_row("SELECT policy FROM authority_grants g JOIN current_authority a ON a.grant_id=g.id WHERE a.singleton=1",[],|r|r.get(0)).optional())?;
        body.map(|s| {
            let p: Authority = serde_json::from_str(&s).map_err(|_| "authority_content")?;
            p.validate()?;
            Ok(p)
        })
        .transpose()
    }
    pub fn authority_info(&self) -> Result<Value> {
        let db = self.db.lock().unwrap();
        let Some(policy) = Self::policy(&db)? else {
            return Ok(json!({"configured":false,"agentAdmissionAllowed":false}));
        };
        let (attempts, cycles): (i64, i64) = sql(db.query_row(
            "SELECT attempts_used,cycle_units_used FROM authority_grants WHERE id=?1",
            [&policy.grant_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        ))?;
        Ok(
            json!({"configured":true,"policy":policy,"attemptsUsed":attempts,"cycleUnitsUsed":cycles,"attemptsRemaining":policy.max_attempts.saturating_sub(attempts as u64),"cycleUnitsRemaining":policy.max_cycle_units.saturating_sub(cycles as u64),"refunds":false,"replenishment":"owner CLI only; a new grant preserves previous consumption"}),
        )
    }
    pub fn set_authority(&self, policy: &Authority) -> Result<Value> {
        self.check_available()?;
        policy.validate()?;
        let mut db = self.db.lock().unwrap();
        let body = serde_json::to_string(policy).map_err(|_| "authority_content")?;
        let existing: Option<String> = sql(db
            .query_row(
                "SELECT policy FROM authority_grants WHERE id=?1",
                [&policy.grant_id],
                |r| r.get(0),
            )
            .optional())?;
        if existing.as_ref().is_some_and(|old| old != &body) {
            return Err("grant_conflict");
        }
        let current: Option<String> = sql(db
            .query_row(
                "SELECT grant_id FROM current_authority WHERE singleton=1",
                [],
                |r| r.get(0),
            )
            .optional())?;
        if existing.is_some() && current.as_deref() != Some(&policy.grant_id) {
            return Err("grant_already_used");
        }
        let tx = sql(db.transaction())?;
        sql(tx.execute(
            "INSERT OR IGNORE INTO authority_grants(id,policy) VALUES(?1,?2)",
            params![policy.grant_id, body],
        ))?;
        sql(tx.execute("INSERT INTO current_authority(singleton,grant_id) VALUES(1,?1) ON CONFLICT(singleton) DO UPDATE SET grant_id=excluded.grant_id",[&policy.grant_id]))?;
        sql(tx.commit())?;
        drop(db);
        self.authority_info()
    }
    pub fn check_authority(&self, configs: &[Value], workers: usize, require: bool) -> Result<()> {
        Self::funding_check(&self.db.lock().unwrap(), configs, workers, require).map(|_| ())
    }
    pub(super) fn funding_check(
        db: &Connection,
        configs: &[Value],
        workers: usize,
        require: bool,
    ) -> Result<Option<(Authority, u64)>> {
        let Some(policy) = Self::policy(db)? else {
            return if require {
                Err("authority_not_configured")
            } else {
                Ok(None)
            };
        };
        let cycles = policy.workload(configs, workers)?;
        let (used, units): (i64, i64) = sql(db.query_row(
            "SELECT attempts_used,cycle_units_used FROM authority_grants WHERE id=?1",
            [&policy.grant_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        ))?;
        if (used as u64).saturating_add(configs.len() as u64) > policy.max_attempts
            || (units as u64).saturating_add(cycles) > policy.max_cycle_units
        {
            return Err("authority_exhausted");
        }
        Ok(Some((policy, cycles)))
    }
    pub(super) fn fund(
        &self,
        db: &Connection,
        jobs: &[(String, Value)],
        workers: usize,
        require: bool,
    ) -> Result<()> {
        let mut unpaid = Vec::new();
        let configs = jobs.iter().map(|(_, v)| v.clone()).collect::<Vec<_>>();
        if let Some(policy) = Self::policy(db)? {
            policy.workload(&configs, workers)?;
        } else if require {
            return Err("authority_not_configured");
        }
        for (id, config) in jobs {
            let paid: bool = sql(db.query_row(
                "SELECT EXISTS(SELECT 1 FROM attempt_funding WHERE attempt_id=?1)",
                [id],
                |r| r.get(0),
            ))?;
            if !paid {
                unpaid.push((id, config.clone()));
            }
        }
        if unpaid.is_empty() {
            return Ok(());
        }
        let values = unpaid.iter().map(|(_, v)| v.clone()).collect::<Vec<_>>();
        if let Some((policy, cycles)) = Self::funding_check(db, &values, workers, require)? {
            sql(db.execute("UPDATE authority_grants SET attempts_used=attempts_used+?2,cycle_units_used=cycle_units_used+?3 WHERE id=?1",params![policy.grant_id,unpaid.len() as i64,cycles as i64]))?;
            for (id, c) in unpaid {
                sql(db.execute(
                    "INSERT INTO attempt_funding VALUES(?1,?2,?3)",
                    params![
                        id,
                        policy.grant_id,
                        c["cycles"].as_u64().ok_or("job_config")? as i64
                    ],
                ))?;
            }
        }
        Ok(())
    }
    pub fn public_lookup(&self, op: &PublicOperation) -> Result<Option<Value>> {
        // A separate read connection allows receipt resolution during long maintenance.
        let db = open_catalog(
            &self.root.join("catalog.sqlite"),
            OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?;
        sql(db.busy_timeout(std::time::Duration::from_secs(2)))?;
        Self::lookup(&db, &op.key(), &op.commitment)
    }
    pub(super) fn public_commit(
        db: &Connection,
        op: &PublicOperation,
        outcome: &Value,
    ) -> Result<()> {
        sql(db.execute(
            "INSERT INTO operations VALUES(?1,?2,?3,'accepted',?4)",
            params![op.key(), op.kind, op.commitment, {
                let mut v = outcome.clone();
                if op.kind == "tournamentai_experiment_submit" {
                    for field in ["attemptIds", "leagueIds"] {
                        if let Some(ids) = v[field].as_array_mut() {
                            let count = ids.len();
                            ids.truncate(crate::research::MAX_PAGE);
                            v[format!("{field}Count")] = json!(count);
                            if count > crate::research::MAX_PAGE {
                                v["idsTruncated"] = json!(true);
                                v["nextAction"] = json!("List attempts filtered by experimentId to discover every accepted League.");
                            }
                        }
                    }
                }
                v["operationId"] = json!(op.id);
                v["kind"] = json!(op.kind);
                v["accepted"] = json!(true);
                if op.kind == "tournamentai_experiment_submit" {
                    v["completionEstablished"] = json!(false);
                }
                v.to_string()
            }],
        ))?;
        Ok(())
    }
    pub fn public_get(&self, id: &str) -> Result<Value> {
        if !crate::research::operation_id(id) {
            return Err("operation_identity");
        }
        let db = open_catalog(
            &self.root.join("catalog.sqlite"),
            OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?;
        sql(db.busy_timeout(std::time::Duration::from_secs(2)))?;
        let row: Option<(String, String, String)> = sql(db
            .query_row(
                "SELECT kind,state,outcome FROM operations WHERE id=?1",
                [format!("public:{id}")],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional())?;
        let (kind, state, outcome) = row.ok_or("unknown_operation")?;
        Ok(json!({"operationId":id,"kind":kind,"state":state,"outcome":parse(outcome.as_bytes())?}))
    }
    pub fn control_commit(
        &self,
        op: &PublicOperation,
        attempt: &str,
        new_state: Option<&str>,
        outcome: &Value,
    ) -> Result<Value> {
        let mut db = self.db.lock().unwrap();
        if let Some(old) = Self::lookup(&db, &op.key(), &op.commitment)? {
            return Ok(old);
        }
        let tx = sql(db.transaction())?;
        if let Some(state) = new_state {
            sql(tx.execute("UPDATE attempts SET state=?2,error=NULL WHERE id=?1 AND state IN ('queued','paused','running','stop_requested')",params![attempt,state]))?;
        }
        Self::public_commit(&tx, op, outcome)?;
        sql(tx.commit())?;
        Ok(outcome.clone())
    }
}
