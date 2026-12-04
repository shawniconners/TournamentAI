use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::io;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
pub const VERSION: u32 = 2;
pub const MAX_CONTROL: usize = 64 * 1024;
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    MonitorObserve {
        workspace_path: Option<String>,
        offset: usize,
        limit: usize,
    },
    MonitorDetail {
        instance: String,
        workspace_id: String,
        view: String,
        id: Option<String>,
    },
    MonitorControl {
        instance: String,
        workspace_id: String,
        action: String,
        arguments: serde_json::Value,
    },
    OwnerSettingsUpdate {
        instance: String,
        update: crate::owner_settings::Update,
    },
    OwnerShutdown {
        instance: String,
    },
    RuntimeSessions {
        after: String,
        limit: usize,
    },
    ImplementationList {
        after: String,
        limit: usize,
    },
    ImplementationGet {
        id: String,
    },
    ImplementationPreserve {
        instance: String,
    },
    ImplementationExport {
        instance: String,
        request: String,
        id: String,
        destination: String,
    },
    Research {
        access: crate::research::Access,
        tool: String,
        arguments: serde_json::Value,
    },
    ArchiveStatus,
    ArchiveList {
        after: u64,
        through: Option<u64>,
        limit: usize,
    },
    ArchiveAttempt {
        attempt: String,
    },
    ArchiveResult {
        attempt: String,
    },
    ArchiveChampion {
        champion: String,
    },
    ArchiveOperation {
        request: String,
    },
    #[cfg(feature = "verification-fixtures")]
    ArchiveImportPrepare {
        request: String,
        length: usize,
        sha256: String,
    },
    #[cfg(feature = "verification-fixtures")]
    ArchiveSubmitDataset {
        request: String,
        dataset_version: String,
        seeds: Vec<String>,
        config: serde_json::Value,
        workers: usize,
    },
    ArchiveRun {
        request: String,
        attempt: String,
        retry: bool,
    },
    ArchiveCancelPaused {
        attempt: String,
    },
    ArchiveVerify,
    ArchiveBackup {
        instance: String,
        request: String,
        destination: String,
    },
    ArchiveRestore {
        instance: String,
        request: String,
        source: String,
        destination: String,
    },
    ApplicationCapabilities,
    ApplicationSnapshot,
    #[cfg(feature = "verification-fixtures")]
    ApplicationBatchPrepare {
        instance: String,
        batch: String,
        workers: usize,
        length: usize,
        sha256: String,
    },
    #[cfg(feature = "verification-fixtures")]
    PrepareChecked {
        instance: String,
        expected_job: String,
        replace_completed: bool,
        job: String,
        length: usize,
        sha256: String,
    },
    StartChecked {
        instance: String,
        job: String,
    },
    CancelChecked {
        instance: String,
        job: String,
    },
    ManagerStatus,
    BatchStatus {
        batch: String,
    },
    #[cfg(feature = "verification-fixtures")]
    ManagerConfigure {
        workers: usize,
    },
    #[cfg(feature = "verification-fixtures")]
    BatchPrepare {
        batch: String,
        length: usize,
        sha256: String,
    },
    JobStatus {
        job: String,
    },
    JobCancel {
        instance: String,
        job: String,
    },
    BatchCancel {
        instance: String,
        batch: String,
    },
    JobRelease {
        instance: String,
        job: String,
    },
    JobResult {
        job: String,
    },
    JobMetadata {
        job: String,
    },
    Status,
    #[cfg(feature = "verification-fixtures")]
    Prepare {
        job: String,
        length: usize,
        sha256: String,
    },
    Start {
        job: String,
    },
    Cancel {
        job: String,
    },
    Result {
        job: String,
    },
    Shutdown,
    ShutdownIfIdle {
        instance: String,
        job: String,
        discard_completed: bool,
    },
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BulkHeader {
    pub protocol: u32,
    pub token: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Offer {
    pub pipe: String,
    pub token: String,
    pub length: usize,
    pub sha256: String,
}
pub async fn read<T: DeserializeOwned>(s: &mut (impl AsyncRead + Unpin)) -> io::Result<T> {
    let n = s.read_u32().await? as usize;
    if n == 0 || n > MAX_CONTROL {
        return Err(io::Error::other("control_length"));
    }
    let mut b = vec![0; n];
    s.read_exact(&mut b).await?;
    serde_json::from_slice(&b).map_err(|_| io::Error::other("control_schema"))
}
pub async fn write<T: Serialize>(s: &mut (impl AsyncWrite + Unpin), v: &T) -> io::Result<()> {
    let b = serde_json::to_vec(v).map_err(io::Error::other)?;
    if b.len() > MAX_CONTROL {
        return Err(io::Error::other("control_length"));
    }
    s.write_u32(b.len() as u32).await?;
    s.write_all(&b).await?;
    s.flush().await
}

#[cfg(all(test, not(feature = "verification-fixtures")))]
mod phase8b_tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn removed_uploads_and_owner_authority_fail_closed() {
        for op in [
            "prepare",
            "prepare_checked",
            "batch_prepare",
            "application_batch_prepare",
            "archive_import_prepare",
            "owner_authority",
            "preparation_owner",
            "archive_limit",
            "manager_configure",
            "archive_submit_dataset",
        ] {
            assert!(
                serde_json::from_value::<Request>(json!({"op":op}))
                    .unwrap_err()
                    .to_string()
                    .contains("unknown variant"),
                "{op}"
            );
        }
        assert!(serde_json::from_value::<crate::research::Access>(
            json!({"workspacePath":"C:/test","operate":true})
        )
        .is_err());
    }
}
