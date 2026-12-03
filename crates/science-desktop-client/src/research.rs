//! Attachment-only scientific interface v2. No capability switches.
use super::*;
use tournamentai_science_host::research::{Access, MAX_REPLY};
impl Client {
    pub async fn research(&self, tool: &str, arguments: Value) -> Result<Value> {
        let path = self
            .workspace
            .as_ref()
            .ok_or("Research requires an explicit workspace")?;
        let Some(host) = self
            .wire_status()
            .await
            .map_err(|_| "acknowledgement_unknown_replay_original_operation")?
        else {
            return if tool == "tournamentai_runtime_status" {
                Ok(
                    serde_json::json!({"interfaceVersion":2,"workspaceId":null,"runtimeInstanceId":null,"sampledAtUptimeMs":null,"data":{"connected":false,"scientificGuide":tournamentai_science_host::research::schema::guide()}}),
                )
            } else {
                Err("runtime_offline".into())
            };
        };
        if host.build.as_ref().and_then(|b| b["version"].as_str()) != Some("0.10.0") {
            return Err("runtime_incompatible_reconnect_v2".into());
        }
        let response = transport::request(
            &self.endpoint,
            &Request::Research {
                access: Access {
                    workspace_path: path.to_string_lossy().into_owned(),
                },
                tool: tool.into(),
                arguments,
            },
        )
        .await
        .map_err(|_| "acknowledgement_unknown_replay_original_operation")?;
        if response["ok"] != true {
            return Err(response["error"]
                .as_str()
                .unwrap_or("research_failed")
                .into());
        }
        let value = response["research"].clone();
        if serde_json::to_vec(&value)
            .map_err(|_| "research_encoding")?
            .len()
            > MAX_REPLY
        {
            return Err("research_response_limit".into());
        }
        Ok(value)
    }
}
