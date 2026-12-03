//! Native, bounded manager bridge. Only bulk offers carry scientific payloads.
use super::*;
use serde_json::json;
use tournamentai_science_host::manager;
#[cfg(feature = "verification-fixtures")]
use tournamentai_science_host::manager::{BatchSpec, JobSpec};
#[derive(Clone, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Submission {
    pub request_id: String,
    pub seeds: Vec<String>,
    pub cycles: u64,
    pub workers: usize,
}

impl Client {
    pub(super) async fn manager_call(&self, r: Request) -> Result<Value> {
        self.check_workspace().await?;
        let v=transport::request(&self.endpoint,&r).await.map_err(|_|err("Experiment host unavailable or incompatible. Reconnect, or explicitly restart an idle older host in Engine Diagnostics."))?;
        if v["ok"] != true {
            return Err(format!(
                "Experiment request refused: {}",
                v["error"]
                    .as_str()
                    .filter(|s| s.len() < 80
                        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
                    .unwrap_or("invalid_response")
            ));
        }
        Ok(v)
    }
    pub async fn experiments(&self) -> Result<Option<Value>> {
        let Some(host) = self.wire_status().await? else {
            return Ok(None);
        };
        if application::supported(&host) {
            return self.application_inventory(&host).await.map(Some);
        }
        let v = self.manager_call(Request::ManagerStatus).await?;
        let m = &v["manager"];
        let ids = m["jobs"]
            .as_array()
            .filter(|a| a.len() <= manager::MAX_JOBS)
            .ok_or_else(|| err("Invalid experiment inventory."))?;
        if v["instance"] != host.instance || m["contract"] != 1 {
            return Err(err("Experiment host identity changed. Reconnect."));
        }
        let mut jobs = Vec::new();
        for id in ids {
            let id = id
                .as_str()
                .filter(|s| manager::valid_id(s))
                .ok_or_else(|| err("Invalid job identity."))?;
            let r = self
                .manager_call(Request::JobStatus { job: id.into() })
                .await?;
            if r["instance"] != host.instance {
                return Err(err("Experiment host restarted. Its active inventory changed; inspect archived history."));
            }
            let s = &r["status"];
            if s["job"] != id
                || !matches!(
                    s["state"].as_str(),
                    Some(
                        "queued"
                            | "running"
                            | "stop_requested"
                            | "completed"
                            | "stopped"
                            | "failed"
                    )
                )
            {
                return Err(err("Invalid job status."));
            }
            let mut cfg = s["config"].clone();
            cfg.as_object_mut()
                .ok_or_else(|| err("Invalid job config."))?
                .remove("hopperId");
            tournamentai_science_host::local_input::validate_config(&cfg)
                .map_err(|_| err("Invalid job config."))?;
            jobs.push(s.clone());
        }
        let mut batches = Vec::new();
        for id in m["batches"]
            .as_array()
            .filter(|a| a.len() <= 4)
            .ok_or_else(|| err("Invalid batches."))?
        {
            if host.build.as_ref().and_then(|v| v["version"].as_str()) == Some("0.3.0") {
                continue;
            }
            let r = self
                .manager_call(Request::BatchStatus {
                    batch: id.as_str().ok_or_else(|| err("Invalid batch ID."))?.into(),
                })
                .await?;
            if r["instance"] != host.instance {
                return Err(err("Host changed while polling."));
            }
            batches.push(r["batch"].clone());
        }
        Ok(Some(
            json!({"instance":host.instance,"singleLeagueState":host.state,"singleLeagueResult":host.result_available,"manager":m,"jobs":jobs,"batches":batches,"pendingBatch":v["pendingBatch"],"admissionError":v["admissionError"]}),
        ))
    }
    pub async fn experiments_busy(&self) -> Result<bool> {
        let Some(host) = self.wire_status().await? else {
            return Ok(false);
        };
        // Older hosts have no batch interface and retain their legacy guards.
        if host.build.as_ref().and_then(|v| v["version"].as_str()) == Some("0.2.0")
            || host.build.is_none()
        {
            return Ok(false);
        }
        let v = self.manager_call(Request::ManagerStatus).await?;
        Ok(!v["pendingBatch"].is_null()
            || v["manager"]["active"].as_u64().unwrap_or(1) > 0
            || v["manager"]["queued"].as_u64().unwrap_or(1) > 0)
    }
    #[cfg(feature = "verification-fixtures")]
    pub async fn submit_experiment(
        &self,
        path: &Path,
        profile: &str,
        submission: Submission,
        bytes: Vec<u8>,
    ) -> Result<String> {
        let Submission {
            request_id,
            seeds,
            cycles,
            workers,
        } = submission;
        let request_id = request_id.as_str();
        let seeds = seeds.as_slice();
        if !valid_id(request_id)
            || seeds.is_empty()
            || seeds.len() > manager::MAX_JOBS
            || seeds.iter().any(|s| !valid_id(s))
            || seeds
                .iter()
                .collect::<std::collections::BTreeSet<_>>()
                .len()
                != seeds.len()
        {
            return Err(err("Supply 1–256 unique 128-bit hexadecimal seeds."));
        }
        let _action = self.actions.lock().await;
        let host = self.ensure(path).await?;
        check_profile(&host, profile)?;
        if !matches!(
            host.build.as_ref().and_then(|v| v["version"].as_str()),
            Some("0.10.0")
        ) {
            return Err(err("This older host can be monitored, canceled and released, but new experiments require the current host. Explicitly release terminal jobs and restart an idle host in Engine Diagnostics; no active League was replaced."));
        }
        let batch = format!("exp-{request_id}");
        let spec = BatchSpec {
            batch: batch.clone(),
            jobs: seeds
                .iter()
                .enumerate()
                .map(|(i, seed)| JobSpec {
                    id: format!("{batch}-{i}"),
                    seed: seed.clone(),
                    cycles,
                })
                .collect(),
        };
        let body = manager::encode(&spec, &bytes);
        if body.len() > package::MAX_PACKAGE {
            return Err(err("Experiment input exceeds the verified bulk limit."));
        }
        let deadline = tokio::time::Instant::now() + Duration::from_secs(15);
        let r = loop {
            let r = self
                .manager_call(Request::ApplicationBatchPrepare {
                    instance: host.instance.clone(),
                    workers,
                    batch: batch.clone(),
                    length: body.len(),
                    sha256: digest(&body),
                })
                .await?;
            if r["pending"] != true {
                break r;
            }
            if tokio::time::Instant::now() >= deadline {
                return Err(err("An identical request is still preparing. Reconnect or retry unchanged settings."));
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        };
        if r["submitted"] != true {
            let offer: Offer = serde_json::from_value(r["upload"].clone())
                .map_err(|_| err("Missing batch upload offer."))?;
            self.check_offer(&offer, package::MAX_PACKAGE)?;
            if offer.length != body.len() || offer.sha256 != digest(&body) {
                return Err(err("Batch commitment changed."));
            }
            let ack=transport::upload(&offer,&body).await.map_err(|_|err("Submission acknowledgement interrupted. Reconnect or retry unchanged settings; never assume the batch failed."))?;
            if ack["ok"] != true {
                return Err(format!(
                    "Experiment admission rejected: {}. Reconnect to inspect host status.",
                    ack["error"]
                        .as_str()
                        .filter(|s| s.len() < 80
                            && s.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'))
                        .unwrap_or("invalid_response")
                ));
            }
        }
        Ok(batch)
    }
    pub async fn experiment_action(
        &self,
        instance: String,
        job: Option<String>,
        batch: Option<String>,
        release: bool,
    ) -> Result<()> {
        // Cancellation never waits for a bulk download. Release coordinates with
        // this client's inspections; the host also protects other clients' exports.
        let _export_guard = if release {
            Some(self.actions.lock().await)
        } else {
            None
        };
        let request = match (job, batch, release) {
            (Some(job), None, true) => Request::JobRelease { instance, job },
            (Some(job), None, false) => Request::JobCancel { instance, job },
            (None, Some(batch), false) => Request::BatchCancel { instance, batch },
            _ => return Err(err("Invalid experiment action.")),
        };
        self.manager_call(request).await?;
        Ok(())
    }
    pub(super) async fn experiment_bulk(&self, req: Request) -> Result<Vec<u8>> {
        let mut tries = 0;
        let r = loop {
            match self.manager_call(req.clone()).await {
                Ok(r) => break r,
                Err(e) if e.ends_with("transfer_busy") && tries < 20 => {
                    tries += 1;
                    tokio::time::sleep(Duration::from_millis(25)).await;
                }
                Err(e) => return Err(e),
            }
        };
        let o: Offer = serde_json::from_value(r["download"].clone())
            .map_err(|_| err("Missing experiment bulk offer."))?;
        self.check_offer(&o, package::MAX_RESULT)?;
        transport::download(&o)
            .await
            .map_err(|_| err("Experiment bulk transfer interrupted or corrupt. Retry retrieval."))
    }
    pub async fn experiment_result(&self, id: Identity) -> Result<Value> {
        let _action = self.actions.lock().await;
        let host = self.wire_status().await?.ok_or_else(|| {
            err("Host exited; inspect archived results after an explicit runtime launch.")
        })?;
        if host.instance != id.instance {
            return Err(err("Host identity changed; discard stale result handles."));
        }
        let status = self
            .manager_call(Request::JobStatus {
                job: id.job.clone(),
            })
            .await?;
        if status["instance"] != id.instance || status["status"]["state"] != "completed" {
            return Err(err("Result not completed or identity changed."));
        }
        let meta: Value = serde_json::from_slice(
            &self
                .experiment_bulk(Request::JobMetadata {
                    job: id.job.clone(),
                })
                .await?,
        )
        .map_err(|_| err("Invalid setup metadata."))?;
        let bytes = self
            .experiment_bulk(Request::JobResult {
                job: id.job.clone(),
            })
            .await?;
        if digest(&bytes) != status["status"]["resultSha256"]
            || bytes.len() as u64 != status["status"]["resultBytes"].as_u64().unwrap_or(0)
        {
            return Err(err("Result commitment mismatch."));
        }
        let v: Value = serde_json::from_slice(&bytes).map_err(|_| err("Invalid result JSON."))?;
        let mut cfg = meta["config"].clone();
        cfg.as_object_mut()
            .ok_or_else(|| err("Invalid result config."))?
            .remove("hopperId");
        tournamentai_science_host::local_input::validate_config(&cfg)
            .map_err(|_| err("Invalid result configuration."))?;
        let mut input_hashes = json!({});
        for k in ["practiceSha256", "championshipSha256", "sourceSha256"] {
            // The scientific synthetic contract permits opaque source strings.
            // Project only actual digests into the WebView, never source text.
            input_hashes[k] = json!(meta["source"][k]
                .as_str()
                .filter(|s| package::valid_digest(s)));
        }
        let cycles = cfg["cycles"]
            .as_u64()
            .ok_or_else(|| err("Invalid cycle count."))?;
        let champion = v["championIdentity"]
            .as_str()
            .ok_or_else(|| err("Invalid Champion identity."))?;
        if champion != "original/0"
            && champion != "original/1"
            && !champion
                .strip_prefix("child/")
                .and_then(|s| s.strip_suffix("/0"))
                .and_then(|s| s.parse::<u64>().ok())
                .is_some_and(|n| n > 0 && n <= cycles)
        {
            return Err(err("Invalid Champion identity."));
        }
        let scores: Vec<SetSummary> =
            serde_json::from_value(v["championship"]["setScores"].clone())
                .map_err(|_| err("Invalid Championship scores."))?;
        if !(2..=3).contains(&scores.len())
            || scores.iter().any(|s| {
                s.games.iter().any(|n| *n > 7)
                    || s.tiebreak.is_some_and(|t| t.iter().any(|n| *n > 34))
            })
        {
            return Err(err("Invalid Championship scores."));
        }
        let shape = &meta["config"]["shape"];
        let player = player_from_value(
            &v["champion"],
            Shape {
                code_lines: shape["codeLines"]
                    .as_u64()
                    .ok_or_else(|| err("Invalid shape."))? as usize,
                constants: shape["constants"]
                    .as_u64()
                    .ok_or_else(|| err("Invalid shape."))? as usize,
                variables: shape["variables"]
                    .as_u64()
                    .ok_or_else(|| err("Invalid shape."))? as usize,
            },
        )
        .map_err(|_| err("Invalid Champion."))?;
        let version = result_version(&host, &v)?;
        if tournamentai_micro_league_v2::ScientificVersion::from_result(&meta)
            .map_err(|_| err("Invalid setup version."))?
            != version
        {
            return Err(err("Result/setup scientific version mismatch."));
        }
        let provenance = json!({"version":tournamentai_micro_league_v2::MICRO_VERSION,"engine":version.engine(),"tennis":version.tennis(),"config":meta["config"],"birth":meta["birth"],"source":meta["source"],"championFingerprint":v["championFingerprint"]});
        if v["version"] != "micro-league-v2"
            || v["config"] != meta["config"]
            || v["config"] != status["status"]["config"]
            || v["source"] != meta["source"]
            || v["completed"] != meta["config"]["cycles"]
            || player_fingerprint(&player) != v["championFingerprint"]
            || digest(tournamentai_micro_league_v2::canonical(&provenance).as_bytes())
                != v["provenanceFingerprint"]
        {
            return Err(err("Scientific fingerprint/configuration mismatch."));
        }
        for k in ["matches", "points", "shots", "runtimeErrors"] {
            if v[k] != status["status"]["progress"]["totals"][k] {
                return Err(err("Completed totals mismatch."));
            }
        }
        let after = self
            .wire_status()
            .await?
            .ok_or_else(|| err("Host exited during retrieval."))?;
        if after.instance != id.instance {
            return Err(err("Host changed during retrieval."));
        }
        // No source strings/paths/capabilities in WebView results. Setup/birth is
        // mathematical metadata; only the selected Champion crosses Tauri IPC.
        Ok(
            json!({"engineVersion":version.engine(),"tennisVersion":version.tennis(),"job":id.job,"instance":id.instance,"snapshotId":meta["snapshotId"],"inputHashes":input_hashes,"config":v["config"],"birth":meta["birth"],"champion":v["champion"],"championIdentity":v["championIdentity"],"championFingerprint":v["championFingerprint"],"provenanceFingerprint":v["provenanceFingerprint"],"completed":v["completed"],"matches":v["matches"],"points":v["points"],"shots":v["shots"],"runtimeErrors":v["runtimeErrors"],"championship":v["championship"],"resultBytes":bytes.len(),"canonicalSha256":digest(tournamentai_micro_league_v2::canonical(&v).as_bytes())}),
        )
    }
    pub async fn experiment_setup(&self, id: Identity) -> Result<Value> {
        let _action = self.actions.lock().await;
        let host = self
            .wire_status()
            .await?
            .ok_or_else(|| err("Host unavailable."))?;
        if host.instance != id.instance {
            return Err(err("Host identity changed."));
        }
        let status = self
            .manager_call(Request::JobStatus {
                job: id.job.clone(),
            })
            .await?;
        let bytes = self
            .experiment_bulk(Request::JobMetadata { job: id.job })
            .await?;
        let meta: Value =
            serde_json::from_slice(&bytes).map_err(|_| err("Invalid setup metadata."))?;
        if status["instance"] != id.instance || meta["config"] != status["status"]["config"] {
            return Err(err("Setup identity mismatch."));
        }
        let snapshot=meta["snapshotId"].as_str().filter(|s|package::valid_digest(s)).ok_or_else(||err("This older/synthetic host has no exact local snapshot identity. Select the original verified pair manually; no substitute was chosen."))?;
        if self
            .wire_status()
            .await?
            .is_none_or(|s| s.instance != id.instance)
        {
            return Err(err("Host changed while retrieving setup."));
        }
        Ok(json!({"snapshotId":snapshot,"config":meta["config"]}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cancellation_does_not_wait_for_bulk_transfer_gate() {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let c = Client::new(&format!(
                    "desktop-test-{}",
                    &tournamentai_science_host::nonce().unwrap()[..32]
                ))
                .unwrap();
                let mut pipe = c.endpoint.listen(true).unwrap();
                let server = tokio::spawn(async move {
                    pipe.connect().await.unwrap();
                    let request: Request = protocol::read(&mut pipe).await.unwrap();
                    assert!(matches!(request, Request::JobCancel { .. }));
                    protocol::write(&mut pipe, &json!({"ok":false,"error":"unknown_job"}))
                        .await
                        .unwrap();
                });
                let _bulk = c.actions.lock().await;
                let result = tokio::time::timeout(
                    Duration::from_secs(1),
                    c.experiment_action("a".repeat(64), Some("job".into()), None, false),
                )
                .await
                .expect("cancel waited for a bulk transfer");
                assert!(result.unwrap_err().ends_with("unknown_job"));
                server.await.unwrap();
            });
    }
}
