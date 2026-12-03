use super::*;
use crate::research::{DatasetQuery, Filters, ResearchList, MAX_CHUNK, MAX_PAGE};
use base64::{engine::general_purpose::STANDARD, Engine};
fn preview(v: &Value) -> String {
    v.as_str().unwrap_or("").chars().take(160).collect()
}
pub(super) fn cursor(
    value: Option<&str>,
    workspace: &str,
    query: &Value,
) -> Result<(u64, Option<u64>)> {
    let Some(value) = value else {
        return Ok((0, None));
    };
    if value.len() > 1024 || value.len() % 2 != 0 || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("research_cursor");
    }
    let raw = (0..value.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&value[i..i + 2], 16).map_err(|_| "research_cursor"))
        .collect::<Result<Vec<_>>>()?;
    let c = parse(&raw)?;
    if c["workspace"] != workspace
        || c["schema"] != SCHEMA
        || c["query"] != digest(encoded(query)?.as_slice())
    {
        return Err("research_cursor");
    }
    Ok((
        c["after"].as_u64().ok_or("research_cursor")?,
        Some(c["through"].as_u64().ok_or("research_cursor")?),
    ))
}
pub(super) fn next(workspace: &str, query: &Value, after: u64, through: u64) -> Result<String> {
    Ok(encoded(&json!({"workspace":workspace,"schema":SCHEMA,"query":digest(encoded(query)?.as_slice()),"after":after,"through":through}))?.iter().map(|b|format!("{b:02x}")).collect())
}
fn limit(n: Option<usize>) -> Result<usize> {
    let n = n.unwrap_or(10);
    if n == 0 || n > MAX_PAGE {
        return Err("research_query_limit");
    }
    Ok(n)
}
impl Archive {
    pub fn datasets(&self, q: &DatasetQuery) -> Result<Value> {
        self.check_available()?;
        let n = limit(q.limit)?;
        let query = json!({"dataset":q.dataset_id,"version":q.dataset_version_id});
        let (after, through) = cursor(q.cursor.as_deref(), &self.id, &query)?;
        let db = self.db.lock().unwrap();
        let high = through.unwrap_or(sql(db.query_row(
            "SELECT COALESCE(MAX(rowid),0) FROM dataset_versions",
            [],
            |r| r.get::<_, i64>(0),
        ))? as u64);
        if after > i64::MAX as u64 || high > i64::MAX as u64 {
            return Err("research_cursor");
        }
        let mut statement=sql(db.prepare("SELECT rowid,id,dataset_id,commitment,kind,manifest_hash,practice_hash,championship_hash FROM dataset_versions WHERE rowid>?1 AND rowid<=?2 AND (?3 IS NULL OR dataset_id=?3) AND (?4 IS NULL OR id=?4) ORDER BY rowid LIMIT ?5"))?;
        let rows = sql(statement.query_map(
            params![
                after as i64,
                high as i64,
                q.dataset_id,
                q.dataset_version_id,
                (n + 1) as i64
            ],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, String>(7)?,
                ))
            },
        ))?;
        let values = sql(rows.collect::<rusqlite::Result<Vec<_>>>())?;
        let more = values.len() > n;
        let mut result = Vec::new();
        let mut last = after;
        for (seq, id, dataset, commitment, kind, manifest, p, c) in values.into_iter().take(n) {
            let m = parse(&self.read_hash(&manifest)?)?;
            last = seq as u64;
            result.push(json!({"datasetId":dataset,"datasetVersionId":id,"kind":kind,"namePreview":preview(&m["name"]),"commitment":commitment,"usableForSubmission":kind=="prepared","practice":{"count":m["practice"]["count"],"sha256":p},"championship":{"count":m["championship"]["count"],"sha256":c},"practiceProfile":m["practiceProfile"],"sourceSha256":m["sourceSha256"],"integrity":"manifest_hash_verified; stage hashes checked on experiment check/admission","rawDataReturned":false}));
        }
        Ok(
            json!({"datasets":result,"nextCursor":if more{Some(next(&self.id,&query,last,high)?)}else{None},"through":high}),
        )
    }
    pub fn research_list(&self, q: &ResearchList, live: &Value) -> Result<Value> {
        self.check_available()?;
        let n = limit(q.limit)?;
        let empty = Filters {
            dataset_version_id: None,
            experiment_id: None,
            league_id: None,
            state: None,
        };
        let f = q.filters.as_ref().unwrap_or(&empty);
        if q.kind == "decisions"
            && (f.dataset_version_id.is_some()
                || f.experiment_id.is_some()
                || f.league_id.is_some()
                || f.state.is_some())
        {
            return Err("research_filter");
        }
        if f.state.is_some() && q.kind != "attempts" {
            return Err("research_filter");
        }
        let query = json!({"kind":q.kind,"dataset":f.dataset_version_id,"experiment":f.experiment_id,"league":f.league_id,"state":f.state});
        let (after, through) = cursor(q.cursor.as_deref(), &self.id, &query)?;
        let (table,body)=match q.kind.as_str(){
   "decisions"=>("decisions d","d.rowid seq,d.id id,NULL experiment_id,NULL league_id,NULL dataset_version_id,NULL state,json_object('decisionId',d.id,'createdAt',d.created_at,'intentPreview',substr(d.intent,1,80)) body"),
   "experiments"=>("experiments e","e.rowid seq,e.id id,e.id experiment_id,NULL league_id,e.dataset_version_id,NULL state,json_object('experimentId',e.id,'datasetVersionId',e.dataset_version_id,'legacyBatch',e.legacy_batch,'specificationArtifactId',e.specification_hash) body"),
   "leagues"=>("leagues l JOIN experiments e ON e.id=l.experiment_id","l.rowid seq,l.id id,e.id experiment_id,l.id league_id,e.dataset_version_id,NULL state,json_object('leagueId',l.id,'experimentId',e.id,'datasetVersionId',e.dataset_version_id,'setupArtifactId',l.setup_hash) body"),
   "attempts"=>("attempts a JOIN leagues l ON l.id=a.league_id JOIN experiments e ON e.id=l.experiment_id","a.seq seq,a.id id,e.id experiment_id,l.id league_id,e.dataset_version_id,a.state state,json_object('attemptId',a.id,'leagueId',l.id,'experimentId',e.id,'datasetVersionId',e.dataset_version_id,'state',a.state,'championId',a.champion_id,'error',a.error,'retryOf',a.retry_of,'createdAt',a.created_at) body"),
   "champions"=>("champions c JOIN attempts a ON a.id=c.attempt_id JOIN leagues l ON l.id=a.league_id JOIN experiments e ON e.id=l.experiment_id","c.rowid seq,c.id id,e.id experiment_id,l.id league_id,e.dataset_version_id,NULL state,json_object('championId',c.id,'attemptId',c.attempt_id,'leagueId',l.id,'experimentId',e.id,'championFingerprint',c.champion_fingerprint,'provenanceFingerprint',c.provenance_fingerprint) body"),
   _=>return Err("research_kind"),
  };
        let db = self.db.lock().unwrap();
        let view = format!("SELECT {body} FROM {table}");
        let high = through.unwrap_or(sql(db.query_row(
            &format!("SELECT COALESCE(MAX(seq),0) FROM ({view})"),
            [],
            |r| r.get::<_, i64>(0),
        ))? as u64);
        if after > i64::MAX as u64 || high > i64::MAX as u64 {
            return Err("research_cursor");
        }
        let mut statement=sql(db.prepare(&format!("SELECT seq,body FROM ({view}) WHERE seq>?1 AND seq<=?2 AND (?3 IS NULL OR dataset_version_id=?3) AND (?4 IS NULL OR experiment_id=?4) AND (?5 IS NULL OR league_id=?5) AND (?6 IS NULL OR state=?6) ORDER BY seq LIMIT ?7")))?;
        let rows = sql(statement.query_map(
            params![
                after as i64,
                high as i64,
                f.dataset_version_id,
                f.experiment_id,
                f.league_id,
                f.state,
                (n + 1) as i64
            ],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)),
        ))?;
        let values = sql(rows.collect::<rusqlite::Result<Vec<_>>>())?;
        let more = values.len() > n;
        let mut last = after;
        let mut result = Vec::new();
        for (seq, raw) in values.into_iter().take(n) {
            last = seq as u64;
            let mut value = parse(raw.as_bytes())?;
            if q.kind == "attempts" {
                Self::live_view(&mut value, live);
            }
            result.push(value);
        }
        Ok(
            json!({"kind":q.kind,"records":result,"nextCursor":if more{Some(next(&self.id,&query,last,high)?)}else{None},"through":high,"consistency":"fixed record high-water mark; states are current per page"}),
        )
    }
    fn live_view(value: &mut Value, live: &Value) {
        let job = live["jobs"]
            .as_array()
            .and_then(|jobs| jobs.iter().find(|j| j["attemptId"] == value["attemptId"]));
        value["live"]=job.map(|j|json!({"state":j["state"],"resultAvailable":j["resultAvailable"],"resultSha256":j["resultSha256"]})).unwrap_or(Value::Null);
        value["elapsedMs"] = job.map_or(Value::Null, |j| j["elapsedMs"].clone());
        value["progress"] = job.map_or(Value::Null, |j| j["progress"].clone());
        value["progressTimestampRecorded"] = json!(false);
    }
    pub fn research_get(&self, kind: &str, id: &str, live: &Value) -> Result<Value> {
        if kind == "decision" {
            return self.decision_get(id);
        }
        if kind == "operation" {
            return self.public_get(id);
        }
        match kind {
            "attempt" => {
                let mut v = self.attempt(id)?;
                let db = self.db.lock().unwrap();
                let (experiment,dataset,retry,error,created):(String,String,Option<String>,Option<String>,String)=sql(db.query_row("SELECT e.id,e.dataset_version_id,a.retry_of,a.error,a.created_at FROM attempts a JOIN leagues l ON l.id=a.league_id JOIN experiments e ON e.id=l.experiment_id WHERE a.id=?1",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))))?;
                drop(db);
                v["experimentId"] = json!(experiment);
                v["datasetVersionId"] = json!(dataset);
                v["retryOf"] = json!(retry);
                v["error"] = json!(error);
                v["createdAt"] = json!(created);
                let setup = v["setup"].take();
                v["configuration"] = setup["config"].clone();
                v["scientificVersions"] = json!({"micro":"micro-league-v2","engine":setup["engineVersion"],"tennis":setup["tennisVersion"]});
                v["initialization"] = setup["birth"]["initialization"].clone();
                Self::live_view(&mut v, live);
                if v["state"] == "completed" {
                    let r = parse(&self.result(id)?)?;
                    v["result"] = json!({"matches":r["matches"],"points":r["points"],"shots":r["shots"],"runtimeErrors":r["runtimeErrors"],"completedCycles":r["completed"],"championFingerprint":r["championFingerprint"],"provenanceFingerprint":r["provenanceFingerprint"],"championship":r["championship"],"integrity":"hashes and original scientific fingerprints verified; no independent replay"});
                }
                Ok(v)
            }
            "champion" => {
                let c = self.champion(id)?;
                let db = self.db.lock().unwrap();
                let player: String = sql(db.query_row(
                    "SELECT player_hash FROM champions WHERE id=?1",
                    [id],
                    |r| r.get(0),
                ))?;
                Ok(
                    json!({"championId":id,"attemptId":c["attemptId"],"leagueId":c["leagueId"],"configuration":c["config"],"birth":c["birth"],"scientificVersions":{"micro":c["microVersion"],"engine":c["engineVersion"],"tennis":c["tennisVersion"]},"championFingerprint":c["championFingerprint"],"provenanceFingerprint":c["provenanceFingerprint"],"artifacts":{"player":player,"result":c["resultHash"],"input":c["inputHash"]},"completePlayerReturned":false,"integrity":"Player and result verified against original scientific fingerprints"}),
                )
            }
            "experiment" => {
                let db = self.db.lock().unwrap();
                let row:Option<(String,String,String)>=sql(db.query_row("SELECT specification_hash,dataset_version_id,legacy_batch FROM experiments WHERE id=?1",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional())?;
                let (hash, dataset, batch) = row.ok_or("unknown_experiment")?;
                drop(db);
                let bytes = self.read_hash(&hash)?;
                let spec = if bytes.len() <= 8192 {
                    parse(&bytes)?
                } else {
                    Value::Null
                };
                Ok(
                    json!({"experimentId":id,"datasetVersionId":dataset,"legacyBatch":batch,"specificationArtifactId":hash,"specification":spec,"specificationBytes":bytes.len(),"specificationOmitted":bytes.len()>8192,"interpretation":"Query attempts separately. Acceptance does not establish completion or predictive improvement."}),
                )
            }
            "league" => {
                let db = self.db.lock().unwrap();
                let row: Option<(String, String)> = sql(db
                    .query_row(
                        "SELECT experiment_id,setup_hash FROM leagues WHERE id=?1",
                        [id],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .optional())?;
                let (experiment, hash) = row.ok_or("unknown_league")?;
                drop(db);
                let mut setup = parse(&self.read_hash(&hash)?)?;
                setup["source"].as_object_mut().map(|m| m.remove("name"));
                Ok(
                    json!({"leagueId":id,"experimentId":experiment,"setupArtifactId":hash,"setup":setup}),
                )
            }
            _ => Err("research_kind"),
        }
    }
    pub fn artifact_chunk(&self, id: &str, offset: u64, length: usize) -> Result<Value> {
        if length == 0 || length > MAX_CHUNK {
            return Err("artifact_chunk_limit");
        }
        let kind: Option<String> = sql(self
            .db
            .lock()
            .unwrap()
            .query_row("SELECT kind FROM artifacts WHERE hash=?1", [id], |r| {
                r.get(0)
            })
            .optional())?;
        let kind = kind.ok_or("unknown_artifact")?;
        if !matches!(
            kind.as_str(),
            "frozen-player-v1"
                | "micro-league-result-v1"
                | "effective-league-setup"
                | "experiment-specification"
        ) {
            return Err("artifact_access_denied");
        }
        let bytes = self.read_hash(id)?;
        if offset > bytes.len() as u64 {
            return Err("artifact_offset");
        }
        let start = offset as usize;
        let end = (start + length).min(bytes.len());
        Ok(
            json!({"artifactId":id,"sha256":id,"kind":kind,"verificationScope":"The runtime rehashed the complete archived artifact against its SHA-256 identity. This response does not establish independent caller rehashing or League replay.","encoding":"base64","offset":offset,"bytes":end-start,"totalBytes":bytes.len(),"content":STANDARD.encode(&bytes[start..end]),"eof":end==bytes.len()}),
        )
    }
    pub fn storage_info(&self) -> Result<Value> {
        let db = self.db.lock().unwrap();
        let used: i64 = sql(db.query_row(
            "SELECT COALESCE(SUM(bytes),0) FROM artifacts",
            [],
            |r| r.get(0),
        ))?;
        let pending:i64=sql(db.query_row("SELECT COUNT(*) FROM attempts WHERE state IN ('queued','paused','running','stop_requested')",[],|r|r.get(0)))?;
        let implementation_bytes:i64=sql(db.query_row("SELECT COALESCE(SUM(bytes),0) FROM artifacts WHERE kind IN ('implementation-file-v1','implementation-manifest-v1','implementation-file-v2','implementation-manifest-v2')",[],|r|r.get(0)))?;
        let prep_reserved:u64=sql(db.query_row("SELECT COALESCE(SUM(reserved_bytes),0) FROM preparation_attempts WHERE state IN ('queued','paused','running','stop_requested')",[],|r|r.get(0)))?;
        let eval_reserved:u64=sql(db.query_row("SELECT COALESCE(SUM(reserved_bytes),0) FROM evaluation_attempts WHERE state IN ('queued','paused','running','stop_requested')",[],|r|r.get(0)))?;
        let eval_temporary:u64=sql(db.query_row("SELECT COALESCE(SUM(temporary_reserved_bytes),0) FROM evaluation_attempts WHERE state IN ('queued','paused','running','stop_requested')",[],|r|r.get(0)))?;
        let prep_temporary:u64=sql(db.query_row("SELECT COALESCE(SUM(temporary_reserved_bytes),0) FROM preparation_attempts WHERE state IN ('queued','paused','running','stop_requested')",[],|r|r.get(0)))?;
        let (acq_reserved,acq_temporary):(u64,u64)=sql(db.query_row("SELECT COALESCE(SUM(reserved_bytes),0), COALESCE(SUM(temporary_reserved_bytes),0) FROM acquisition_attempts",[],|r|Ok((r.get(0)?,r.get(1)?))))?;
        Ok(
            json!({"registeredArtifactBytes":used,"reservedResultBytes":pending as u64*crate::resources::RESULT_RESERVATION_BYTES,"reservedPreparationBytes":prep_reserved,"reservedEvaluationBytes":eval_reserved,"reservedEvaluationTemporaryBytes":eval_temporary,"reservedPreparationTemporaryBytes":prep_temporary,"reservedAcquisitionBytes":acq_reserved,"reservedAcquisitionTemporaryBytes":acq_temporary,"implementationRegisteredBytes":implementation_bytes,"quotaExcludesCatalogAndOrphans":true,"physicalFreeBytes":io(platform::free(&self.root))?,"minimumPhysicalHeadroomBytes":HEADROOM,"units":"bytes; reservations are requirements, not current disk usage"}),
        )
    }
}
