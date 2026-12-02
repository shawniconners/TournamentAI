use super::*;
use crate::{
    archive::Archive,
    core::{Host, Phase},
    digest,
    manager::{BatchSpec, JobSpec},
    package,
};
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use std::sync::atomic::Ordering;
fn decode<T: DeserializeOwned>(v: &Value) -> Result<T, &'static str> {
    serde_json::from_value(v.clone()).map_err(|_| "research_schema")
}
impl Host {
    pub fn owner_authority(
        &self,
        instance: &str,
        policy: Authority,
    ) -> Result<Value, &'static str> {
        let s = self.state.lock().unwrap();
        let pending = self.batch_upload.lock().unwrap();
        if self.shutting_down.load(Ordering::Acquire) {
            return Err("shutting_down");
        }
        if instance != self.instance {
            return Err("instance_mismatch");
        }
        if s.active
            || matches!(
                s.phase,
                Phase::Preparing | Phase::Ready | Phase::Running | Phase::StopRequested
            )
            || pending.is_some()
            || self.manager.busy()
            || self.archive_uploading.load(Ordering::Acquire)
        {
            return Err("runtime_busy");
        }
        let a = self.archive.as_ref().ok_or("archive_unavailable")?;
        if a.preparation_busy()? {
            return Err("runtime_busy");
        }
        let result = a.set_authority(&policy)?;
        Ok(result)
    }
    pub fn research(
        self: &std::sync::Arc<Self>,
        access: &Access,
        tool: &str,
        args: &Value,
    ) -> Result<Value, &'static str> {
        let a = self.archive.as_ref().ok_or("archive_unavailable")?;
        if crate::archive::location_key(std::path::Path::new(&access.workspace_path))
            != crate::archive::location_key(&a.root)
        {
            return Err("workspace_mismatch");
        }
        if tool != "tournamentai_runtime_status" && args["workspaceId"] != a.id {
            return Err("workspace_mismatch");
        }
        if tool.starts_with("tournamentai_acquisition_") {
            return self.acquisition_research(access, tool, args);
        }
        if tool.starts_with("tournamentai_evaluation_") {
            return self.evaluation_research(access, tool, args);
        }
        if tool.starts_with("tournamentai_preparation_") {
            return self.preparation_research(access, tool, args);
        }
        let mutation = matches!(
            tool,
            "tournamentai_experiment_submit"
                | "tournamentai_attempt_cancel"
                | "tournamentai_attempt_recover"
                | "tournamentai_attempt_unload"
        );
        if mutation && !access.operate {
            return Err("observe_only");
        }
        if tool == "tournamentai_artifact_read" && !access.artifacts {
            return Err("artifact_access_denied");
        }
        let operation = if mutation {
            Some(PublicOperation::new(
                args["operationId"].as_str().ok_or("operation_identity")?,
                tool,
                args,
            )?)
        } else {
            None
        };
        if let Some(op) = &operation {
            if let Some(mut old) = a.public_lookup(op)? {
                old["replayed"] = json!(true);
                return Ok(self.research_reply(a, old));
            }
        }
        let mut state = self.state.lock().unwrap();
        if let Some(op) = &operation {
            if let Some(mut old) = a.public_lookup(op)? {
                old["replayed"] = json!(true);
                return Ok(self.research_reply(a, old));
            }
        }
        if let Some(op) = &operation {
            if [
                "tournamentai_attempt_cancel",
                "tournamentai_attempt_recover",
            ]
            .contains(&tool)
            {
                if let Some(data) = self.preparation_attempt_mutation(op, tool, args)? {
                    return Ok(self.research_reply(a, data));
                }
            }
        }
        let mut data = match tool {
            "tournamentai_runtime_status" => {
                if args.as_object().is_none_or(|m| !m.is_empty()) {
                    return Err("research_schema");
                }
                let mut scheduling = self.manager.snapshot();
                let fields = scheduling.as_object_mut().unwrap();
                let jobs = fields.remove("jobs").unwrap();
                let batches = fields.remove("batches").unwrap();
                fields.insert("retainedJobs".into(), json!(jobs.as_array().unwrap().len()));
                fields.insert(
                    "retainedBatches".into(),
                    json!(batches.as_array().unwrap().len()),
                );
                let maintenance = a.maintenance.load(Ordering::Acquire);
                let authority = if maintenance {
                    Value::Null
                } else {
                    a.authority_info()?
                };
                let storage = if maintenance {
                    Value::Null
                } else {
                    a.storage_info()?
                };
                json!({"connected":true,"build":crate::build_info(),"applicationApi":crate::application::VERSION,"catalogSchema":crate::archive::SCHEMA,"workspaceId":a.id,"maintenance":a.maintenance.load(Ordering::Acquire),"access":{"operate":access.operate,"artifacts":access.artifacts,"practiceData":access.practice,"evaluationResults":access.evaluation_results,"remoteAcquisition":access.remote_acquisition},"scheduling":scheduling,"singleLeagueState":state.phase.name(),"singleAttemptId":state.archive_attempt,"authority":authority,"storage":storage,"lifecycle":self.lifecycle(),"operationalMeasurement":self.operational_measurement(),"scientificGuide":super::schema::guide(),"pollAfterMs":2000})
            }
            "tournamentai_datasets_list" => a.datasets(&decode::<DatasetQuery>(args)?)?,
            "tournamentai_experiment_check" => {
                let q: Check = decode(args)?;
                let (prepared, commitment) = self.checked(a, &q.spec)?;
                let configurations = q
                    .spec
                    .seeds
                    .iter()
                    .map(|_| q.spec.config())
                    .collect::<Vec<_>>();
                let admission = a.check_authority(&configurations, q.spec.workers, true);
                json!({"valid":true,"normalizedSpec":q.spec,"specDigest":commitment,"initialization":prepared.input.run_metadata()["birth"]["initialization"],"plannedLeagues":q.spec.seeds.len(),"plannedCycleUnits":q.spec.cycles*q.spec.seeds.len() as u64,"reservedResultBytesRequired":q.spec.seeds.len()*2*package::MAX_RESULT,"admissionAllowedByBudgetNow":admission.is_ok(),"admissionReason":admission.err(),"capacityReserved":false,"warning":"Check does not accept work or reserve resources. Admission is atomic per experiment only; multiple experiment submissions are not one transaction. Natural rallies prevent reliable completion-time estimates."})
            }
            "tournamentai_experiment_submit" => {
                let q: Submit = decode(args)?;
                a.check_available()?;
                if self.shutting_down.load(Ordering::Acquire) {
                    return Err("shutting_down");
                }
                if state.active
                    || matches!(
                        state.phase,
                        Phase::Preparing
                            | Phase::Ready
                            | Phase::Running
                            | Phase::StopRequested
                            | Phase::Completed
                    )
                    || self.batch_upload.lock().unwrap().is_some()
                {
                    return Err("single_league_busy");
                }
                let (prepared, commitment) = self.checked(a, &q.spec)?;
                if q.expected_spec_digest != commitment {
                    return Err("specification_changed");
                }
                let raw = a.dataset_package(&q.spec.dataset_version_id, &q.spec.config())?;
                let batch = format!("exp-{}", q.operation_id);
                let spec = BatchSpec {
                    batch: batch.clone(),
                    jobs: q
                        .spec
                        .seeds
                        .iter()
                        .enumerate()
                        .map(|(i, seed)| JobSpec {
                            id: format!("{batch}-{i}"),
                            seed: seed.clone(),
                            cycles: q.spec.cycles,
                        })
                        .collect(),
                };
                let encoded = crate::manager::encode(&spec, &raw);
                let native =
                    crate::application::batch_commitment(&digest(&encoded), q.spec.workers);
                self.manager.submit_public(
                    spec,
                    prepared,
                    &native,
                    q.spec.workers,
                    &raw,
                    operation.as_ref().unwrap(),
                )?;
                let mut receipt = a
                    .public_lookup(operation.as_ref().unwrap())?
                    .ok_or("archive_operation")?;
                receipt["accepted"] = json!(true);
                receipt["operationId"] = json!(q.operation_id);
                receipt["completionEstablished"] = json!(false);
                receipt
            }
            "tournamentai_research_list" => {
                let q: ResearchList = decode(args)?;
                self.manager.inspect(|live| {
                    let live = self.single_live(live, &state);
                    a.research_list(&q, &live)
                })?
            }
            "tournamentai_research_get" => {
                let q: ResearchGet = decode(args)?;
                self.manager.inspect(|live| {
                    let live = self.single_live(live, &state);
                    a.research_get(&q.kind, &q.id, &live)
                })?
            }
            "tournamentai_artifact_read" => {
                let q: ArtifactRead = decode(args)?;
                a.artifact_chunk(
                    &q.artifact_id,
                    q.offset.unwrap_or(0),
                    q.length.unwrap_or(MAX_CHUNK),
                )?
            }
            "tournamentai_attempt_recover" => {
                let q: Recover = decode(args)?;
                if !matches!(q.action.as_str(), "retry" | "start_paused") {
                    return Err("recovery_action");
                }
                if state.active
                    || matches!(
                        state.phase,
                        Phase::Preparing
                            | Phase::Ready
                            | Phase::Running
                            | Phase::StopRequested
                            | Phase::Completed
                    )
                    || self.batch_upload.lock().unwrap().is_some()
                {
                    return Err("single_league_busy");
                }
                self.manager.run_archived_public(
                    &q.operation_id,
                    &q.attempt_id,
                    q.action == "retry",
                    Some(q.workers),
                    operation.as_ref(),
                )?
            }
            "tournamentai_attempt_cancel" | "tournamentai_attempt_unload" => {
                let q: Control = decode(args)?;
                a.check_available()?;
                let unload = tool == "tournamentai_attempt_unload";
                let op = operation.as_ref().unwrap();
                if state.archive_attempt.as_deref() == Some(&q.attempt_id) {
                    let terminal = matches!(
                        state.phase,
                        Phase::Completed | Phase::Stopped | Phase::Failed
                    );
                    if unload && (!terminal || state.active) {
                        return Err("attempt_active");
                    }
                    if unload && state.phase == Phase::Completed {
                        a.result(&q.attempt_id)?;
                    }
                    let transition = if unload || terminal {
                        None
                    } else {
                        Some("stop_requested")
                    };
                    let outcome = if unload {
                        json!({"attemptId":q.attempt_id,"unloaded":true,"archivePreserved":true})
                    } else {
                        json!({"attemptId":q.attempt_id,"state":transition.unwrap_or(state.phase.name()),"cancellationRequested":!terminal})
                    };
                    a.control_commit(op, &q.attempt_id, transition, &outcome)?;
                    if unload {
                        state.phase = Phase::Idle;
                        state.job.clear();
                        state.archive_attempt = None;
                        state.raw_package = None;
                        state.input = None;
                        state.details = None;
                        state.progress = None;
                        state.result = None;
                        state.result_digest.clear();
                        state.error = None;
                        state.terminal = None;
                    } else if !terminal {
                        state.cancel.store(true, Ordering::Release);
                        state.phase = Phase::StopRequested;
                    }
                    outcome
                } else if let Some(outcome) =
                    self.manager.control_attempt(&q.attempt_id, op, unload)?
                {
                    outcome
                } else {
                    let record = a.attempt(&q.attempt_id)?;
                    let phase = record["state"].as_str().ok_or("archive_content")?;
                    if matches!(phase, "running" | "stop_requested") {
                        return Err("runtime_state_inconsistent");
                    }
                    if unload && matches!(phase, "queued" | "paused") {
                        return Err("attempt_active");
                    }
                    let transition = if !unload && matches!(phase, "queued" | "paused") {
                        Some("stopped")
                    } else {
                        None
                    };
                    let outcome = if unload {
                        json!({"attemptId":q.attempt_id,"unloaded":false,"alreadyAbsent":true,"archivePreserved":true})
                    } else {
                        json!({"attemptId":q.attempt_id,"state":transition.unwrap_or(phase),"cancellationRequested":transition.is_some()})
                    };
                    a.control_commit(op, &q.attempt_id, transition, &outcome)?
                }
            }
            _ => return Err("unknown_research_tool"),
        };
        if tool == "tournamentai_runtime_status" {
            data["preparation"] = a.preparation_status()?;
            data["evaluation"] = a.evaluation_status()?;
            data["access"]["evaluationResults"] = json!(access.evaluation_results);
            data["physicalMemory"] = crate::preparation::worker::physical_memory();
            data["access"]["practiceData"] = json!(access.practice);
            let leases = self.compute.snapshot();
            data["ownerSettings"] = leases["ownerSettings"].clone();
            data["computationalLeases"] = leases;
        }
        if let Some(op) = &operation {
            data["operationId"] = json!(op.id);
            data["kind"] = json!(op.kind);
            data["accepted"] = json!(true);
            data["replayed"] = json!(false);
        }
        let response = self.research_reply(a, data);
        if serde_json::to_vec(&response)
            .map_err(|_| "response_encoding")?
            .len()
            > MAX_REPLY
        {
            return Err("research_response_limit");
        }
        Ok(response)
    }
    pub(crate) fn research_reply(&self, a: &Archive, data: Value) -> Value {
        json!({"interfaceVersion":INTERFACE_VERSION,"workspaceId":a.id,"runtimeInstanceId":self.instance,"sampledAtUptimeMs":self.started.elapsed().as_millis() as u64,"data":data})
    }
    fn checked(
        &self,
        a: &Archive,
        spec: &ExperimentSpec,
    ) -> Result<(crate::local_input::Prepared, String), &'static str> {
        spec.validate(self.manager.cpu_limit)?;
        let raw = a.dataset_package(&spec.dataset_version_id, &spec.config())?;
        let prepared = package::admit_job(&raw)?;
        let commitment = digest(
            &serde_json::to_vec(
                &json!({"spec":spec,"packageSha256":digest(&raw),"implementation":a.build}),
            )
            .map_err(|_| "request_encoding")?,
        );
        Ok((prepared, commitment))
    }
    fn single_live(&self, mut live: Value, state: &crate::core::Record) -> Value {
        if let Some(attempt) = &state.archive_attempt {
            live["jobs"].as_array_mut().unwrap().push(json!({"attemptId":attempt,"job":state.job,"state":state.phase.name(),"progress":state.progress,"elapsedMs":state.terminal.unwrap_or_else(std::time::Instant::now).duration_since(state.since).as_millis() as u64,"resultAvailable":state.result.is_some()}));
        }
        live
    }
}
