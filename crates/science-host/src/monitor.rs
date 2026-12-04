//! Machine controls only. Status never queries scientific records or artifacts.
use crate::core::Shared;
use serde_json::{json, Value};
use std::sync::atomic::Ordering;
impl crate::core::Host {
    pub fn monitor_observe(&self, path: Option<&str>) -> Result<Value, &'static str> {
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
        let mut v = json!({"ownerSettings":self.compute.panel_status()?,"dispatchPaused":self.compute.admission_capacity()==0});
        v["monitorApi"] = json!(3);
        v["instance"] = json!(self.instance);
        v["pid"] = json!(std::process::id());
        v["processIdentity"] =
            crate::windows::current_process_identity().map_err(|_| "runtime_identity")?;
        v["executableSha256"] = self
            .archive
            .as_ref()
            .map_or(Value::Null, |a| a.build["executableSha256"].clone());
        v["workspaceId"] = json!(self.archive.as_ref().map(|a| &a.id));
        v["resident"] = json!(self.resident);
        v["shuttingDown"] = json!(self.shutting_down.load(Ordering::Acquire));
        v["maintenance"] = json!(self
            .archive
            .as_ref()
            .is_some_and(|a| a.maintenance.load(Ordering::Acquire)));
        let state = self.state.try_lock().map_err(|_| "runtime_status_busy")?;
        v["busy"] = json!(
            state.active
                || matches!(
                    state.phase,
                    crate::core::Phase::Preparing
                        | crate::core::Phase::Ready
                        | crate::core::Phase::Running
                        | crate::core::Phase::StopRequested
                )
                || self
                    .batch_upload
                    .try_lock()
                    .map_err(|_| "runtime_status_busy")?
                    .is_some()
                || self.manager.busy()
                || self.archive_uploading.load(Ordering::Acquire)
                || !self.preparation_controls.lock().unwrap().is_empty()
                || !self.evaluation_controls.lock().unwrap().is_empty()
                || !self.acquisition_controls.lock().unwrap().is_empty()
        );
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
                self.compute.dispatch(action == "pause")?;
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
            _ => Err("monitor_action"),
        }
    }
}
