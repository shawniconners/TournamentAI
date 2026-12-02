//! Durable archive methods use the same authenticated native boundary.
use super::*;
use serde_json::json;

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DatasetSubmission {
    pub request_id: String,
    pub dataset_version_id: String,
    pub seeds: Vec<String>,
    pub config: Value,
    pub workers: usize,
}
pub struct StagePair {
    pub manifest: Vec<u8>,
    pub practice: Vec<u8>,
    pub championship: Vec<u8>,
}
impl Client {
    pub async fn archive_cancel_paused(&self, attempt: String) -> Result<Value> {
        self.archive_json(Request::ArchiveCancelPaused { attempt })
            .await
    }
    pub async fn archive_status(&self) -> Result<Value> {
        Ok(self.manager_call(Request::ArchiveStatus).await?["workspace"].clone())
    }
    async fn archive_json(&self, request: Request) -> Result<Value> {
        let _guard = self.actions.lock().await;
        let bytes = self.experiment_bulk(request).await?;
        serde_json::from_slice(&bytes).map_err(|_| err("Invalid archive response."))
    }
    pub async fn archive_list(
        &self,
        after: u64,
        through: Option<u64>,
        limit: usize,
    ) -> Result<Value> {
        self.archive_json(Request::ArchiveList {
            after,
            through,
            limit,
        })
        .await
    }
    pub async fn archive_attempt(&self, attempt: String) -> Result<Value> {
        self.archive_json(Request::ArchiveAttempt { attempt }).await
    }
    pub async fn archive_result(&self, attempt: String) -> Result<Value> {
        self.archive_json(Request::ArchiveResult { attempt }).await
    }
    pub async fn archive_champion(&self, champion: String) -> Result<Value> {
        self.archive_json(Request::ArchiveChampion { champion })
            .await
    }
    pub async fn archive_operation(&self, request: String) -> Result<Value> {
        self.archive_json(Request::ArchiveOperation { request })
            .await
    }
    pub async fn archive_run(
        &self,
        request: String,
        attempt: String,
        retry: bool,
    ) -> Result<Value> {
        self.archive_json(Request::ArchiveRun {
            request,
            attempt,
            retry,
        })
        .await
    }
    pub async fn import_stages(
        &self,
        path: &Path,
        profile: &str,
        request: String,
        pair: StagePair,
    ) -> Result<Value> {
        let config = json!({"seed":"0".repeat(32),"cycles":1,"shape":{"codeLines":2,"constants":2,"variables":2},"diversityPasses":0});
        let bytes = tournamentai_science_host::local_input::encode(
            &digest(&pair.manifest),
            &config,
            &pair.manifest,
            &pair.practice,
            &pair.championship,
        )
        .map_err(err)?;
        tournamentai_science_host::local_input::admit(&bytes).map_err(err)?;
        let _guard = self.actions.lock().await;
        let host = self.ensure(path).await?;
        if !application::durable(&host) {
            return Err(err(
                "Import requires the durable runtime. Explicitly upgrade an idle older host.",
            ));
        }
        check_profile(&host, profile)?;
        let response = self
            .manager_call(Request::ArchiveImportPrepare {
                request,
                length: bytes.len(),
                sha256: digest(&bytes),
            })
            .await?;
        let offer: Offer = serde_json::from_value(response["upload"].clone())
            .map_err(|_| err("Missing import offer."))?;
        self.check_offer(&offer, package::MAX_PACKAGE)?;
        if offer.sha256 != digest(&bytes) || offer.length != bytes.len() {
            return Err(err("Import commitment changed."));
        }
        let ack = transport::upload(&offer, &bytes)
            .await
            .map_err(|_| err("Import acknowledgement interrupted. Retry the unchanged request."))?;
        if ack["ok"] != true {
            return Err(format!(
                "Import refused: {}",
                ack["error"].as_str().unwrap_or("archive_storage")
            ));
        }
        Ok(ack["import"].clone())
    }
    pub async fn submit_dataset(
        &self,
        path: &Path,
        profile: &str,
        request: DatasetSubmission,
    ) -> Result<Value> {
        let host = self.ensure(path).await?;
        if !application::durable(&host) {
            return Err(err("Dataset execution requires the durable runtime."));
        }
        check_profile(&host, profile)?;
        self.archive_json(Request::ArchiveSubmitDataset {
            request: request.request_id,
            dataset_version: request.dataset_version_id,
            seeds: request.seeds,
            config: request.config,
            workers: request.workers,
        })
        .await
    }
    async fn archive_instance(&self) -> Result<String> {
        Ok(self
            .status()
            .await?
            .ok_or("Runtime is not connected. Launch explicitly.")?
            .identity
            .instance)
    }
    pub async fn archive_limit(&self, bytes: u64) -> Result<Value> {
        self.archive_json(Request::ArchiveLimit {
            instance: self.archive_instance().await?,
            bytes,
        })
        .await
    }
    async fn archive_long(&self, request: Request) -> Result<Value> {
        let _guard = self.actions.lock().await;
        self.check_workspace().await?;
        let response=transport::request_timeout(&self.endpoint,&request,Duration::from_secs(600)).await.map_err(|_|err("Archive maintenance response interrupted; inspect its operation record before retrying."))?;
        if response["ok"] != true {
            return Err(format!(
                "Archive request refused: {}",
                response["error"].as_str().unwrap_or("archive_storage")
            ));
        }
        let offer: Offer = serde_json::from_value(response["download"].clone())
            .map_err(|_| err("Missing archive offer."))?;
        self.check_offer(&offer, package::MAX_RESULT)?;
        let bytes = transport::download(&offer)
            .await
            .map_err(|_| err("Archive response transfer interrupted."))?;
        serde_json::from_slice(&bytes).map_err(|_| err("Invalid archive response."))
    }
    pub async fn archive_verify(&self) -> Result<Value> {
        self.archive_long(Request::ArchiveVerify).await
    }
    pub async fn archive_backup(&self, request: String, destination: String) -> Result<Value> {
        self.archive_long(Request::ArchiveBackup {
            instance: self.archive_instance().await?,
            request,
            destination,
        })
        .await
    }
    pub async fn archive_restore(
        &self,
        request: String,
        source: String,
        destination: String,
    ) -> Result<Value> {
        self.archive_long(Request::ArchiveRestore {
            instance: self.archive_instance().await?,
            request,
            source,
            destination,
        })
        .await
    }
}
