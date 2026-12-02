//! Application contract over the existing native transport. No scientific rules.
use crate::{core::Host, manager, package};
use serde_json::{json, Value};
use std::sync::atomic::Ordering;

pub const VERSION: u32 = 3;
pub const MAX_SNAPSHOT: usize = 1024 * 1024;
pub const MAX_REQUESTS: usize = 4096;

pub fn valid_workers(workers: usize, cpu_limit: usize) -> bool {
    workers > 0 && workers <= cpu_limit
}

pub fn batch_commitment(sha: &str, workers: usize) -> String {
    crate::digest(format!("application-v1:{workers}:{sha}").as_bytes())
}

impl Host {
    pub fn capabilities(&self) -> Value {
        json!({"applicationApi":VERSION,"nativeProtocol":crate::protocol::VERSION,
            "hostContract":3,"build":crate::build_info(),"instance":self.instance,
            "scientificVersion":"micro-league-v2","engineVersion":"tai-engine-v8","tennisVersion":"tai-tennis-v9",
            "limits":{"jobs":manager::MAX_JOBS,"batches":manager::MAX_BATCHES,
                "workers":self.manager.cpu_limit,"requestRecords":if self.archive.is_some(){None}else{Some(MAX_REQUESTS)},
                "snapshotBytes":MAX_SNAPSHOT,"packageBytes":package::MAX_PACKAGE,"archivePage":crate::archive::MAX_PAGE},
            "features":{"monitorApi":1,"ownerSettingsApi":1,"workerRequestSemantics":2,"atomicBatchAdmission":true,"consistentInventory":true,
                "checkedSingleReplacement":true,"guardedCancellation":true,"durableArchive":self.archive.is_some(),"offlinePreparedPairImport":self.archive.is_some(),"pausedCancellation":self.archive.is_some(),"localPreparation":self.archive.is_some(),"localExhibition":self.archive.is_some(),"evaluationApi":if self.archive.is_some(){Some(1)}else{None},"remoteAcquisition":self.archive.is_some(),"acquisitionApi":if self.archive.is_some(){Some(1)}else{None}},
            "ownerSettings":self.compute.owner_settings(),"workspace":self.archive.as_ref().map(|a|a.info()),"lifecycle":self.lifecycle(),"operationalMeasurement":self.operational_measurement(),
            "stateLifetime":if self.archive.is_some(){"durable archive; active inventory is process-local"}else{"process"},"idempotencyLifetime":if self.archive.is_some(){"workspace"}else{"process"},
            "progress":{"runtimeResponseIsScientificProgress":false,"naturalRalliesMayDelayProgressAndCancellation":true},
            "platform":"windows","automaticStartup":false,"durableResults":self.archive.is_some()})
    }

    /// Hold all publication locks in the established order. The manager captures
    /// IDs, jobs and aggregates under one lock; no per-job polling or pagination drift.
    pub fn application_snapshot(&self) -> Value {
        let state = self.state.lock().unwrap();
        let pending = self.batch_upload.lock().unwrap();
        let error = self.batch_error.lock().unwrap();
        let mut value = self.manager.inventory();
        value["instance"] = json!(self.instance);
        value["ownerSettings"] = self.compute.owner_settings();
        value["applicationApi"] = json!(VERSION);
        value["archive"] = json!(self.archive.as_ref().map(|a| a.info()));
        value["singleLeagueState"] = json!(state.phase.name());
        value["singleLeagueResult"] = json!(state.result.is_some());
        value["pendingBatch"] = json!(pending.as_ref().map(|p| &p.batch));
        value["admissionError"] = json!(*error);
        value["snapshotSequence"] = json!(self.snapshot_sequence.fetch_add(1, Ordering::Relaxed));
        value["sampledAtUptimeMs"] = json!(self.started.elapsed().as_millis() as u64);
        value["consistent"] = json!(true);
        value
    }
}
