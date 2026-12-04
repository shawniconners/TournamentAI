//! Shared application operations. Tauri and CLI are adapters; the host admits work.
#![cfg(windows)]
#[cfg(feature = "verification-fixtures")]
pub mod cached_input;
pub mod paths;
pub mod runtime;
#[cfg(feature = "verification-fixtures")]
use cached_input::Store;
use serde::Deserialize;
use serde_json::Value;
use std::ops::Deref;
#[cfg(feature = "verification-fixtures")]
use std::path::Path;
#[cfg(feature = "verification-fixtures")]
use std::sync::Arc;
pub use tournamentai_science_desktop_client::{
    experiments::Submission, Client, Identity, Snapshot, Start,
};

pub struct Application(Client);
impl Deref for Application {
    type Target = Client;
    fn deref(&self) -> &Client {
        &self.0
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Submit {
    pub snapshot_id: String,
    pub request_id: String,
    pub seeds: Vec<String>,
    pub config: Value,
    pub workers: usize,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Run {
    pub snapshot_id: String,
    pub request_id: String,
    pub config: Value,
    pub expected: Option<Identity>,
    pub replace_completed: bool,
}

impl Application {
    pub fn desktop() -> Result<Self, String> {
        Client::desktop().map(Self)
    }
    pub fn new(namespace: &str) -> Result<Self, String> {
        Client::new(namespace).map(Self)
    }
    pub fn with_workspace(namespace: &str, path: std::path::PathBuf) -> Result<Self, String> {
        Client::with_workspace(namespace, path).map(Self)
    }
    pub fn seed() -> Result<String, String> {
        tournamentai_science_host::nonce()
            .map(|s| s[..32].into())
            .map_err(|_| "OS random seed generation failed.".into())
    }
    #[cfg(feature = "verification-fixtures")]
    pub async fn submit(
        &self,
        cache: Arc<Store>,
        path: &Path,
        profile: &str,
        request: Submit,
    ) -> Result<String, String> {
        let mut config = request.config;
        config.as_object_mut().ok_or("Invalid settings.")?.insert(
            "seed".into(),
            serde_json::json!(request.seeds.first().ok_or("Provide at least one seed.")?),
        );
        let cycles = config["cycles"].as_u64().ok_or("Invalid cycle count.")?;
        let bytes = snapshot_package(cache, request.snapshot_id, config).await?;
        self.0
            .submit_experiment(
                path,
                profile,
                Submission {
                    request_id: request.request_id,
                    seeds: request.seeds,
                    cycles,
                    workers: request.workers,
                },
                bytes,
            )
            .await
    }
    #[cfg(feature = "verification-fixtures")]
    pub async fn start_league(
        &self,
        cache: Arc<Store>,
        path: &Path,
        profile: &str,
        request: Run,
    ) -> Result<Snapshot, String> {
        if let Some(s) = self.0.status().await? {
            if matches!(s.state.as_str(), "preparing" | "running" | "stop_requested") {
                return Err(
                    "A scientific run is already active. Reconnect or stop it first.".into(),
                );
            }
            if s.result_available
                && (!request.replace_completed || request.expected.as_ref() != Some(&s.identity))
            {
                return Err("Confirm replacement of the current active Champion before starting another League.".into());
            }
        }
        let bytes = snapshot_package(cache, request.snapshot_id, request.config).await?;
        self.0
            .start_local_profile(path, &request.request_id, request.expected, bytes, profile)
            .await
    }
}

#[cfg(feature = "verification-fixtures")]
async fn snapshot_package(cache: Arc<Store>, id: String, config: Value) -> Result<Vec<u8>, String> {
    tournamentai_science_host::local_input::validate_config(&config)
        .map_err(|_| "Invalid League settings. Nothing started.")?;
    tokio::task::spawn_blocking(move || {
        let raw = cache.execution_bytes(&id).map_err(|e| e.to_string())?;
        tournamentai_science_host::local_input::encode(
            &id,
            &config,
            &raw.manifest,
            &raw.practice,
            &raw.championship,
        )
        .map_err(|_| "Invalid or oversized immutable input pair.".to_string())
    })
    .await
    .map_err(|_| "Snapshot reverification failed.")?
}
