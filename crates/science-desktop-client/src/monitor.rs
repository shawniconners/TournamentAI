//! Bounded observation, on-demand understanding and identity-pinned intervention.
use super::*;
use std::sync::Arc;
use tournamentai_science_host::windows::{pipe_server_pid, ControlledProcess};
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Control {
    pub instance: String,
    pub workspace_id: String,
    pub action: String,
    #[serde(default)]
    pub arguments: Value,
}
pub(crate) struct Target {
    instance: String,
    workspace: String,
    sha256: String,
    process: ControlledProcess,
}
impl Client {
    pub async fn monitor_observe(&self, offset: usize) -> Result<Option<Value>> {
        let request = Request::MonitorObserve {
            workspace_path: self
                .workspace
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned()),
            offset,
            limit: 32,
        };
        let mut pipe = match ClientOptions::new().open(self.endpoint.pipe_name()) {
            Ok(p) => p,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(_) => {
                return Err(err(
                    "Observation unavailable; activity may still be running.",
                ))
            }
        };
        let server = pipe_server_pid(&pipe).map_err(|_| err("Runtime identity unavailable."))?;
        let v: Value = tokio::time::timeout(Duration::from_secs(1), async {
            protocol::write(&mut pipe, &request).await?;
            protocol::read(&mut pipe).await
        })
        .await
        .map_err(|_| err("Observation unavailable; activity may still be running."))?
        .map_err(|_| err("Observation unavailable."))?;
        if v["ok"] != true {
            return Err(v["error"]
                .as_str()
                .unwrap_or("monitor_observation_failed")
                .into());
        }
        let data = v["observation"].clone();
        if data["monitorApi"] != 2
            || data["operations"].as_array().is_none_or(|a| a.len() > 32)
            || data["pid"].as_u64() != Some(server as u64)
        {
            return Err(err("monitor_contract"));
        }
        let mut cached = self.monitor_target.lock().unwrap();
        if cached
            .as_ref()
            .is_none_or(|t| data["instance"] != t.instance)
        {
            let process = ControlledProcess::pin(server, &data["processIdentity"])
                .map_err(|_| err("Runtime identity changed; refresh before acting."))?;
            let sha256 = data["executableSha256"]
                .as_str()
                .filter(|s| package::valid_digest(s))
                .ok_or("runtime_identity")?
                .to_string();
            process
                .verify_image(&sha256)
                .map_err(|_| err("Runtime installation changed; controls are unavailable."))?;
            *cached = Some(Arc::new(Target {
                instance: data["instance"].as_str().ok_or("runtime_identity")?.into(),
                workspace: data["workspaceId"]
                    .as_str()
                    .ok_or("workspace_identity")?
                    .into(),
                sha256,
                process,
            }));
        }
        Ok(Some(data))
    }
    fn target(&self, c: &Control) -> Result<Arc<Target>> {
        self.monitor_target
            .lock()
            .unwrap()
            .as_ref()
            .filter(|t| t.instance == c.instance && t.workspace == c.workspace_id)
            .cloned()
            .ok_or_else(|| err("Runtime identity changed; refresh before acting."))
    }
    pub async fn monitor_control(&self, c: Control) -> Result<Value> {
        // Emergency control is deliberately independent of the IPC/action queue.
        if c.action == "stop_now" {
            return self.terminate_runtime(&c, true).await;
        }
        let _guard = self.actions.lock().await;
        if c.action == "shutdown" {
            return self.terminate_runtime(&c, false).await;
        }
        let current = self.monitor_observe(0).await?.ok_or("runtime_offline")?;
        if current["instance"] != c.instance || current["workspaceId"] != c.workspace_id {
            return Err(err("Runtime identity changed; refresh before acting."));
        }
        let v = transport::request_timeout(
            &self.endpoint,
            &Request::MonitorControl {
                instance: c.instance,
                workspace_id: c.workspace_id,
                action: c.action,
                arguments: c.arguments,
            },
            Duration::from_secs(2),
        )
        .await
        .map_err(|_| err("Action acknowledgement unknown. Refresh before retrying."))?;
        if v["ok"] != true {
            return Err(v["error"]
                .as_str()
                .unwrap_or("monitor_action_failed")
                .into());
        }
        Ok(v["result"].clone())
    }
    async fn terminate_runtime(&self, c: &Control, emergency: bool) -> Result<Value> {
        let target = self.target(c)?;
        if target
            .process
            .exited()
            .map_err(|_| err("Runtime identity unavailable."))?
        {
            return Err(err(
                "The previously observed TournamentAI has exited. Refresh to check current status.",
            ));
        }
        let pause_saved = tournamentai_science_host::owner_settings::Store::request_pause(
            self.endpoint.pipe_name(),
        )
        .is_ok();
        let deadline =
            tokio::time::Instant::now() + Duration::from_secs(if emergency { 0 } else { 10 });
        if !emergency
            && !target
                .process
                .exited()
                .map_err(|_| err("Runtime termination unconfirmed."))?
        {
            let request = Request::MonitorControl {
                instance: c.instance.clone(),
                workspace_id: c.workspace_id.clone(),
                action: "shutdown".into(),
                arguments: Value::Null,
            };
            // Time spent waiting for a stuck handler is part of the same ten seconds.
            if let Ok(Ok(v)) = tokio::time::timeout_at(
                deadline,
                transport::request_timeout(&self.endpoint, &request, Duration::from_secs(10)),
            )
            .await
            {
                if v["ok"] != true
                    && matches!(
                        v["error"].as_str(),
                        Some("instance_mismatch" | "workspace_mismatch")
                    )
                {
                    return Err(err("Runtime identity changed; nothing was terminated."));
                }
            }
        }
        while !target
            .process
            .exited()
            .map_err(|_| err("Runtime termination unconfirmed."))?
            && tokio::time::Instant::now() < deadline
        {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let forced = !target
            .process
            .exited()
            .map_err(|_| err("Runtime termination unconfirmed."))?;
        if forced {
            target.process.terminate(&target.sha256).map_err(|_| {
                err("Could not verify and stop TournamentAI. Nothing else was terminated.")
            })?;
        }
        let reap = tokio::time::Instant::now() + Duration::from_secs(4);
        while !target
            .process
            .exited()
            .map_err(|_| err("Runtime termination unconfirmed."))?
        {
            if tokio::time::Instant::now() >= reap {
                return Err(err("TournamentAI exit is not confirmed."));
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        Ok(
            serde_json::json!({"terminated":true,"forced":forced,"pauseSaved":pause_saved,"nextStartPaused":true}),
        )
    }
    pub async fn monitor_detail(
        &self,
        instance: &str,
        workspace: &str,
        view: &str,
        id: Option<&str>,
    ) -> Result<Value> {
        let v = transport::request_timeout(
            &self.endpoint,
            &Request::MonitorDetail {
                instance: instance.into(),
                workspace_id: workspace.into(),
                view: view.into(),
                id: id.map(str::to_string),
            },
            Duration::from_secs(2),
        )
        .await
        .map_err(|_| err("Details are unavailable. Activity may still be running."))?;
        if v["ok"] != true {
            return Err(v["error"]
                .as_str()
                .unwrap_or("monitor_detail_failed")
                .into());
        }
        Ok(v["result"].clone())
    }
}
