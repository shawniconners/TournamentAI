use super::*;
use crate::research::{DecisionRecord, PublicOperation};

impl Archive {
    pub(super) fn decision_reference(db: &Connection, op: &PublicOperation) -> Result<()> {
        if let Some(id) = &op.decision_id {
            let exists: bool = sql(db.query_row(
                "SELECT EXISTS(SELECT 1 FROM decisions WHERE id=?1)",
                [id],
                |r| r.get(0),
            ))?;
            if !exists {
                return Err("unknown_decision");
            }
        }
        Ok(())
    }
    fn decision_read(db: &Connection, id: &str) -> Result<Value> {
        if !package::valid_digest(id) {
            return Err("decision_identity");
        }
        let row = sql(db.query_row(
            "SELECT created_at,intent,basis,rationale,origin_reference FROM decisions WHERE id=?1", [id],
            |r| Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,String>(3)?,r.get::<_,Option<String>>(4)?))
        ).optional())?.ok_or("unknown_decision")?;
        Ok(
            json!({"decisionId":id,"createdAt":row.0,"intent":row.1,"basis":row.2,"rationale":row.3,"originReference":row.4}),
        )
    }
    pub fn decision_get(&self, id: &str) -> Result<Value> {
        self.check_available()?;
        Self::decision_read(&self.db.lock().unwrap(), id)
    }
    pub fn decision_record(&self, op: &PublicOperation, q: &DecisionRecord) -> Result<Value> {
        self.check_available()?;
        let mut db = self.db.lock().unwrap();
        if let Some(old) = Self::lookup(&db, &op.key(), &op.commitment)? {
            return Ok(old);
        }
        q.validate()?;
        if q.workspace_id != self.id {
            return Err("workspace_mismatch");
        }
        if q.operation_id != op.id
            || op.kind != "tournamentai_decision_record"
            || op.decision_id.is_some()
        {
            return Err("operation_identity");
        }
        let id = uid()?;
        let tx = sql(db.transaction())?;
        sql(tx.execute("INSERT INTO decisions(id,intent,basis,rationale,origin_reference) VALUES(?1,?2,?3,?4,?5)", params![id,q.intent,q.basis,q.rationale,q.origin_reference]))?;
        let outcome = json!({"decisionId":id,"decision":Self::decision_read(&tx, &id)?});
        Self::public_commit(&tx, op, &outcome)?;
        sql(tx.commit())?;
        Ok(outcome)
    }
}

#[cfg(test)]
mod tests;
