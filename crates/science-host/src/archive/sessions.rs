use super::*;
impl Archive {
    pub fn shutdown_waiting(&self) -> Result<()> {
        let db = self.db.lock().unwrap();
        sql(db.execute_batch("BEGIN IMMEDIATE;
            UPDATE attempts SET state='stopped' WHERE state IN ('queued','paused');
            UPDATE preparation_attempts SET state='stopped',reserved_bytes=0,temporary_reserved_bytes=0 WHERE state IN ('queued','paused');
            UPDATE evaluation_attempts SET state='stopped',reserved_bytes=0,temporary_reserved_bytes=0 WHERE state IN ('queued','paused');
            UPDATE acquisition_attempts SET state='stopped' WHERE state IN ('queued','paused');
            COMMIT;"))?;
        Ok(())
    }

    pub fn begin_session(&self, id: &str, resident: bool) -> Result<()> {
        let db = self.db.lock().unwrap();
        sql(db.execute("UPDATE runtime_sessions SET exit_kind='unclean',ended_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE ended_at IS NULL",[]))?;
        sql(db.execute(
            "INSERT INTO runtime_sessions(id,build,resident) VALUES(?1,?2,?3)",
            params![id, self.build.to_string(), resident],
        ))?;
        Ok(())
    }
    pub fn sample_session(&self, id: &str, sample: &Value, end: Option<&str>) -> Result<()> {
        let db = self.db.lock().unwrap();
        sql(db.execute("UPDATE runtime_sessions SET uptime_ms=?2,cpu_user_100ns=?3,cpu_kernel_100ns=?4,measurement_error=?5,exit_kind=?6,ended_at=CASE WHEN ?6 IS NULL THEN NULL ELSE strftime('%Y-%m-%dT%H:%M:%fZ','now') END WHERE id=?1",params![id,sample["uptimeMs"].as_u64().unwrap_or(0) as i64,sample["cpuUser100ns"].as_u64().map(|n|n as i64),sample["cpuKernel100ns"].as_u64().map(|n|n as i64),if sample["cpuAvailable"]==true{None}else{Some("process_cpu_unavailable")},end]))?;
        Ok(())
    }
    pub fn sessions(&self, after: &str, limit: usize) -> Result<Value> {
        if limit == 0 || limit > 25 || (!after.is_empty() && !package::valid_digest(after)) {
            return Err("session_page");
        }
        let db = self.db.lock().unwrap();
        let mut stmt=sql(db.prepare("SELECT id,resident,started_at,ended_at,exit_kind,uptime_ms,cpu_user_100ns,cpu_kernel_100ns,measurement_error FROM runtime_sessions WHERE id>?1 ORDER BY id LIMIT ?2"))?;
        let rows=sql(stmt.query_map(params![after,limit as i64],|r|Ok(json!({"sessionId":r.get::<_,String>(0)?,"resident":r.get::<_,bool>(1)?,"startedAt":r.get::<_,String>(2)?,"endObservedAt":r.get::<_,Option<String>>(3)?,"exitKind":r.get::<_,Option<String>>(4)?,"lastUptimeMs":r.get::<_,i64>(5)?,"cpuUser100ns":r.get::<_,Option<i64>>(6)?,"cpuKernel100ns":r.get::<_,Option<i64>>(7)?,"measurementError":r.get::<_,Option<String>>(8)?}))))?;
        let items = rows.map(sql).collect::<Result<Vec<_>>>()?;
        Ok(
            json!({"items":items,"nextAfter":items.last().map(|i|&i["sessionId"]),"uncleanEndTimeIsDetectionTime":true,"samplesExcludeUnobservedCrashTail":true}),
        )
    }
}
