//! Owner monitor boundary. Observation never queries the archive or reads artifacts.
use crate::core::Shared;
use serde_json::{json, Value};
use std::sync::atomic::Ordering;
impl crate::core::Host {
    pub fn monitor_observe(
        &self,
        path: Option<&str>,
        offset: usize,
        limit: usize,
    ) -> Result<Value, &'static str> {
        if let Some(expected) = path {
            let actual = self
                .archive
                .as_ref()
                .ok_or("archive_unavailable")?
                .root
                .clone();
            let normalize = |p: &std::path::Path| {
                p.components()
                    .collect::<std::path::PathBuf>()
                    .to_string_lossy()
                    .to_lowercase()
            };
            if normalize(&actual) != normalize(std::path::Path::new(expected)) {
                return Err("workspace_mismatch");
            }
        }
        let mut v = self.compute.monitor(offset, limit)?;
        v["monitorApi"] = json!(1);
        v["instance"] = json!(self.instance);
        v["pid"] = json!(std::process::id());
        v["workspaceId"] = json!(self.archive.as_ref().map(|a| &a.id));
        v["workspacePath"] = json!(self.archive.as_ref().map(|a| &a.root));
        v["uptimeMs"] = json!(self.started.elapsed().as_millis() as u64);
        v["resident"] = json!(self.resident);
        v["shuttingDown"] = json!(self.shutting_down.load(Ordering::Acquire));
        v["checkpointProblem"] = json!(self.measurement_persistence_error.load(Ordering::Acquire));
        v["maintenance"] = json!(self
            .archive
            .as_ref()
            .is_some_and(|a| a.maintenance.load(Ordering::Acquire)));
        Ok(v)
    }
    pub fn monitor_control(
        self: &Shared,
        instance: &str,
        workspace: &str,
        action: &str,
        args: Value,
    ) -> Result<Value, &'static str> {
        if instance != self.instance {
            return Err("instance_mismatch");
        }
        let a = self.archive.as_ref().ok_or("archive_unavailable")?;
        if workspace != a.id {
            return Err("workspace_mismatch");
        }
        match action {
            "pause" | "resume" => {
                self.compute.dispatch(action == "pause");
                self.manager.capacity_changed();
                Ok(json!({"dispatchPaused":action=="pause"}))
            }
            "settings" => {
                let value = self.compute.owner_update(
                    serde_json::from_value(args).map_err(|_| "owner_settings_invalid")?,
                )?;
                self.manager.capacity_changed();
                Ok(value)
            }
            "shutdown" => {
                self.owner_shutdown(instance)?;
                Ok(json!({"shutdownRequested":true}))
            }
            "cancel" => {
                let id = args["id"].as_str().ok_or("operation_identity")?;
                let kind = self
                    .compute
                    .activity
                    .kind(id)
                    .ok_or("operation_no_longer_current")?;
                {
                    let state = self.state.lock().unwrap();
                    if state.job == id && state.archive_attempt.is_none() {
                        drop(state);
                        self.cancel(id)?;
                        return Ok(json!({"cancellationRequested":true}));
                    }
                }
                let tool = match kind {
                    "acquisition" => "tournamentai_acquisition_control",
                    "exhibition" => "tournamentai_evaluation_control",
                    _ => "tournamentai_attempt_cancel",
                };
                let h = crate::nonce().map_err(|_| "operation_identity")?;
                let operation = format!(
                    "{}-{}-4{}-a{}-{}",
                    &h[..8],
                    &h[8..12],
                    &h[13..16],
                    &h[17..20],
                    &h[20..32]
                );
                let access = crate::research::Access {
                    workspace_path: a.root.to_string_lossy().into_owned(),
                    operate: true,
                    artifacts: false,
                    practice: false,
                    evaluation_results: false,
                    remote_acquisition: true,
                };
                self.research(&access,tool,&json!({"workspaceId":a.id,"operationId":operation,"attemptId":id,"action":if kind=="acquisition"||kind=="exhibition"{Some("cancel")}else{None}}).as_object().map(|m|Value::Object(m.iter().filter(|(_,v)|!v.is_null()).map(|(k,v)|(k.clone(),v.clone())).collect())).unwrap())
            }
            "clear_problems" => {
                self.compute.activity.clear_problems();
                Ok(json!({"cleared":true}))
            }
            "grant_science" => self.owner_authority(
                instance,
                serde_json::from_value(args).map_err(|_| "authority_invalid")?,
            ),
            "grant_preparation" => self.preparation_owner(instance, "policy", args),
            "grant_exhibition" => self.preparation_owner(instance, "evaluation_policy", args),
            "grant_acquisition" => self.preparation_owner(instance, "acquisition_grant", args),
            "permissions" => Ok(
                json!({"scientific":a.authority()?,"preparation":a.preparation_status()?,"exhibition":a.evaluation_status()?,"acquisition":a.acquisition_status()?,"advancedConfiguration":"Owner CLI retains archive maintenance, preparation, Exhibition, source and credential controls. MCP connection flags are separate client permissions."}),
            ),
            _ => Err("monitor_action"),
        }
    }
}
