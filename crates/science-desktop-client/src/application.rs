//! Additive application API on the existing native boundary. Legacy hosts remain readable.
use super::*;
use serde_json::json;

pub(super) fn supported(host: &WireStatus) -> bool {
    matches!(
        host.build.as_ref().and_then(|b| b["version"].as_str()),
        Some("0.10.0")
    )
}
#[cfg(feature = "verification-fixtures")]
pub(super) fn durable(host: &WireStatus) -> bool {
    host.build.as_ref().and_then(|b| b["version"].as_str()) == Some("0.10.0")
}

impl Client {
    pub async fn capabilities(&self) -> Result<Option<Value>> {
        let Some(host) = self.wire_status().await? else {
            return Ok(None);
        };
        if !supported(&host) {
            return Ok(Some(json!({"applicationApi":null,"instance":host.instance,
                "build":host.build,"legacy":true,"newWorkAllowed":false,
                "reason":"Explicitly release terminal work and restart an idle host to enable the application API."})));
        }
        let reply = self.manager_call(Request::ApplicationCapabilities).await?;
        let value = &reply["capabilities"];
        if value["instance"] != host.instance
            || !matches!(value["applicationApi"].as_u64(), Some(1..=3))
        {
            return Err(err("Application capability identity/version mismatch."));
        }
        Ok(Some(value.clone()))
    }

    pub(super) async fn application_inventory(&self, host: &WireStatus) -> Result<Value> {
        let mut tries = 0;
        let reply = loop {
            match self.manager_call(Request::ApplicationSnapshot).await {
                Ok(reply) => break reply,
                Err(e) if e.ends_with("transfer_busy") && tries < 40 => {
                    tries += 1;
                    tokio::time::sleep(Duration::from_millis(25)).await;
                }
                Err(e) => return Err(e),
            }
        };
        let offer: Offer = serde_json::from_value(reply["download"].clone())
            .map_err(|_| err("Missing application snapshot offer."))?;
        self.check_offer(&offer, tournamentai_science_host::application::MAX_SNAPSHOT)?;
        let bytes = transport::download(&offer)
            .await
            .map_err(|_| err("Application snapshot transfer interrupted or corrupt."))?;
        let value: Value =
            serde_json::from_slice(&bytes).map_err(|_| err("Invalid application snapshot."))?;
        if value["instance"] != host.instance
            || !matches!(value["applicationApi"].as_u64(), Some(1..=3))
            || value["consistent"] != true
            || value["jobs"]
                .as_array()
                .is_none_or(|a| a.len() > tournamentai_science_host::manager::MAX_JOBS)
            || value["manager"]["jobs"]
                != json!(value["jobs"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|j| &j["job"])
                    .collect::<Vec<_>>())
        {
            return Err(err("Application snapshot identity/inventory mismatch."));
        }
        let jobs = value["jobs"].as_array().unwrap();
        if jobs
            .iter()
            .map(|j| j["job"].as_str())
            .collect::<std::collections::BTreeSet<_>>()
            .len()
            != jobs.len()
            || value["batches"]
                .as_array()
                .is_none_or(|a| a.len() > tournamentai_science_host::manager::MAX_BATCHES)
        {
            return Err(err("Invalid application inventory bounds."));
        }
        for job in jobs {
            if !job["job"]
                .as_str()
                .is_some_and(tournamentai_science_host::manager::valid_id)
                || !matches!(
                    job["state"].as_str(),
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
            let mut config = job["config"].clone();
            config
                .as_object_mut()
                .ok_or("Invalid job config.")?
                .remove("hopperId");
            tournamentai_science_host::local_input::validate_config(&config)
                .map_err(|_| err("Invalid job config."))?;
        }
        Ok(value)
    }

    /// Explicit bootstrap only; read operations never launch a host.
    pub async fn launch(&self, path: &Path, profile: &str) -> Result<Snapshot> {
        let host = self.ensure(path).await?;
        check_profile(&host, profile)?;
        Ok(dto(&host))
    }
}
