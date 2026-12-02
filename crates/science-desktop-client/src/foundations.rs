//! Phase 5A owner operations on the same native boundary. No archive writes here.
use super::*;
use serde_json::json;
impl Client {
    pub async fn owner_settings(&self) -> Result<Value> {
        self.check_workspace().await?;
        let caps = self.capabilities().await?.ok_or("runtime_offline")?;
        if caps["features"]["ownerSettingsApi"] != 1 {
            return Err(err(
                "owner_settings_unsupported: explicitly upgrade an idle runtime",
            ));
        }
        Ok(caps["ownerSettings"].clone())
    }
    pub async fn owner_settings_update(
        &self,
        update: tournamentai_science_host::owner_settings::Update,
    ) -> Result<Value> {
        let _guard = self.actions.lock().await;
        self.check_workspace().await?;
        let caps = self.capabilities().await?.ok_or("runtime_offline")?;
        if caps["features"]["ownerSettingsApi"] != 1 {
            return Err(err(
                "owner_settings_unsupported: explicitly upgrade an idle runtime",
            ));
        }
        let instance = caps["instance"]
            .as_str()
            .ok_or("runtime_identity")?
            .to_string();
        let reply = self
            .manager_call(Request::OwnerSettingsUpdate { instance, update })
            .await?;
        Ok(reply["ownerSettings"].clone())
    }
    async fn require_foundations(&self) -> Result<Value> {
        let capabilities = self.capabilities().await?.ok_or("runtime_offline")?;
        if capabilities["lifecycle"]["foundationVersion"] != 1 {
            return Err(err("foundation_version_unsupported: preserve work and explicitly upgrade an idle runtime; nothing was replaced"));
        }
        Ok(capabilities)
    }
    pub async fn launch_resident(&self, path: &Path, profile: &str) -> Result<Snapshot> {
        let _guard = self.actions.lock().await;
        let root = self
            .workspace
            .as_ref()
            .ok_or("Resident launch requires an explicit workspace.")?;
        tournamentai_science_host::archive::validate_workspace_layout(root).map_err(err)?;
        if self.wire_status().await?.is_none() {
            let child = tournamentai_science_host::windows::spawn_engine_with_residency(
                path,
                Some(&self.instance_name),
                Some(root),
                true,
            )
            .map_err(|_| err("Resident runtime launch failed."))?;
            let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
            loop {
                if let Some(receipt) = child
                    .startup_diagnostic()
                    .map_err(|_| err("startup_receipt_invalid"))?
                {
                    if receipt["ready"] == false {
                        return Err(err(&format!(
                            "startup_{}: Check workspace ownership, migration and storage.",
                            receipt["code"].as_str().unwrap_or("initialization_failed")
                        )));
                    }
                }
                if let Ok(Ok(Some(_))) =
                    tokio::time::timeout(Duration::from_millis(250), self.wire_status()).await
                {
                    break;
                }
                if child.exited().unwrap_or(true) || tokio::time::Instant::now() >= deadline {
                    if !child.exited().unwrap_or(true) {
                        let _ = child.terminate();
                    }
                    return Err(err("Resident runtime startup failed. Check workspace path, ownership and migration requirements."));
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }
        self.check_workspace().await?;
        let capabilities = self.capabilities().await?.ok_or("runtime_offline")?;
        if capabilities["lifecycle"]["resident"] != true {
            return Err(err("Existing runtime is not resident; explicitly shut down an idle host and relaunch. Nothing was replaced."));
        }
        let status = self.wire_status().await?.ok_or("runtime_offline")?;
        check_profile(&status, profile)?;
        Ok(dto(&status))
    }
    pub async fn owner_shutdown_runtime(&self) -> Result<Value> {
        self.require_foundations().await?;
        let status = self.wire_status().await?.ok_or("runtime_offline")?;
        let original = tournamentai_science_host::windows::ObservedProcess::pin(status.pid)
            .map_err(|_| err("original_process_identity_unavailable"))?;
        let confirmed = self.wire_status().await?.ok_or("runtime_offline")?;
        if status.instance != confirmed.instance || status.pid != confirmed.pid {
            return Err(err("original_process_identity_changed"));
        }
        let value = self
            .manager_call(Request::OwnerShutdown {
                instance: status.instance,
            })
            .await?["shutdown"]
            .clone();
        original
            .wait()
            .await
            .map_err(|_| err("original_process_termination_unconfirmed"))?;
        Ok(value)
    }
    pub async fn runtime_sessions(&self, after: String, limit: usize) -> Result<Value> {
        self.foundation_json(Request::RuntimeSessions { after, limit })
            .await
    }
    pub async fn implementation_list(&self, after: String, limit: usize) -> Result<Value> {
        self.foundation_json(Request::ImplementationList { after, limit })
            .await
    }
    pub async fn implementation_get(&self, id: String) -> Result<Value> {
        self.foundation_json(Request::ImplementationGet { id })
            .await
    }
    pub async fn implementation_preserve(&self) -> Result<Value> {
        let instance = self
            .status()
            .await?
            .ok_or("runtime_offline")?
            .identity
            .instance;
        self.foundation_json(Request::ImplementationPreserve { instance })
            .await
    }
    pub async fn implementation_export(
        &self,
        request: String,
        id: String,
        destination: String,
    ) -> Result<Value> {
        let instance = self
            .status()
            .await?
            .ok_or("runtime_offline")?
            .identity
            .instance;
        self.foundation_json(Request::ImplementationExport {
            instance,
            request,
            id,
            destination,
        })
        .await
    }
    async fn foundation_json(&self, request: Request) -> Result<Value> {
        let _guard = self.actions.lock().await;
        self.check_workspace().await?;
        self.require_foundations().await?;
        let response=transport::request_timeout(&self.endpoint,&request,Duration::from_secs(600)).await.map_err(|_|err("Owner operation acknowledgement unknown; inspect its durable operation before retrying."))?;
        if response["ok"] != true {
            return Err(response["error"]
                .as_str()
                .unwrap_or("foundation_request")
                .into());
        }
        let offer: Offer = serde_json::from_value(response["download"].clone())
            .map_err(|_| err("Missing owner operation offer."))?;
        self.check_offer(&offer, package::MAX_RESULT)?;
        let bytes = transport::download(&offer)
            .await
            .map_err(|_| err("Owner operation transfer interrupted."))?;
        serde_json::from_slice(&bytes).map_err(|_| err("Invalid owner operation response."))
    }
    pub async fn operational_status(&self) -> Result<Value> {
        let caps = self.require_foundations().await?;
        Ok(json!({"lifecycle":caps["lifecycle"],"measurement":caps["operationalMeasurement"]}))
    }
}
