use crate::{
    digest, nonce,
    package::{MAX_PACKAGE, MAX_RESULT},
    protocol::Offer,
};
use serde_json::{json, Value};
use std::{
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};
use tournamentai_micro_league_v2::{ErrorKind, MicroEngine, MicroError, MicroInput, Progress};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Preparing,
    Ready,
    Running,
    StopRequested,
    Stopped,
    Completed,
    Failed,
}
impl Phase {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Preparing => "preparing",
            Self::Ready => "ready",
            Self::Running => "running",
            Self::StopRequested => "stop_requested",
            Self::Stopped => "stopped",
            Self::Completed => "completed",
            Self::Failed => "failed",
        }
    }
}
pub struct Record {
    pub raw_package: Option<Arc<Vec<u8>>>,
    pub activity: Option<crate::observation::Operation>,
    pub archive_attempt: Option<String>,
    pub phase: Phase,
    pub job: String,
    pub commitment: String,
    pub length: usize,
    pub offer: Option<Offer>,
    pub input: Option<Arc<MicroInput>>,
    pub details: Option<Value>,
    pub result: Option<Arc<Vec<u8>>>,
    pub result_digest: String,
    pub progress: Option<Progress>,
    pub cancel: Arc<AtomicBool>,
    pub active: bool,
    pub error: Option<&'static str>,
    pub since: Instant,
    pub terminal: Option<Instant>,
}
pub struct Host {
    pub compute: Arc<crate::resources::Computation>,
    pub preparation_controls: Mutex<std::collections::BTreeMap<String, Arc<AtomicBool>>>,
    pub evaluation_controls: Mutex<std::collections::BTreeMap<String, Arc<AtomicBool>>>,
    pub acquisition_controls: Mutex<std::collections::BTreeMap<String, Arc<AtomicBool>>>,
    pub resident: bool,
    pub measurement_persistence_error: AtomicBool,
    pub archive: Option<Arc<crate::archive::Archive>>,
    pub manager: crate::manager::Manager,
    pub batch_upload: Mutex<Option<BatchUpload>>,
    pub batch_error: Mutex<Option<&'static str>>,
    pub state: Mutex<Record>,
    pub instance: String,
    pub exporting: AtomicBool,
    pub inventory_exporting: AtomicBool,
    pub archive_uploading: AtomicBool,
    pub snapshot_sequence: AtomicU64,
    pub started: Instant,
    pub shutting_down: AtomicBool,
    worker: Mutex<Option<JoinHandle<()>>>,
}
pub struct BatchUpload {
    pub batch: String,
    pub length: usize,
    pub sha: String,
    pub offer: Option<Offer>,
    pub cancel: Arc<AtomicBool>,
    pub workers: Option<usize>,
    pub commitment: String,
}
pub type Shared = Arc<Host>;
impl Host {
    pub fn new() -> std::io::Result<Shared> {
        Self::with_archive(None)
    }
    pub fn with_archive(archive: Option<Arc<crate::archive::Archive>>) -> std::io::Result<Shared> {
        Self::with_residency(archive, false)
    }
    pub fn with_residency(
        archive: Option<Arc<crate::archive::Archive>>,
        resident: bool,
    ) -> std::io::Result<Shared> {
        let compute = Arc::new(crate::resources::Computation::default());
        Self::with_computation(archive, resident, compute)
    }
    pub fn with_computation(
        archive: Option<Arc<crate::archive::Archive>>,
        resident: bool,
        compute: Arc<crate::resources::Computation>,
    ) -> std::io::Result<Shared> {
        Ok(Arc::new(Self {
            compute: compute.clone(),
            preparation_controls: Mutex::new(Default::default()),
            evaluation_controls: Mutex::new(Default::default()),
            acquisition_controls: Mutex::new(Default::default()),
            resident,
            measurement_persistence_error: AtomicBool::new(false),
            manager: crate::manager::Manager::with_compute(archive.clone(), compute)?,
            archive,
            batch_upload: Mutex::new(None),
            batch_error: Mutex::new(None),
            state: Mutex::new(Record {
                raw_package: None,
                activity: None,
                archive_attempt: None,
                phase: Phase::Idle,
                job: String::new(),
                commitment: String::new(),
                length: 0,
                offer: None,
                input: None,
                details: None,
                result: None,
                result_digest: String::new(),
                progress: None,
                cancel: Arc::new(AtomicBool::new(false)),
                active: false,
                error: None,
                since: Instant::now(),
                terminal: None,
            }),
            instance: nonce()?,
            exporting: AtomicBool::new(false),
            inventory_exporting: AtomicBool::new(false),
            archive_uploading: AtomicBool::new(false),
            snapshot_sequence: AtomicU64::new(1),
            started: Instant::now(),
            shutting_down: AtomicBool::new(false),
            worker: Mutex::new(None),
        }))
    }
    pub fn snapshot(&self) -> Value {
        let s = self.state.lock().unwrap();
        let elapsed = s
            .terminal
            .unwrap_or_else(Instant::now)
            .duration_since(s.since)
            .as_millis() as u64;
        json!({"protocol":crate::protocol::VERSION,"build":crate::build_info(),"hostContract":3,"engineVersion":"tai-engine-v8","tennisVersion":"tai-tennis-v9","localLeague":s.details,"scientificVersion":"micro-league-v2","instance":self.instance,"pid":std::process::id(),"job":s.job,"state":s.phase.name(),"progress":s.progress,"elapsedMs":elapsed,"resultAvailable":s.result.is_some(),"resultSha256":s.result_digest,"resultBytes":s.result.as_ref().map_or(0,|r|r.len()),"error":s.error,"retainedHistory":0,"preparedInputs":usize::from(s.input.is_some()),"activeWorkers":usize::from(s.active)})
    }
    pub fn reserve(&self, job: &str, length: usize, sha: &str) -> Result<bool, &'static str> {
        self.reserve_inner(job, length, sha, None)
    }
    pub fn reserve_checked(
        &self,
        job: &str,
        length: usize,
        sha: &str,
        expected: (&str, &str, bool),
    ) -> Result<bool, &'static str> {
        self.reserve_inner(job, length, sha, Some(expected))
    }
    fn reserve_inner(
        &self,
        job: &str,
        length: usize,
        sha: &str,
        expected: Option<(&str, &str, bool)>,
    ) -> Result<bool, &'static str> {
        if job.is_empty()
            || job.len() > 64
            || !job.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            || length == 0
            || length > MAX_PACKAGE
            || !crate::package::valid_digest(sha)
        {
            return Err("invalid_prepare");
        }
        let mut s = self.state.lock().unwrap();
        if let Some((instance, previous_job, _)) = expected {
            if instance != self.instance || previous_job != s.job {
                return Err("identity_conflict");
            }
        }
        if self.batch_upload.lock().unwrap().is_some() || self.manager.occupied() {
            return Err("batch_manager_busy");
        }
        if s.job == job {
            if s.commitment != sha || s.length != length {
                return Err("request_conflict");
            }
            return Ok(false);
        }
        if self.shutting_down.load(Ordering::Acquire) {
            return Err("shutting_down");
        }
        if s.phase == Phase::Completed && !expected.is_some_and(|(_, _, replace)| replace) {
            return Err("replacement_confirmation_required");
        }
        if s.active
            || matches!(
                s.phase,
                Phase::Preparing | Phase::Ready | Phase::Running | Phase::StopRequested
            )
            || self.exporting.load(Ordering::Acquire)
        {
            return Err("busy");
        }
        if let Some(archive) = &self.archive {
            archive.check_available()?;
            if let Some((attempt, package, result)) = archive.single(job, sha)? {
                let prepared = crate::package::admit_job(&package)?;
                let value: Value =
                    serde_json::from_slice(&result).map_err(|_| "archive_content")?;
                s.phase = Phase::Completed;
                s.job = job.into();
                s.commitment = sha.into();
                s.length = length;
                s.details = prepared.details;
                s.input = None;
                s.raw_package = Some(Arc::new(package));
                s.archive_attempt = Some(attempt);
                s.result_digest = digest(&result);
                s.result = Some(Arc::new(result));
                s.progress = Some(crate::archive::completed_progress(&value)?);
                s.active = false;
                s.error = None;
                let now = Instant::now();
                s.terminal = Some(now);
                s.since = now;
                return Ok(false);
            }
        }
        let old_input = s.input.take();
        let old_result = s.result.take();
        s.raw_package = None;
        s.archive_attempt = None;
        s.phase = Phase::Preparing;
        s.job = job.into();
        s.commitment = sha.into();
        s.length = length;
        s.offer = None;
        s.cancel = Arc::new(AtomicBool::new(false));
        let activity = self
            .compute
            .activity
            .track(job.into(), "league", "input", s.cancel.clone());
        activity.stage("preparing");
        s.activity = Some(activity);
        s.progress = None;
        s.details = None;
        s.error = None;
        s.result_digest.clear();
        s.since = Instant::now();
        s.terminal = None;
        s.active = true;
        drop(s);
        drop(old_input);
        drop(old_result);
        Ok(true)
    }
    pub fn prepared(&self, result: Result<Arc<MicroInput>, &'static str>) {
        self.prepared_job(result.map(|input| crate::local_input::Prepared {
            input,
            details: None,
        }));
    }
    pub fn prepared_job(&self, result: Result<crate::local_input::Prepared, &'static str>) {
        self.prepared_package(result, None)
    }
    pub fn prepared_package(
        &self,
        result: Result<crate::local_input::Prepared, &'static str>,
        package: Option<Vec<u8>>,
    ) {
        let mut s = self.state.lock().unwrap();
        s.offer = None;
        if s.cancel.load(Ordering::Acquire) {
            drop(result);
            s.phase = Phase::Stopped;
        } else {
            match result {
                Ok(prepared) => {
                    s.raw_package = package.map(Arc::new);
                    s.input = Some(prepared.input);
                    s.details = prepared.details;
                    s.phase = Phase::Ready;
                    if let Some(o) = &s.activity {
                        o.stage("ready");
                    }
                }
                Err(e) => {
                    s.phase = Phase::Failed;
                    s.error = Some(e);
                }
            }
        }
        s.active = false;
        if matches!(s.phase, Phase::Failed | Phase::Stopped) {
            if let Some(o) = &s.activity {
                o.finish(s.error);
            }
            s.terminal = Some(Instant::now());
        }
    }
    pub fn start(self: &Shared, job: &str) -> Result<(), &'static str> {
        let mut handle = self.worker.lock().unwrap();
        let mut s = self.state.lock().unwrap();
        if self.shutting_down.load(Ordering::Acquire) {
            return Err("shutting_down");
        }
        if s.job != job {
            return Err("unknown_job");
        }
        if matches!(s.phase, Phase::Running | Phase::Completed) {
            return Ok(());
        }
        if s.phase != Phase::Ready {
            return Err("invalid_transition");
        }
        if let Some(h) = handle.take() {
            h.join().map_err(|_| "worker_join")?;
        }
        if let Some(archive) = &self.archive {
            let input = s.input.as_ref().unwrap();
            let mut metadata = input.run_metadata();
            tournamentai_micro_league_v2::ScientificVersion::V8.label(&mut metadata);
            if let Some(details) = &s.details {
                metadata["snapshotId"] = details["snapshotId"].clone();
            }
            let accepted = archive.accept_single(
                job,
                s.raw_package.as_ref().ok_or("archive_input_missing")?,
                serde_json::to_vec(&metadata).map_err(|_| "metadata_encoding")?,
            )?;
            if accepted.replay {
                return Err("accepted_attempt_requires_explicit_retry");
            }
            s.archive_attempt = Some(accepted.jobs[0].attempt.clone());
            archive.state(s.archive_attempt.as_ref().unwrap(), "running", None)?;
        }
        let input = s.input.take().unwrap();
        s.progress = Some(Progress {
            completed: 0,
            total: input.config().cycles,
            stage: "Initializing",
            match_point_index: 0,
            totals: Default::default(),
        });
        let cancel = s.cancel.clone();
        if let Some(old) = s.activity.take() {
            old.finish(None);
        }
        let activity = self.compute.activity.track(
            s.archive_attempt.clone().unwrap_or_else(|| s.job.clone()),
            "league",
            "",
            cancel.clone(),
        );
        s.activity = Some(activity.clone());
        s.phase = Phase::Running;
        s.active = true;
        s.since = Instant::now();
        let host = self.clone();
        *handle = Some(
            std::thread::Builder::new()
                .name("tournamentai-science".into())
                .spawn(move || {
                    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        let _lease = host.compute.scientific_for(&cancel, Some(&activity))?;
                        tournamentai_execution_control::scoped(cancel.clone(), || {
                            run(&host, input, &cancel)
                        })
                    }));
                    let outcome = outcome.map(|r| {
                        r.map(|bytes| {
                            let sha = digest(&bytes);
                            (bytes, sha)
                        })
                    });
                    let mut s = host.state.lock().unwrap();
                    // Final publication and cancellation are serialized by this mutex.
                    match outcome {
                        Ok(Ok((bytes, sha))) => {
                            if cancel.load(Ordering::Acquire) {
                                drop(bytes);
                                s.phase = Phase::Stopped;
                            } else {
                                let committed = match (&host.archive, &s.archive_attempt) {
                                    (Some(archive), Some(attempt)) => {
                                        archive.complete(attempt, &bytes)
                                    }
                                    _ => Ok(()),
                                };
                                match committed {
                                    Ok(()) => {
                                        s.result_digest = sha;
                                        s.result = Some(Arc::new(bytes));
                                        s.phase = Phase::Completed;
                                        if let Some(p) = s.progress.as_mut() {
                                            p.stage = "Completed";
                                        }
                                    }
                                    Err(error) => {
                                        s.phase = Phase::Failed;
                                        s.error = Some(error);
                                    }
                                }
                            }
                        }
                        _ if cancel.load(Ordering::Acquire) => {
                            s.phase = Phase::Stopped;
                        }
                        Ok(Err(e)) => {
                            s.phase = Phase::Failed;
                            s.error = Some(e);
                        }
                        _ => {
                            s.phase = Phase::Failed;
                            s.error = Some("worker_panic");
                        }
                    }
                    if let (Some(archive), Some(attempt)) = (&host.archive, &s.archive_attempt) {
                        if s.phase != Phase::Completed {
                            if let Err(error) = archive.state(attempt, s.phase.name(), s.error) {
                                s.error = Some(error);
                            }
                        }
                    }
                    activity.finish(s.error);
                    s.active = false;
                    s.terminal = Some(Instant::now());
                })
                .map_err(|_| {
                    s.active = false;
                    s.phase = Phase::Failed;
                    if let Some(o) = &s.activity {
                        o.finish(Some("worker_spawn"));
                    }
                    s.error = Some("worker_spawn");
                    if let (Some(archive), Some(attempt)) = (&self.archive, &s.archive_attempt) {
                        if let Err(error) = archive.state(attempt, "failed", s.error) {
                            s.error = Some(error);
                        }
                    }
                    s.terminal = Some(Instant::now());
                    "worker_spawn"
                })?,
        );
        Ok(())
    }
    pub fn cancel(&self, job: &str) -> Result<(), &'static str> {
        let mut s = self.state.lock().unwrap();
        if s.job != job {
            return Err("unknown_job");
        }
        match s.phase {
            Phase::Preparing | Phase::Running | Phase::StopRequested => {
                s.cancel.store(true, Ordering::Release);
                s.phase = Phase::StopRequested;
            }
            Phase::Ready => {
                s.cancel.store(true, Ordering::Release);
                s.input = None;
                s.phase = Phase::Stopped;
                if let Some(o) = &s.activity {
                    o.finish(None);
                }
                s.terminal = Some(Instant::now());
            }
            Phase::Stopped => {}
            _ => return Err("invalid_transition"),
        }
        if let (Some(archive), Some(attempt)) = (&self.archive, &s.archive_attempt) {
            archive.state(attempt, s.phase.name(), None)?;
        }
        Ok(())
    }
    pub fn cancel_all(&self) {
        self.manager.stop();
        if let Some(p) = self.batch_upload.lock().unwrap().as_ref() {
            p.cancel.store(true, Ordering::Release);
        }
        let job = self.state.lock().unwrap().job.clone();
        let _ = self.cancel(&job);
    }
    pub fn shutdown_if_idle(
        &self,
        instance: &str,
        job: &str,
        discard_completed: bool,
    ) -> Result<(), &'static str> {
        let s = self.state.lock().unwrap();
        if self
            .archive
            .as_ref()
            .map(|a| a.preparation_busy())
            .transpose()?
            .unwrap_or(false)
        {
            return Err("preparation_busy");
        }
        if self.archive_uploading.load(Ordering::Acquire)
            || self
                .archive
                .as_ref()
                .is_some_and(|a| a.maintenance.load(Ordering::Acquire))
        {
            return Err("archive_maintenance_busy");
        }
        if self.batch_upload.lock().unwrap().is_some() || self.manager.occupied() {
            return Err("batch_manager_busy");
        }
        if instance != self.instance || job != s.job {
            return Err("unknown_job");
        }
        if s.active
            || !(matches!(s.phase, Phase::Idle | Phase::Stopped | Phase::Failed)
                || (s.phase == Phase::Completed && discard_completed))
        {
            return Err("busy");
        }
        self.shutting_down.store(true, Ordering::Release);
        Ok(())
    }
    pub fn active(&self) -> bool {
        self.state.lock().unwrap().active
            || self.manager.active()
            || (!self.preparation_controls.lock().unwrap().is_empty()
                || !self.evaluation_controls.lock().unwrap().is_empty()
                || !self.acquisition_controls.lock().unwrap().is_empty())
    }
    pub fn expired(&self) -> bool {
        if self.resident {
            return false;
        }
        if !self.preparation_controls.lock().unwrap().is_empty()
            || !self.evaluation_controls.lock().unwrap().is_empty()
            || !self.acquisition_controls.lock().unwrap().is_empty()
        {
            return false;
        }
        if self.archive_uploading.load(Ordering::Acquire)
            || self
                .archive
                .as_ref()
                .is_some_and(|a| a.maintenance.load(Ordering::Acquire))
        {
            return false;
        }
        let s = self.state.lock().unwrap();
        if self.batch_upload.lock().unwrap().is_some() || self.manager.occupied() {
            return false;
        }
        // One frozen local Champion is retained in RAM until explicit replacement
        // or process shutdown; window closure must not silently expire it.
        if s.phase == Phase::Completed && s.details.is_some() {
            return false;
        }
        s.terminal
            .is_some_and(|t| t.elapsed() > Duration::from_secs(1800))
            || (matches!(s.phase, Phase::Idle | Phase::Ready)
                && s.since.elapsed() > Duration::from_secs(1800))
    }
    pub fn join(&self) {
        if let Some(h) = self.worker.lock().unwrap().take() {
            let _ = h.join();
        }
    }
    pub fn lifecycle(&self) -> Value {
        json!({"foundationVersion":1,"implementationRevision":"phase5a-1","resident":self.resident,
            "idleExpirySeconds":if self.resident {None}else{Some(1800)},
            "shutdown":"owner request refuses active/queued work and pending claims; recovered paused work is preserved",
            "automaticStartup":false,"killOnCloseJobEscape":false})
    }
    pub fn operational_measurement(&self) -> Value {
        let mut value = crate::resources::measurement(self.started.elapsed().as_millis() as u64);
        value["persistenceError"] =
            json!(self.measurement_persistence_error.load(Ordering::Acquire));
        value["computationalLeases"] = self.compute.snapshot();
        value
    }
    /// State -> pending upload -> manager is the established mutation lock order.
    /// Paused archive attempts are not active work and are not changed here.
    pub fn owner_shutdown(&self, instance: &str) -> Result<(), &'static str> {
        let s = self.state.lock().unwrap();
        let pending = self.batch_upload.lock().unwrap();
        if instance != self.instance {
            return Err("instance_mismatch");
        }
        if self
            .archive
            .as_ref()
            .map(|a| a.preparation_busy())
            .transpose()?
            .unwrap_or(false)
        {
            return Err("preparation_busy");
        }
        if self.archive_uploading.load(Ordering::Acquire)
            || self.exporting.load(Ordering::Acquire)
            || self.inventory_exporting.load(Ordering::Acquire)
            || self
                .archive
                .as_ref()
                .is_some_and(|a| a.maintenance.load(Ordering::Acquire))
        {
            return Err("runtime_transfer_or_maintenance_busy");
        }
        if s.active
            || matches!(
                s.phase,
                Phase::Preparing | Phase::Ready | Phase::Running | Phase::StopRequested
            )
            || pending.is_some()
            || (s.phase == Phase::Completed
                && (self.archive.is_none() || s.archive_attempt.is_none()))
        {
            return Err("runtime_busy");
        }
        self.manager.begin_owner_shutdown()?;
        self.shutting_down.store(true, Ordering::Release);
        Ok(())
    }
}
fn run(host: &Host, input: Arc<MicroInput>, cancel: &AtomicBool) -> Result<Vec<u8>, &'static str> {
    let total = input.config().cycles;
    let mut engine =
        MicroEngine::new_versioned(input, tournamentai_micro_league_v2::ScientificVersion::V8)
            .map_err(|_| "initialization_failed")?;
    let mut last = Instant::now() - Duration::from_secs(1);
    let mut pulse = |p: Progress| {
        if cancel.load(Ordering::Acquire) {
            return Err(MicroError {
                kind: ErrorKind::Interrupted,
                message: "Host cancellation".into(),
            });
        }
        if last.elapsed() >= Duration::from_millis(200) {
            host.state.lock().unwrap().progress = Some(p);
            last = Instant::now();
        }
        Ok(())
    };
    for _ in 0..total {
        if cancel.load(Ordering::Acquire) {
            return Err("cancelled");
        }
        engine
            .cycle_observed(&mut pulse, None)
            .map_err(|_| "scientific_execution_failed")?;
    }
    if cancel.load(Ordering::Acquire) {
        return Err("cancelled");
    }
    let result = engine
        .finish_observed(0., &mut pulse, None)
        .map_err(|_| "scientific_finalization_failed")?;
    if cancel.load(Ordering::Acquire) {
        return Err("cancelled");
    }
    host.state.lock().unwrap().progress = Some(Progress {
        completed: total,
        total,
        stage: "Finalizing",
        match_point_index: 0,
        totals: result.totals,
    });
    let bytes = serde_json::to_vec(&result.to_value()).map_err(|_| "result_encoding")?;
    if bytes.len() > MAX_RESULT {
        return Err("result_limit");
    }
    Ok(bytes)
}
