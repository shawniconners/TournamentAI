//! Small metadata queries on acceptance or explicit human request; never poll artifacts.
use super::*;
const ACTIVITIES:&str="
 SELECT a.id,a.created_at,a.state,'league' kind,'' task,a.label label,o.decision_id
 FROM attempts a LEFT JOIN operations o ON o.id=a.operation_id
 UNION ALL
 SELECT a.id,a.created_at,a.state,'preparation',a.task,'Preparing '||s.filename,o.decision_id
 FROM preparation_attempts a LEFT JOIN preparation_studies p ON p.id=a.study_id LEFT JOIN raw_snapshots s ON s.id=p.snapshot_id LEFT JOIN operations o ON o.id=a.operation_key
 UNION ALL
 SELECT a.id,a.created_at,a.state,'exhibition','','Comparing predictions',o.decision_id
 FROM evaluation_attempts a LEFT JOIN operations o ON o.id=a.operation_key
 UNION ALL
 SELECT a.id,a.created_at,a.state,'acquisition','','Downloading '||r.source_id,o.decision_id
 FROM acquisition_attempts a JOIN acquisition_runs r ON r.id=a.run_id LEFT JOIN operations o ON o.id=a.operation_key";
fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    let label: Option<String> = r.get(5)?;
    Ok(
        json!({"id":r.get::<_,String>(0)?,"createdAt":r.get::<_,String>(1)?,"state":r.get::<_,String>(2)?,"kind":r.get::<_,String>(3)?,"task":r.get::<_,String>(4)?,"label":label.unwrap_or_else(||"Preparing data".into()).chars().take(160).collect::<String>(),"decisionId":r.get::<_,Option<String>>(6)?}),
    )
}
impl Archive {
    pub fn activity_brief(&self, id: &str) -> Result<Value> {
        let db = self.db.lock().unwrap();
        sql(db
            .query_row(
                &format!("SELECT * FROM ({ACTIVITIES}) WHERE id=?1"),
                [id],
                row,
            )
            .optional())?
        .ok_or("unknown_activity")
    }
    pub fn monitor_recent(&self) -> Result<Value> {
        self.check_available()?;
        let db = self.db.lock().unwrap();
        let mut statement=sql(db.prepare(&format!("SELECT * FROM ({ACTIVITIES}) WHERE state NOT IN ('queued','running','stop_requested') ORDER BY created_at DESC,id DESC LIMIT 20")))?;
        let rows = sql(statement.query_map([], row))?;
        Ok(json!({"activities":sql(rows.collect::<rusqlite::Result<Vec<_>>>())?,"limit":20}))
    }
    pub fn monitor_detail(&self, id: &str) -> Result<Value> {
        self.check_available()?;
        let mut info = self.activity_brief(id)?;
        info["decision"] = match info["decisionId"].as_str() {
            Some(id) => self.decision_get(id)?,
            None => Value::Null,
        };
        if let Some(decision) = info["decisionId"].as_str() {
            let db = self.db.lock().unwrap();
            let mut statement=sql(db.prepare(&format!("SELECT * FROM ({ACTIVITIES}) WHERE decision_id=?1 AND id<>?2 ORDER BY created_at DESC LIMIT 5")))?;
            let related = sql(statement.query_map(params![decision, id], row))?;
            info["relatedActivities"] = json!(sql(related.collect::<rusqlite::Result<Vec<_>>>())?);
        }
        Ok(info)
    }
}
