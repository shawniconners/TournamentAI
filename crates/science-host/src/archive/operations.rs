use super::*;
use crate::research::PublicOperation;
impl Archive {
    pub fn public_lookup(&self, op: &PublicOperation) -> Result<Option<Value>> {
        // A separate read connection allows receipt resolution during long maintenance.
        let db = open_catalog(
            &self.root.join("catalog.sqlite"),
            OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?;
        sql(db.busy_timeout(std::time::Duration::from_secs(2)))?;
        let old = Self::lookup(&db, &op.key(), &op.commitment)?;
        if old.is_none() {
            Self::decision_reference(&db, op)?;
        }
        Ok(old)
    }
    pub(super) fn public_commit(
        db: &Connection,
        op: &PublicOperation,
        outcome: &Value,
    ) -> Result<()> {
        Self::decision_reference(db, op)?;
        sql(db.execute(
            "INSERT INTO operations(id,kind,commitment,state,outcome,decision_id) VALUES(?1,?2,?3,'accepted',?4,?5)",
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
                if op.kind != "tournamentai_decision_record" { v["decisionId"] = json!(op.decision_id); }
                v["operationId"] = json!(op.id);
                v["kind"] = json!(op.kind);
                v["accepted"] = json!(true);
                if op.kind == "tournamentai_experiment_submit" {
                    v["completionEstablished"] = json!(false);
                }
                v.to_string()
            }, op.decision_id],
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
        let row: Option<(String, String, String, Option<String>)> = sql(db
            .query_row(
                "SELECT kind,state,outcome,decision_id FROM operations WHERE id=?1",
                [format!("public:{id}")],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional())?;
        let (kind, state, outcome, decision_id) = row.ok_or("unknown_operation")?;
        Ok(
            json!({"operationId":id,"decisionId":decision_id,"kind":kind,"state":state,"outcome":parse(outcome.as_bytes())?}),
        )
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
