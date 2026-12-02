//! Small owner-monitor requests. Normal observation does not invoke legacy status.
use super::*;
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Control {
    pub instance: String,
    pub workspace_id: String,
    pub action: String,
    #[serde(default)]
    pub arguments: Value,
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
        // Unlike mutation handshakes, observation must distinguish an absent pipe
        // immediately. The general transport retries absence for three seconds.
        let mut pipe = match ClientOptions::new().open(self.endpoint.pipe_name()) {
            Ok(pipe) => pipe,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(_) => {
                return Err(err(
                    "Observation unavailable; the runtime may still be working.",
                ))
            }
        };
        let v: Value = tokio::time::timeout(Duration::from_secs(2), async {
            protocol::write(&mut pipe, &request).await?;
            protocol::read(&mut pipe).await
        })
        .await
        .map_err(|_| err("Observation timed out; the runtime may still be working."))?
        .map_err(|_| {
            err("Observation unavailable. An older runtime may require an explicit idle upgrade.")
        })?;
        if v["ok"] != true {
            return Err(v["error"]
                .as_str()
                .unwrap_or("monitor_observation_failed")
                .into());
        }
        let data = v["observation"].clone();
        if data["monitorApi"] != 1 || data["operations"].as_array().is_none_or(|a| a.len() > 32) {
            return Err(err("monitor_contract"));
        }
        Ok(Some(data))
    }
    pub async fn monitor_control(&self, control: Control) -> Result<Value> {
        let _guard = self.actions.lock().await;
        let current = self.monitor_observe(0).await?.ok_or("runtime_offline")?;
        if current["instance"] != control.instance || current["workspaceId"] != control.workspace_id
        {
            return Err(err("Runtime identity changed; refresh before acting."));
        }
        let original = if control.action == "shutdown" {
            Some(crate::monitor_process(
                current["pid"].as_u64().ok_or("runtime_identity")? as u32,
            )?)
        } else {
            None
        };
        let v = transport::request_timeout(
            &self.endpoint,
            &Request::MonitorControl {
                instance: control.instance,
                workspace_id: control.workspace_id,
                action: control.action,
                arguments: control.arguments,
            },
            Duration::from_secs(30),
        )
        .await
        .map_err(|_| err("Owner action acknowledgement unknown; refresh before retrying."))?;
        if v["ok"] != true {
            return Err(v["error"]
                .as_str()
                .unwrap_or("monitor_action_failed")
                .into());
        }
        if let Some(original) = original {
            original
                .wait()
                .await
                .map_err(|_| err("Original process termination unconfirmed."))?;
        }
        Ok(v["result"].clone())
    }
}
