//! Accepted immutable requests, finite authority, raw archival and bounded metadata.
#[cfg(test)]
mod tests;
use super::*;
use crate::{
    acquisition::{self, Definition, Grant, Inspect, Job},
    research::PublicOperation,
};
use sha2::{Digest, Sha256};
const META: u64 = 20 * 1024 * 1024;
type AttemptRow = (
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    String,
    String,
    Option<String>,
    String,
);
fn decode<T: serde::de::DeserializeOwned>(v: &Value) -> Result<T> {
    serde_json::from_value(v.clone()).map_err(|_| "acquisition_schema")
}
fn grant(db: &Connection, source: &str) -> Result<Grant> {
    let s:String=sql(db.query_row("SELECT g.policy FROM acquisition_sources s JOIN acquisition_grants g ON g.id=s.grant_id WHERE s.id=?1",[source],|r|r.get(0)))?;
    serde_json::from_str(&s).map_err(|_| "acquisition_grant_corrupt")
}
fn event(
    db: &Connection,
    run: &str,
    attempt: Option<&str>,
    kind: &str,
    detail: Value,
) -> Result<()> {
    sql(db.execute(
        "INSERT INTO acquisition_events(run_id,attempt_id,kind,detail) VALUES(?1,?2,?3,?4)",
        params![run, attempt, kind, detail.to_string()],
    ))?;
    Ok(())
}
fn vault_binding(binding: &str, generation: &str) -> String {
    format!("{}-{}", binding, generation)
}
fn validate_manifest(job: &Job, m: &Value) -> Result<()> {
    let bad = "acquisition_worker_manifest";
    serde_json::from_value::<acquisition::worker::Counts>(m["counts"].clone()).map_err(|_| bad)?;
    if m["version"] != acquisition::VERSION || !m["complete"].is_boolean() {
        return Err(bad);
    }
    let requests = m["counts"]["requests"].as_u64().ok_or(bad)?;
    let received = m["counts"]["receivedBytes"].as_u64().ok_or(bad)?;
    let pages = m["counts"]["pages"].as_u64().ok_or(bad)?;
    if requests > job.grant.limits.max_requests_per_attempt
        || received > job.grant.limits.max_bytes_per_attempt.saturating_add(1)
        || pages > job.grant.limits.max_pages
    {
        return Err(bad);
    }
    if !m["error"].is_null()
        && m["error"].as_str().is_none_or(|s| {
            s.len() > 100
                || !s.starts_with("acquisition_")
                || !s
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        })
    {
        return Err(bad);
    }
    let responses = m["responses"].as_array().ok_or(bad)?;
    if responses.len() as u64 > requests {
        return Err(bad);
    }
    let mut bytes = 0u64;
    for (i, r) in responses.iter().enumerate() {
        if r["filename"] != format!("response-{:06}.bin", i + 1)
            || r["status"]
                .as_u64()
                .is_none_or(|s| !(100..600).contains(&s))
            || !r["complete"].is_boolean()
        {
            return Err(bad);
        }
        bytes = bytes
            .checked_add(r["bytes"].as_u64().ok_or(bad)?)
            .ok_or(bad)?;
        if r["complete"] == true
            && r["sha256"]
                .as_str()
                .is_none_or(|s| !package::valid_digest(s))
        {
            return Err(bad);
        }
    }
    if m["complete"] == true {
        if !m["error"].is_null()
            || requests == 0
            || responses.len() as u64 != requests
            || bytes != received
            || responses.iter().any(|r| r["complete"] != true)
        {
            return Err(bad);
        }
        let p = &m["projection"];
        let (name, adapter) = match job.definition.format {
            acquisition::Format::Json { .. } => ("projection.json", acquisition::ADAPTER),
            _ => (
                responses
                    .last()
                    .and_then(|r| r["filename"].as_str())
                    .ok_or(bad)?,
                "identity-body-v1",
            ),
        };
        if p["filename"] != name
            || p["adapter"] != adapter
            || p["sha256"]
                .as_str()
                .is_none_or(|s| !package::valid_digest(s))
            || p["bytes"]
                .as_u64()
                .is_none_or(|n| n > job.grant.limits.max_snapshot_bytes)
        {
            return Err(bad);
        }
    } else if !m["error"].is_string() {
        return Err(bad);
    }
    Ok(())
}
impl Archive {
    pub fn acquisition_grant(&self, p: &Grant) -> Result<Value> {
        self.check_available()?;
        p.validate()?;
        if self.preparation_busy()? {
            return Err("runtime_busy");
        }
        let mut db = self.db.lock().unwrap();
        let text = serde_json::to_string(p).map_err(|_| "acquisition_schema")?;
        if text.len() > 16 * 1024 {
            return Err("acquisition_grant_format_limit");
        }
        if let Some(h) = &p.request_hint {
            let d = Definition {
                version: acquisition::VERSION.into(),
                source_id: p.source_id.clone(),
                title: "Owner authorized request hint".into(),
                url: h.url.clone(),
                query: h.query.clone(),
                format: h.format.clone(),
                pagination: h.pagination.clone(),
                selection: "Owner hint".into(),
                source_vintage: "Unverified".into(),
                credential_binding: p.credential_binding.clone(),
                predecessor: None,
            };
            acquisition::destination::initial(&d, p)?;
            if h.notes.len() > 2000 {
                return Err("acquisition_grant");
            }
        }
        let old: Option<String> = sql(db
            .query_row(
                "SELECT policy FROM acquisition_grants WHERE id=?1",
                [&p.grant_id],
                |r| r.get(0),
            )
            .optional())?;
        if old.as_ref().is_some_and(|s| s != &text) {
            return Err("grant_conflict");
        }
        let current: Option<String> = sql(db
            .query_row(
                "SELECT grant_id FROM acquisition_sources WHERE id=?1",
                [&p.source_id],
                |r| r.get(0),
            )
            .optional())?;
        if old.is_some() && current.as_deref() != Some(&p.grant_id) {
            return Err("grant_already_used");
        }
        let tx = sql(db.transaction())?;
        sql(tx.execute(
            "INSERT OR IGNORE INTO acquisition_grants(id,source_id,policy) VALUES(?1,?2,?3)",
            params![p.grant_id, p.source_id, text],
        ))?;
        sql(tx.execute("INSERT INTO acquisition_sources(id,grant_id) VALUES(?1,?2) ON CONFLICT(id) DO UPDATE SET grant_id=excluded.grant_id",params![p.source_id,p.grant_id]))?;
        sql(tx.commit())?;
        drop(db);
        self.acquisition_status()
    }
    pub fn acquisition_credential(
        &self,
        binding: &str,
        secret: Option<&acquisition::vault::Secret>,
    ) -> Result<Value> {
        if !acquisition::identity(binding) {
            return Err("acquisition_credential_binding");
        }
        if self.preparation_busy()? {
            return Err("runtime_busy");
        }
        let mut db = self.db.lock().unwrap();
        if let Some(secret) = secret {
            let generation = uid()?;
            acquisition::vault::save(&self.id, &vault_binding(binding, &generation), secret)?;
            let result = (|| {
                let tx = sql(db.transaction())?;
                sql(tx.execute("INSERT INTO acquisition_credential_generations(binding_id,generation) VALUES(?1,?2)",params![binding,generation]))?;
                sql(tx.execute("INSERT INTO acquisition_credentials(binding_id,generation) VALUES(?1,?2) ON CONFLICT(binding_id) DO UPDATE SET generation=excluded.generation,created_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')",params![binding,generation]))?;
                sql(tx.commit())?;
                Ok(
                    json!({"bindingId":binding,"generation":generation,"stored":true,"secretReturned":false}),
                )
            })();
            if result.is_err() {
                let _ = acquisition::vault::remove(&self.id, &vault_binding(binding, &generation));
            }
            result
        } else {
            let generations = {
                let mut s=sql(db.prepare("SELECT generation FROM acquisition_credential_generations WHERE binding_id=?1 AND removed=0"))?;
                let values = sql(s.query_map([binding], |r| r.get::<_, String>(0)))?
                    .collect::<rusqlite::Result<Vec<_>>>()
                    .map_err(|_| "archive_catalog")?;
                values
            };
            for generation in &generations {
                acquisition::vault::remove(&self.id, &vault_binding(binding, generation))?;
            }
            let tx = sql(db.transaction())?;
            sql(tx.execute(
                "UPDATE acquisition_credential_generations SET removed=1 WHERE binding_id=?1",
                [binding],
            ))?;
            sql(tx.execute(
                "DELETE FROM acquisition_credentials WHERE binding_id=?1",
                [binding],
            ))?;
            sql(tx.commit())?;
            Ok(json!({"bindingId":binding,"removed":true,"generationsRemoved":generations.len()}))
        }
    }
    pub fn acquisition_status(&self) -> Result<Value> {
        let db = self.db.lock().unwrap();
        let sources: u64 =
            sql(db.query_row("SELECT COUNT(*) FROM acquisition_sources", [], |r| r.get(0)))?;
        let pending:u64=sql(db.query_row("SELECT COUNT(*) FROM acquisition_attempts WHERE state IN ('queued','running','stop_requested')",[],|r|r.get(0)))?;
        let held:u64=sql(db.query_row("SELECT COALESCE(SUM(reserved_bytes+temporary_reserved_bytes),0) FROM acquisition_attempts",[],|r|r.get(0)))?;
        Ok(
            json!({"supported":true,"acquisitionApi":1,"version":acquisition::VERSION,"sources":sources,"pending":pending,"reservedStorageBytes":held,"defaultLimits":acquisition::Limits::default(),"implementationLimits":{"artifactObjectBytes":package::MAX_PACKAGE,"chunkBytes":crate::preparation::CHUNK,"definitionBytes":32768,"workerEnvelopeBytes":65536,"mcpRequestBytes":crate::research::MAX_REPLY,"rawManifestChunks":200000,"privateManifestBytes":META,"concurrentAcquisitions":1,"inFlightRequests":1,"verifiedPlatforms":["windows-x64"],"byteOrPageResume":false},"authority":"Owner-only immutable source grants; separate client remote-acquisition permission. Per-attempt worst-case request/body-byte reservations spend at admission, without refunds. Actual observations are separate; crash tails can be unknown."}),
        )
    }
    fn acquisition_generation(db: &Connection, d: &Definition) -> Result<Option<String>> {
        d.credential_binding
            .as_ref()
            .map(|id| {
                sql(db.query_row(
                    "SELECT generation FROM acquisition_credentials WHERE binding_id=?1",
                    [id],
                    |r| r.get(0),
                ))
            })
            .transpose()
    }
    pub fn acquisition_check(&self, d: &Definition) -> Result<Value> {
        self.check_available()?;
        d.validate()?;
        let db = self.db.lock().unwrap();
        let p = grant(&db, &d.source_id).map_err(|_| "acquisition_source_not_authorized")?;
        acquisition::destination::initial(d, &p)?;
        let generation = Self::acquisition_generation(&db, d)?;
        if let Some(id) = &d.predecessor {
            let source: String = sql(db.query_row(
                "SELECT source_id FROM acquisition_runs WHERE id=?1",
                [id],
                |r| r.get(0),
            ))?;
            if source != d.source_id {
                return Err("acquisition_predecessor_source");
            }
        }
        let bytes = encoded(&serde_json::to_value(d).map_err(|_| "acquisition_schema")?)?;
        if bytes.len() > 32 * 1024 {
            return Err("acquisition_definition_limit");
        }
        if encoded(&json!({"definition":d,"grant":p}))?.len() + 8192 > 65536 {
            return Err("acquisition_definition_envelope_limit");
        }
        let definition_hash = digest(&bytes);
        let check = digest(&encoded(
            &json!({"definitionHash":definition_hash,"grantId":p.grant_id,"credentialGeneration":generation}),
        )?);
        let used:(u64,u64,u64)=sql(db.query_row("SELECT attempts_used,requests_reserved,bytes_reserved FROM acquisition_grants WHERE id=?1",[&p.grant_id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))))?;
        let enough = used.0 < p.limits.max_attempts
            && used.1.saturating_add(p.limits.max_requests_per_attempt) <= p.limits.max_requests
            && used.2.saturating_add(p.limits.max_bytes_per_attempt) <= p.limits.max_received_bytes;
        Ok(
            json!({"valid":true,"definitionId":definition_hash,"checkDigest":check,"grantId":p.grant_id,"credentialGeneration":generation,"admissionAllowedByBudgetNow":enough,"admissionReason":if enough{None}else{Some("acquisition_credit_limit")},"capacityReserved":false,"networkRequestsMade":0,"definitionFrozenAtAcceptance":true,"policy":p,"authorityUsed":{"attempts":used.0,"requestsReserved":used.1,"bodyBytesReserved":used.2},"scientificAssurance":"Source selection/vintage are declared, not authenticated. Acquisition does not disclose values or create new holdout exemptions."}),
        )
    }
    fn acquisition_capacity(&self, db: &Connection, p: &Grant) -> Result<()> {
        let pending:u64=sql(db.query_row("SELECT COUNT(*) FROM acquisition_attempts WHERE state IN ('queued','running','stop_requested')",[],|r|r.get(0)))?;
        if pending >= p.limits.max_pending {
            return Err("acquisition_queue_limit");
        }
        let held: u64 = sql(db.query_row(
            "SELECT COALESCE(SUM(reserved_bytes),0) FROM acquisition_attempts",
            [],
            |r| r.get(0),
        ))?;
        let temporary:u64=sql(db.query_row("SELECT COALESCE(SUM(temporary_reserved_bytes),0) FROM (SELECT temporary_reserved_bytes FROM acquisition_attempts UNION ALL SELECT temporary_reserved_bytes FROM preparation_attempts UNION ALL SELECT temporary_reserved_bytes FROM evaluation_attempts)",[],|r|r.get(0)))?;
        let stored:u64=sql(db.query_row("SELECT COALESCE(SUM(bytes),0) FROM artifacts WHERE kind LIKE 'raw-%' OR kind LIKE 'acquisition-%'",[],|r|r.get(0)))?;
        let permanent = p
            .limits
            .max_bytes_per_attempt
            .saturating_add(p.limits.max_snapshot_bytes)
            .saturating_add(META);
        let staging = p
            .limits
            .max_bytes_per_attempt
            .saturating_add(p.limits.max_snapshot_bytes)
            .saturating_add(META);
        if stored.saturating_add(held).saturating_add(permanent) > p.limits.storage_bytes {
            return Err("acquisition_storage_limit");
        }
        if temporary.saturating_add(staging) > p.limits.temporary_storage_bytes {
            return Err("acquisition_temporary_limit");
        }
        if io(platform::free(&self.root))?
            < held
                .saturating_add(temporary)
                .saturating_add(permanent)
                .saturating_add(staging)
                .saturating_add(p.limits.physical_headroom_bytes)
        {
            return Err("insufficient_storage");
        }
        self.capacity(db, permanent, 0)
    }
    fn acquisition_charge(db: &Connection, p: &Grant) -> Result<()> {
        let changed=sql(db.execute("UPDATE acquisition_grants SET attempts_used=attempts_used+1,requests_reserved=requests_reserved+?2,bytes_reserved=bytes_reserved+?3 WHERE id=?1 AND attempts_used<?4 AND requests_reserved<=?5-?2 AND bytes_reserved<=?6-?3",params![p.grant_id,p.limits.max_requests_per_attempt,p.limits.max_bytes_per_attempt,p.limits.max_attempts,p.limits.max_requests,p.limits.max_received_bytes]))?;
        if changed != 1 {
            return Err("acquisition_credit_limit");
        }
        Ok(())
    }
    pub fn acquisition_admit(
        &self,
        op: &PublicOperation,
        d: &Definition,
        expected: &str,
    ) -> Result<Job> {
        let checked = self.acquisition_check(d)?;
        if checked["checkDigest"] != expected {
            return Err("acquisition_check_changed");
        }
        if checked["admissionAllowedByBudgetNow"] != true {
            return Err("acquisition_credit_limit");
        }
        let mut db = self.db.lock().unwrap();
        let p = grant(&db, &d.source_id)?;
        self.acquisition_capacity(&db, &p)?;
        let implementation = self.preserve_current(&db)?;
        let definition = self.put(
            &db,
            &encoded(&serde_json::to_value(d).map_err(|_| "acquisition_schema")?)?,
            "acquisition-definition-v1",
        )?;
        let generation = Self::acquisition_generation(&db, d)?;
        let commitment=self.put(&db,&encoded(&json!({"version":acquisition::VERSION,"definitionId":definition,"grant":p,"implementationId":implementation,"credentialGeneration":generation,"predecessor":d.predecessor,"interpretation":"fixed request selection; original representation unknown until complete retrieval; external exposure unknown"}))?,"acquisition-commitment-v1")?;
        let run = uid()?;
        let id = uid()?;
        let reserve = p
            .limits
            .max_bytes_per_attempt
            .saturating_add(p.limits.max_snapshot_bytes)
            .saturating_add(META);
        let tx = sql(db.transaction())?;
        Self::public_commit(
            &tx,
            op,
            &json!({"acquisitionId":run,"attemptId":id,"definitionId":definition,"completionEstablished":false}),
        )?;
        sql(tx.execute("INSERT INTO acquisition_runs(id,source_id,definition_hash,commitment_hash,predecessor) VALUES(?1,?2,?3,?4,?5)",params![run,d.source_id,definition,commitment,d.predecessor]))?;
        sql(tx.execute("INSERT INTO acquisition_attempts(id,run_id,operation_key,grant_id,policy,implementation_id,credential_generation,state,reserved_bytes,temporary_reserved_bytes) VALUES(?1,?2,?3,?4,?5,?6,?7,'queued',?8,?8)",params![id,run,op.key(),p.grant_id,serde_json::to_string(&p).unwrap(),implementation,generation,reserve]))?;
        Self::acquisition_charge(&tx, &p)?;
        event(
            &tx,
            &run,
            Some(&id),
            "committed",
            json!({"definitionId":definition,"grantId":p.grant_id,"operationId":op.key(),"requestsReserved":p.limits.max_requests_per_attempt,"bodyBytesReserved":p.limits.max_bytes_per_attempt}),
        )?;
        sql(tx.commit())?;
        Ok(Job {
            id,
            run,
            definition: d.clone(),
            grant: p,
            implementation,
            credential_generation: generation,
            retry_of: None,
        })
    }
    pub fn acquisition_job(&self, id: &str) -> Result<Job> {
        let db = self.db.lock().unwrap();
        let row:(String,String,String,String,Option<String>,Option<String>)=sql(db.query_row("SELECT a.run_id,r.definition_hash,a.policy,a.implementation_id,a.credential_generation,a.retry_of FROM acquisition_attempts a JOIN acquisition_runs r ON r.id=a.run_id WHERE a.id=?1",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?))))?;
        Ok(Job {
            id: id.into(),
            run: row.0,
            definition: decode(&parse(&self.read_hash(&row.1)?)?)?,
            grant: serde_json::from_str(&row.2).map_err(|_| "acquisition_grant_corrupt")?,
            implementation: row.3,
            credential_generation: row.4,
            retry_of: row.5,
        })
    }
    pub fn acquisition_secret(&self, job: &Job) -> Result<Option<String>> {
        match (
            &job.definition.credential_binding,
            &job.credential_generation,
        ) {
            (Some(binding), Some(generation)) => {
                let secret =
                    acquisition::vault::load(&self.id, &vault_binding(binding, generation))?;
                Ok(Some(secret.expose_to_worker().to_string()))
            }
            (None, None) => Ok(None),
            _ => Err("acquisition_credential_unavailable"),
        }
    }
    pub fn acquisition_turn(&self, id: &str) -> Result<bool> {
        let db = self.db.lock().unwrap();
        sql(db.query_row("SELECT NOT EXISTS(SELECT 1 FROM acquisition_attempts WHERE rowid<(SELECT rowid FROM acquisition_attempts WHERE id=?1) AND state IN ('queued','running','stop_requested'))",[id],|r|r.get(0)))
    }
    pub fn acquisition_running(&self, job: &Job) -> Result<()> {
        let mut db = self.db.lock().unwrap();
        let tx = sql(db.transaction())?;
        if sql(tx.execute(
            "UPDATE acquisition_attempts SET state='running' WHERE id=?1 AND state='queued'",
            [&job.id],
        ))? != 1
        {
            return Err("cancelled");
        }
        event(
            &tx,
            &job.run,
            Some(&job.id),
            "running",
            json!({"implementationId":job.implementation}),
        )?;
        sql(tx.commit())?;
        Ok(())
    }
    pub fn acquisition_measure(
        &self,
        id: &str,
        measurement: &Value,
        progress: &Value,
    ) -> Result<()> {
        let db = self.db.lock().unwrap();
        sql(db.execute("UPDATE acquisition_attempts SET measurement=?2,progress=?3 WHERE id=?1 AND state IN ('running','stop_requested')",params![id,measurement.to_string(),progress.to_string()]))?;
        Ok(())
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
        self.put_with_credit(
            &tx,
            bytes,
            kind,
            if accounted { 0 } else { -(bytes.len() as i64) },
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
        let manifest=self.acquisition_put(id,&encoded(&json!({"format":"tournamentai-raw-snapshot-v1","sha256":hash,"bytes":total,"chunkBytes":crate::preparation::CHUNK,"chunks":chunks}))?,"raw-manifest-v1")?;
        Ok((manifest, hash, total))
    }
    fn acquisition_archive_responses(&self, job: &Job, manifest: Option<&Value>) -> Result<()> {
        let directory = self.acquisition_stage(&job.id)?;
        if !directory.exists() {
            return Ok(());
        }
        let mut paths = io(std::fs::read_dir(&directory))?
            .map(|e| e.map(|e| e.path()))
            .collect::<std::io::Result<Vec<_>>>()
            .map_err(|_| "archive_storage")?;
        paths.sort();
        for path in paths {
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                return Err("acquisition_staging_file");
            };
            if !name.starts_with("response-") || !name.ends_with(".bin") {
                continue;
            }
            let ordinal = name
                .trim_start_matches("response-")
                .trim_end_matches(".bin")
                .parse::<u64>()
                .map_err(|_| "acquisition_staging_file")?;
            if ordinal == 0 || ordinal > job.grant.limits.max_requests_per_attempt {
                return Err("acquisition_staging_file");
            }
            let already: bool = {
                let db = self.db.lock().unwrap();
                sql(db.query_row("SELECT EXISTS(SELECT 1 FROM acquisition_responses WHERE attempt_id=?1 AND ordinal=?2)",params![job.id,ordinal],|r|r.get(0)))?
            };
            if already {
                continue;
            }
            let meta = manifest
                .and_then(|m| m["responses"].as_array())
                .and_then(|a| a.iter().find(|v| v["filename"] == name));
            let expected = meta.filter(|m| m["complete"] == true);
            let (body, sha, bytes) = self.acquisition_body(&job.id, &path, expected)?;
            let public = json!({"ordinal":ordinal,"bytes":bytes,"bodySha256":sha,"bodyManifestHash":body,"complete":expected.is_some(),"httpStatus":meta.and_then(|m|m["status"].as_u64()),"origin":meta.and_then(|m|m["origin"].as_str()).filter(|s|job.grant.routes.iter().any(|r|r.origin==*s)),"validatorsRetainedPrivately":meta.is_some_and(|m|m["validators"].is_object()),"continuationValues":"not disclosed"});
            let db = self.db.lock().unwrap();
            sql(db.execute("INSERT INTO acquisition_responses(attempt_id,ordinal,manifest_hash,public_detail) VALUES(?1,?2,?3,?4)",params![job.id,ordinal,body,public.to_string()]))?;
        }
        Ok(())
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
    pub fn acquisition_archive_interrupted(&self, id: &str) -> Result<()> {
        let job = self.acquisition_job(id)?;
        let path = self.acquisition_stage(id)?.join("manifest.json");
        let manifest = if path.exists() {
            io(platform::checked(&path))?;
            if io(std::fs::metadata(&path))?.len() > META {
                return Err("acquisition_manifest_format_limit");
            }
            let bytes = io(std::fs::read(&path))?;
            match parse(&bytes).and_then(|v| {
                validate_manifest(&job, &v)?;
                Ok(v)
            }) {
                Ok(value) => Some(value),
                Err(_) => {
                    if !bytes.is_empty() {
                        self.acquisition_put(id, &bytes, "acquisition-incomplete-manifest-v1")?;
                    }
                    None
                }
            }
        } else {
            None
        };
        self.acquisition_archive_responses(&job, manifest.as_ref())?;
        if let Some(m) = manifest {
            self.acquisition_put(id, &encoded(&m)?, "acquisition-private-manifest-v1")?;
        }
        self.acquisition_remove_stage(id)?;
        let db = self.db.lock().unwrap();
        sql(db.execute("UPDATE acquisition_attempts SET reserved_bytes=0,temporary_reserved_bytes=0 WHERE id=?1 AND state IN ('failed','stopped','interrupted')",[id]))?;
        Ok(())
    }
    pub fn acquisition_flush_partials(&self) -> Result<()> {
        let ids = {
            let db = self.db.lock().unwrap();
            let mut s=sql(db.prepare("SELECT id FROM acquisition_attempts WHERE state IN ('failed','stopped','interrupted') AND temporary_reserved_bytes>0"))?;
            let ids = sql(s.query_map([], |r| r.get::<_, String>(0)))?
                .collect::<rusqlite::Result<Vec<_>>>()
                .map_err(|_| "archive_catalog")?;
            ids
        };
        for id in ids {
            self.acquisition_archive_interrupted(&id)?;
        }
        Ok(())
    }
    pub fn acquisition_finish(
        &self,
        job: &Job,
        manifest: Option<Value>,
        measurement: Value,
        failure: Option<&str>,
    ) -> Result<()> {
        if let Some(m) = &manifest {
            validate_manifest(job, m)?;
        }
        self.acquisition_archive_responses(job, manifest.as_ref())?;
        let current = {
            let db = self.db.lock().unwrap();
            sql(db.query_row(
                "SELECT state FROM acquisition_attempts WHERE id=?1",
                [&job.id],
                |r| r.get::<_, String>(0),
            ))?
        };
        let mut error = if current == "stop_requested" || current == "stopped" {
            Some("cancelled")
        } else {
            failure
        };
        if error.is_none() {
            error = manifest.as_ref().and_then(|m| m["error"].as_str());
        }
        if error.is_none() && manifest.as_ref().is_none_or(|m| m["complete"] != true) {
            error = Some("acquisition_worker_incomplete");
        }
        let mut snapshot = None;
        let mut projection_manifest = None;
        if error.is_none() {
            let m = manifest.as_ref().ok_or("acquisition_worker_incomplete")?;
            let p = &m["projection"];
            let name = p["filename"].as_str().ok_or("acquisition_projection")?;
            if !(name == "projection.json"
                || name.starts_with("response-") && name.ends_with(".bin"))
                || name.contains(['\\', '/'])
            {
                return Err("acquisition_projection");
            }
            let (mh, sha, bytes) = self.acquisition_body(
                &job.id,
                &self.acquisition_stage(&job.id)?.join(name),
                Some(p),
            )?;
            if bytes > job.grant.limits.max_snapshot_bytes {
                return Err("acquisition_snapshot_byte_limit");
            }
            snapshot = Some((
                sha,
                bytes,
                p["suggestedFilename"]
                    .as_str()
                    .filter(|s| ["acquired.csv", "acquired.tsv", "acquired.json"].contains(s))
                    .ok_or("acquisition_projection")?
                    .to_string(),
            ));
            projection_manifest = Some(mh);
        }
        let private = manifest
            .as_ref()
            .map(|m| self.acquisition_put(&job.id, &encoded(m)?, "acquisition-private-manifest-v1"))
            .transpose()?;
        let response_count = {
            let db = self.db.lock().unwrap();
            sql(db.query_row(
                "SELECT COUNT(*) FROM acquisition_responses WHERE attempt_id=?1",
                [&job.id],
                |r| r.get::<_, u64>(0),
            ))?
        };
        let mut db = self.db.lock().unwrap();
        let tx = sql(db.transaction())?;
        let state: String = sql(tx.query_row(
            "SELECT state FROM acquisition_attempts WHERE id=?1",
            [&job.id],
            |r| r.get(0),
        ))?;
        if state == "stop_requested" || state == "stopped" {
            error = Some("cancelled");
            snapshot = None;
        }
        let result = json!({"acquisitionId":job.run,"attemptId":job.id,"snapshotId":snapshot.as_ref().map(|s|&s.0),"bytes":snapshot.as_ref().map(|s|s.1),"sourceId":job.definition.source_id,"adapter":manifest.as_ref().map(|m|&m["projection"]["adapter"]),"counts":manifest.as_ref().map(|m|&m["counts"]),"responseCount":response_count,"originalBodiesRetained":true,"privateManifestHash":private,"preparationReady":snapshot.is_some(),"historicalAvailability":"unverified","providerSnapshotAtomicity":"unverified","externalExposure":"unknown","sameDefinitionDoesNotMeanSameRepresentation":true,"completionScope":"All declared requests/pages; publisher-side omissions unverified"});
        if let Some((sha, bytes, name)) = &snapshot {
            sql(tx.execute("INSERT OR IGNORE INTO raw_snapshots(id,manifest_hash,bytes,filename) VALUES(?1,?2,?3,?4)",params![sha,projection_manifest,bytes,name]))?;
        }
        let state = if error.is_none() {
            "completed"
        } else if error == Some("cancelled") {
            "stopped"
        } else {
            "failed"
        };
        sql(tx.execute("UPDATE acquisition_attempts SET state=?2,error=?3,result=?4,measurement=?5,reserved_bytes=0,temporary_reserved_bytes=0 WHERE id=?1",params![job.id,state,error,result.to_string(),measurement.to_string()]))?;
        event(
            &tx,
            &job.run,
            Some(&job.id),
            state,
            json!({"snapshotId":snapshot.as_ref().map(|s|&s.0),"preparationReady":snapshot.is_some(),"error":error}),
        )?;
        sql(tx.commit())?;
        drop(db);
        self.acquisition_remove_stage(&job.id)?;
        Ok(())
    }
    pub fn acquisition_interrupt(&self, id: &str) -> Result<()> {
        let db = self.db.lock().unwrap();
        sql(db.execute("UPDATE acquisition_attempts SET state='interrupted',error='publication_failed' WHERE id=?1 AND state IN ('queued','running','stop_requested')",[id]))?;
        Ok(())
    }
    pub fn acquisition_control(
        &self,
        op: &PublicOperation,
        id: &str,
        action: &str,
    ) -> Result<Option<Job>> {
        let mut job = self.acquisition_job(id)?;
        let mut db = self.db.lock().unwrap();
        let state: String = sql(db.query_row(
            "SELECT state FROM acquisition_attempts WHERE id=?1",
            [id],
            |r| r.get(0),
        ))?;
        if action == "cancel" {
            let state = if state == "running" || state == "stop_requested" {
                "stop_requested"
            } else if state == "queued" || state == "paused" {
                "stopped"
            } else {
                state.as_str()
            };
            let tx = sql(db.transaction())?;
            sql(tx.execute("UPDATE acquisition_attempts SET state=?2,reserved_bytes=CASE WHEN ?2='stopped' THEN 0 ELSE reserved_bytes END,temporary_reserved_bytes=CASE WHEN ?2='stopped' THEN 0 ELSE temporary_reserved_bytes END WHERE id=?1",params![id,state]))?;
            Self::public_commit(
                &tx,
                op,
                &json!({"attemptId":id,"state":state,"creditsRefunded":false}),
            )?;
            event(
                &tx,
                &job.run,
                Some(id),
                "cancel_requested",
                json!({"state":state}),
            )?;
            sql(tx.commit())?;
            return Ok(None);
        }
        let p = grant(&db, &job.definition.source_id)?;
        acquisition::destination::initial(&job.definition, &p)?;
        if p.credential_binding != job.grant.credential_binding
            || p.authentication
                .as_ref()
                .map(|v| serde_json::to_string(v).unwrap())
                != job
                    .grant
                    .authentication
                    .as_ref()
                    .map(|v| serde_json::to_string(v).unwrap())
            || p.credential_origin != job.grant.credential_origin
            || serde_json::to_string(&p.routes).unwrap()
                != serde_json::to_string(&job.grant.routes).unwrap()
            || p.query_constraints != job.grant.query_constraints
            || p.max_redirects != job.grant.max_redirects
        {
            return Err("acquisition_recovery_authority_changed");
        }
        let current = self.preserve_current(&db)?;
        if current != job.implementation {
            return Err("acquisition_recovery_implementation_changed");
        }
        if action == "start_paused" {
            if state != "paused" {
                return Err("acquisition_not_paused");
            }
            let old = &job.grant.limits;
            let now = &p.limits;
            if now.max_requests_per_attempt < old.max_requests_per_attempt
                || now.max_bytes_per_attempt < old.max_bytes_per_attempt
                || now.max_snapshot_bytes < old.max_snapshot_bytes
                || now.memory_mib < old.memory_mib
                || now.cpu_seconds < old.cpu_seconds
                || now.wall_seconds < old.wall_seconds
                || now.max_json_page_bytes < old.max_json_page_bytes
                || now.max_pages < old.max_pages
                || now.request_seconds < old.request_seconds
                || now.physical_headroom_bytes > old.physical_headroom_bytes
            {
                return Err("acquisition_paid_work_outside_current_policy");
            }
            let pending:u64=sql(db.query_row("SELECT COUNT(*) FROM acquisition_attempts WHERE state IN ('queued','running','stop_requested')",[],|r|r.get(0)))?;
            let held: u64 = sql(db.query_row(
                "SELECT COALESCE(SUM(reserved_bytes),0) FROM acquisition_attempts",
                [],
                |r| r.get(0),
            ))?;
            let temp:u64=sql(db.query_row("SELECT COALESCE(SUM(temporary_reserved_bytes),0) FROM (SELECT temporary_reserved_bytes FROM acquisition_attempts UNION ALL SELECT temporary_reserved_bytes FROM preparation_attempts UNION ALL SELECT temporary_reserved_bytes FROM evaluation_attempts)",[],|r|r.get(0)))?;
            let stored:u64=sql(db.query_row("SELECT COALESCE(SUM(bytes),0) FROM artifacts WHERE kind LIKE 'raw-%' OR kind LIKE 'acquisition-%'",[],|r|r.get(0)))?;
            if pending >= now.max_pending
                || stored.saturating_add(held) > now.storage_bytes
                || temp > now.temporary_storage_bytes
            {
                return Err("acquisition_paid_work_outside_current_policy");
            }
            self.capacity(&db, 0, 0)?;
            let tx = sql(db.transaction())?;
            sql(tx.execute(
                "UPDATE acquisition_attempts SET state='queued' WHERE id=?1",
                [id],
            ))?;
            Self::public_commit(
                &tx,
                op,
                &json!({"acquisitionId":job.run,"attemptId":id,"paidActivation":true}),
            )?;
            event(
                &tx,
                &job.run,
                Some(id),
                "activated",
                json!({"noSecondCharge":true}),
            )?;
            sql(tx.commit())?;
            return Ok(Some(job));
        }
        if action != "retry" || !["failed", "stopped", "interrupted"].contains(&state.as_str()) {
            return Err("acquisition_recovery_state");
        }
        self.acquisition_capacity(&db, &p)?;
        let fresh = uid()?;
        let reserve = p
            .limits
            .max_bytes_per_attempt
            .saturating_add(p.limits.max_snapshot_bytes)
            .saturating_add(META);
        let tx = sql(db.transaction())?;
        Self::acquisition_charge(&tx, &p)?;
        Self::public_commit(
            &tx,
            op,
            &json!({"acquisitionId":job.run,"attemptId":fresh,"retryOf":id,"wholeRetrievalRestart":true,"sameRepresentationClaimed":false}),
        )?;
        sql(tx.execute("INSERT INTO acquisition_attempts(id,run_id,operation_key,retry_of,grant_id,policy,implementation_id,credential_generation,state,reserved_bytes,temporary_reserved_bytes) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,'queued',?9,?9)",params![fresh,job.run,op.key(),id,p.grant_id,serde_json::to_string(&p).unwrap(),job.implementation,job.credential_generation,reserve]))?;
        event(
            &tx,
            &job.run,
            Some(&fresh),
            "retry_accepted",
            json!({"retryOf":id,"newRetrievalInterval":true}),
        )?;
        sql(tx.commit())?;
        job.id = fresh;
        job.retry_of = Some(id.into());
        job.grant = p;
        Ok(Some(job))
    }
    pub fn acquisition_attempt(&self, id: &str) -> Result<Value> {
        let db = self.db.lock().unwrap();
        let row:AttemptRow=sql(db.query_row("SELECT run_id,state,error,result,measurement,progress,implementation_id,retry_of,grant_id FROM acquisition_attempts WHERE id=?1",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?,r.get(7)?,r.get(8)?))))?;
        Ok(
            json!({"attemptId":id,"acquisitionId":row.0,"state":row.1,"error":row.2,"result":row.3.map(|s|parse(s.as_bytes())).transpose()?,"measurement":row.4.map(|s|parse(s.as_bytes())).transpose()?,"progress":parse(row.5.as_bytes())?,"implementationId":row.6,"retryOf":row.7,"grantId":row.8,"partialDataReady":false}),
        )
    }
    pub fn acquisition_inspect(&self, q: &Inspect) -> Result<Value> {
        if q.view == "guide" {
            return Ok(acquisition::guide());
        }
        if q.view == "status" {
            return self.acquisition_status();
        }
        if q.view == "attempt" {
            return self.acquisition_attempt(q.id.as_deref().ok_or("acquisition_record_id")?);
        }
        let limit = q.limit.unwrap_or(if q.view == "sources" { 1 } else { 10 });
        if limit == 0 || limit > 10 {
            return Err("acquisition_page_limit");
        }
        let db = self.db.lock().unwrap();
        if q.view == "definition" {
            let id = q.id.as_deref().ok_or("acquisition_record_id")?;
            let hash: String = sql(db.query_row(
                "SELECT definition_hash FROM acquisition_runs WHERE id=?1",
                [id],
                |r| r.get(0),
            ))?;
            let bytes = self.read_hash(&hash)?;
            let text = std::str::from_utf8(&bytes).map_err(|_| "acquisition_definition")?;
            let start = q.offset.unwrap_or(0);
            if start > bytes.len() || !text.is_char_boundary(start) {
                return Err("acquisition_offset");
            }
            let mut end = (start + 4096).min(bytes.len());
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            return Ok(
                json!({"acquisitionId":id,"definitionId":hash,"content":&text[start..end],"nextOffset":end,"eof":end==bytes.len(),"totalBytes":bytes.len()}),
            );
        }
        let query = json!({"view":q.view,"id":q.id});
        let (after, through) = super::catalogue::cursor(q.cursor.as_deref(), &self.id, &query)?;
        let (table,statement)=match q.view.as_str(){
   "sources"=>("acquisition_sources","SELECT rowid,json_object('sourceId',id,'grantId',grant_id) FROM acquisition_sources WHERE rowid>?1 AND rowid<=?2 AND (?3 IS NULL OR id=?3) ORDER BY rowid LIMIT ?4"),
   "runs"=>("acquisition_runs","SELECT rowid,json_object('acquisitionId',id,'sourceId',source_id,'definitionId',definition_hash,'predecessor',predecessor,'createdAt',created_at) FROM acquisition_runs WHERE rowid>?1 AND rowid<=?2 AND (?3 IS NULL OR source_id=?3) ORDER BY rowid LIMIT ?4"),
   "attempts"=>("acquisition_attempts","SELECT rowid,json_object('attemptId',id,'acquisitionId',run_id,'state',state,'retryOf',retry_of,'createdAt',created_at) FROM acquisition_attempts WHERE rowid>?1 AND rowid<=?2 AND (?3 IS NULL OR run_id=?3) ORDER BY rowid LIMIT ?4"),
   "provenance"=>("acquisition_responses","SELECT rowid,public_detail FROM acquisition_responses WHERE rowid>?1 AND rowid<=?2 AND (?3 IS NULL OR attempt_id=?3) ORDER BY rowid LIMIT ?4"),
   "events"=>("acquisition_events","SELECT rowid,json_object('sequence',sequence,'acquisitionId',run_id,'attemptId',attempt_id,'kind',kind,'detail',json(detail),'createdAt',created_at) FROM acquisition_events WHERE rowid>?1 AND rowid<=?2 AND (?3 IS NULL OR run_id=?3) ORDER BY rowid LIMIT ?4"),_=>return Err("acquisition_inspect_view")};
        let high = through.unwrap_or(sql(db.query_row(
            &format!("SELECT COALESCE(MAX(rowid),0) FROM {table}"),
            [],
            |r| r.get::<_, u64>(0),
        ))?);
        if after > i64::MAX as u64 || high > i64::MAX as u64 {
            return Err("acquisition_cursor");
        }
        let mut st = sql(db.prepare(statement))?;
        let mut rows = sql(st.query_map(params![after, high, q.id, limit + 1], |r| {
            Ok((r.get::<_, u64>(0)?, r.get::<_, String>(1)?))
        }))?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|_| "archive_catalog")?;
        let more = rows.len() > limit;
        rows.truncate(limit);
        let end = rows.last().map_or(after, |r| r.0);
        let mut records = Vec::new();
        for (_, text) in rows {
            let mut value = parse(text.as_bytes())?;
            if q.view == "sources" {
                let p = grant(&db, value["sourceId"].as_str().unwrap())?;
                let used:(u64,u64,u64)=sql(db.query_row("SELECT attempts_used,requests_reserved,bytes_reserved FROM acquisition_grants WHERE id=?1",[&p.grant_id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))))?;
                value["policy"] = serde_json::to_value(&p).map_err(|_| "acquisition_schema")?;
                value["remainingAuthority"] = json!({"attempts":p.limits.max_attempts.saturating_sub(used.0),"requests":p.limits.max_requests.saturating_sub(used.1),"bodyBytes":p.limits.max_received_bytes.saturating_sub(used.2)});
                value["credentialConfigured"]=json!(p.credential_binding.as_ref().is_none_or(|id|db.query_row("SELECT EXISTS(SELECT 1 FROM acquisition_credentials WHERE binding_id=?1)",[id],|r|r.get::<_,bool>(0)).unwrap_or(false)));
            }
            records.push(value);
        }
        Ok(
            json!({"records":records,"nextCursor":if more{Some(super::catalogue::next(&self.id,&query,end,high)?)}else{None},"through":high}),
        )
    }
}
