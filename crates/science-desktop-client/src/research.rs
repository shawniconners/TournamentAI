//! Attachment-only application operations. No host launch or archive file access.
use super::*;
use tournamentai_science_host::research::{Access, Authority, MAX_REPLY};
/// Independent client permissions; all default to observation only.
#[derive(Clone, Copy, Default)]
pub struct ResearchPermissions {
    pub operate: bool,
    pub artifacts: bool,
    pub practice: bool,
    pub evaluation_results: bool,
    pub remote_acquisition: bool,
}
impl Client {
    pub async fn research(
        &self,
        operate: bool,
        artifacts: bool,
        tool: &str,
        arguments: Value,
    ) -> Result<Value> {
        self.research_with_preparation(operate, artifacts, false, tool, arguments)
            .await
    }
    pub async fn research_with_preparation(
        &self,
        operate: bool,
        artifacts: bool,
        practice: bool,
        tool: &str,
        arguments: Value,
    ) -> Result<Value> {
        self.research_with_evaluation(operate, artifacts, practice, false, tool, arguments)
            .await
    }
    pub async fn research_with_evaluation(
        &self,
        operate: bool,
        artifacts: bool,
        practice: bool,
        evaluation_results: bool,
        tool: &str,
        arguments: Value,
    ) -> Result<Value> {
        self.research_with_permissions(
            ResearchPermissions {
                operate,
                artifacts,
                practice,
                evaluation_results,
                remote_acquisition: false,
            },
            tool,
            arguments,
        )
        .await
    }
    pub async fn research_with_permissions(
        &self,
        permissions: ResearchPermissions,
        tool: &str,
        arguments: Value,
    ) -> Result<Value> {
        let ResearchPermissions {
            operate,
            artifacts,
            practice,
            evaluation_results,
            remote_acquisition,
        } = permissions;
        let path = self
            .workspace
            .as_ref()
            .ok_or("Research interface requires an explicitly configured workspace.")?;
        let capability = if remote_acquisition
            || tool.starts_with("tournamentai_acquisition_")
            || practice
            || evaluation_results
            || tool.starts_with("tournamentai_evaluation_")
            || tool.starts_with("tournamentai_preparation_")
        {
            self.capabilities().await?
        } else {
            None
        };
        if tool.starts_with("tournamentai_preparation_") && capability.is_none() {
            return Err("runtime_offline".into());
        }
        let supports_evaluation = capability.as_ref().is_some_and(|c| {
            c["features"]["localExhibition"] == true && c["features"]["evaluationApi"] == 1
        });
        let supports_acquisition = capability.as_ref().is_some_and(|c| {
            c["features"]["remoteAcquisition"] == true && c["features"]["acquisitionApi"] == 1
        });
        if tool.starts_with("tournamentai_acquisition_") && !supports_acquisition {
            return Err("acquisition_runtime_upgrade_required".into());
        }
        if (evaluation_results || tool.starts_with("tournamentai_evaluation_"))
            && !supports_evaluation
        {
            return Err("evaluation_runtime_upgrade_required".into());
        }
        let supports_preparation =
            capability.is_some_and(|c| c["features"]["localPreparation"] == true);
        if tool.starts_with("tournamentai_preparation_") && !supports_preparation {
            return Err("preparation_runtime_upgrade_required".into());
        }
        let access = Access {
            workspace_path: path.to_string_lossy().into_owned(),
            operate,
            artifacts,
            practice: practice && supports_preparation,
            evaluation_results: evaluation_results && supports_evaluation,
            remote_acquisition: remote_acquisition && supports_acquisition,
        };
        let Some(host) = self.wire_status().await? else {
            if tool != "tournamentai_runtime_status" {
                return Err("runtime_offline".into());
            }
            return Ok(
                serde_json::json!({"interfaceVersion":1,"workspaceId":null,"runtimeInstanceId":null,"sampledAtUptimeMs":null,"data":{"connected":false,"runtimeCapabilities":null,"access":{"operate":operate,"artifacts":artifacts},"declaredScientificGuide":tournamentai_science_host::research::schema::guide(),"action":"The owner must launch the runtime independently. This adapter never launches or restarts it."}}),
            );
        };
        if host.build.as_ref().and_then(|b| b["version"].as_str()) != Some("0.9.0") {
            return if tool == "tournamentai_runtime_status" {
                Ok(
                    serde_json::json!({"interfaceVersion":1,"workspaceId":null,"runtimeInstanceId":host.instance,"sampledAtUptimeMs":null,"data":{"connected":true,"compatible":false,"build":host.build,"action":"Preserve older RAM-only work and explicitly upgrade an idle host. No automatic restart.","declaredScientificGuide":tournamentai_science_host::research::schema::guide()}}),
                )
            } else {
                Err("runtime_incompatible".into())
            };
        }
        let response = transport::request(
            &self.endpoint,
            &Request::Research {
                access,
                tool: tool.into(),
                arguments,
            },
        )
        .await
        .map_err(|_| "research_acknowledgement_unknown; inspect operationId or retry unchanged")?;
        if response["ok"] != true {
            return Err(response["error"]
                .as_str()
                .filter(|s| {
                    s.len() < 80 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                })
                .unwrap_or("research_response")
                .into());
        }
        let value = response["research"].clone();
        if serde_json::to_vec(&value)
            .map_err(|_| "research_response")?
            .len()
            > MAX_REPLY
        {
            return Err("research_response_limit".into());
        }
        Ok(value)
    }
    pub async fn owner_authority(&self, policy: Authority) -> Result<Value> {
        let instance = self
            .status()
            .await?
            .ok_or("runtime_offline")?
            .identity
            .instance;
        Ok(self
            .manager_call(Request::OwnerAuthority { instance, policy })
            .await?["authority"]
            .clone())
    }
    pub async fn preparation_owner(&self, action: String, arguments: Value) -> Result<Value> {
        if action.starts_with("acquisition_")
            && !self
                .capabilities()
                .await?
                .is_some_and(|c| c["features"]["remoteAcquisition"] == true)
        {
            return Err("acquisition_runtime_upgrade_required".into());
        }
        if !self
            .capabilities()
            .await?
            .is_some_and(|c| c["features"]["localPreparation"] == true)
        {
            return Err("preparation_runtime_upgrade_required".into());
        }
        if action.starts_with("evaluation_")
            && !self
                .capabilities()
                .await?
                .is_some_and(|c| c["features"]["localExhibition"] == true)
        {
            return Err("evaluation_runtime_upgrade_required".into());
        }
        let instance = self
            .status()
            .await?
            .ok_or("runtime_offline")?
            .identity
            .instance;
        Ok(self
            .manager_call(Request::PreparationOwner {
                instance,
                action,
                arguments,
            })
            .await?["preparation"]
            .clone())
    }
}
