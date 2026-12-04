//! Bounded host scheduling only. No scientific rules, network access or histories.
use crate::{digest, package::MAX_RESULT};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, VecDeque},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Condvar, Mutex,
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};
use tournamentai_micro_league_v2::{ErrorKind, MicroEngine, MicroError, MicroInput, Progress};

pub const MAX_JOBS: usize = 256;
pub const MAX_BATCHES: usize = 4;
pub const MAGIC: &[u8] = b"TAI-BATCH1\n";
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JobSpec {
    pub id: String,
    pub seed: String,
    pub cycles: u64,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BatchSpec {
    pub batch: String,
    pub jobs: Vec<JobSpec>,
}
pub fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}
/// Envelope: magic, LE u32 metadata length, UTF-8 BatchSpec, existing verified package bytes.
pub fn encode(spec: &BatchSpec, package: &[u8]) -> Vec<u8> {
    let meta = serde_json::to_vec(spec).unwrap();
    [MAGIC, &(meta.len() as u32).to_le_bytes(), &meta, package].concat()
}
pub fn admit(
    bytes: &[u8],
    expected: &str,
) -> Result<(BatchSpec, crate::local_input::Prepared), &'static str> {
    let rest = bytes.strip_prefix(MAGIC).ok_or("batch_schema")?;
    let n = u32::from_le_bytes(rest.get(..4).ok_or("batch_schema")?.try_into().unwrap()) as usize;
    if n > 64 * 1024 {
        return Err("batch_metadata_limit");
    }
    let meta = rest.get(4..4 + n).ok_or("batch_schema")?;
    let spec: BatchSpec = serde_json::from_slice(meta).map_err(|_| "batch_schema")?;
    if spec.batch != expected {
        return Err("batch_identity");
    }
    let prepared = crate::package::admit_job(&rest[4 + n..])?;
    Ok((spec, prepared))
}
pub fn payload(bytes: &[u8]) -> Result<&[u8], &'static str> {
    let rest = bytes.strip_prefix(MAGIC).ok_or("batch_schema")?;
    let n = u32::from_le_bytes(rest.get(..4).ok_or("batch_schema")?.try_into().unwrap()) as usize;
    rest.get(4 + n..).ok_or("batch_schema")
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Queued,
    Running,
    StopRequested,
    Completed,
    Stopped,
    Failed,
}
impl Phase {
    fn name(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::StopRequested => "stop_requested",
            Self::Completed => "completed",
            Self::Stopped => "stopped",
            Self::Failed => "failed",
        }
    }
    fn terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Stopped | Self::Failed)
    }
}
struct Job {
    activity: Option<crate::observation::Operation>,
    archive_attempt: Option<String>,
    archive_league: Option<String>,
    metadata: Arc<Vec<u8>>,
    batch: String,
    config: Value,
    input: Option<Arc<MicroInput>>,
    phase: Phase,
    cancel: Arc<AtomicBool>,
    progress: Option<Progress>,
    result: Option<Arc<Vec<u8>>>,
    sha: String,
    error: Option<&'static str>,
    since: Option<Instant>,
    terminal: Option<Instant>,
}
struct State {
    jobs: BTreeMap<String, Job>,
    batches: BTreeMap<String, Batch>,
    queue: VecDeque<String>,
    limit: usize,
    active: usize,
    peak_active: usize,
    pool_threads: usize,
    pool_spawn_failed: bool,
    stopping: bool,
    requests: BTreeMap<String, String>,
}
struct Batch {
    commitment: String,
    since: Instant,
    terminal: Option<Instant>,
}
struct Inner {
    compute: Arc<crate::resources::Computation>,
    state: Mutex<State>,
    ready: Condvar,
    archive: Option<Arc<crate::archive::Archive>>,
}
pub struct Manager {
    inner: Arc<Inner>,
    threads: Mutex<Vec<JoinHandle<()>>>,
    pub cpu_limit: usize,
}
impl Manager {
    pub fn new() -> std::io::Result<Self> {
        Self::with_archive(None)
    }
    pub fn with_archive(archive: Option<Arc<crate::archive::Archive>>) -> std::io::Result<Self> {
        Self::with_compute(archive, Arc::new(crate::resources::Computation::default()))
    }
    pub fn with_compute(
        archive: Option<Arc<crate::archive::Archive>>,
        compute: Arc<crate::resources::Computation>,
    ) -> std::io::Result<Self> {
        let cpu_limit = crate::resources::supported_capacity();
        let inner = Arc::new(Inner {
            compute,
            state: Mutex::new(State {
                jobs: BTreeMap::new(),
                batches: BTreeMap::new(),
                queue: VecDeque::new(),
                limit: cpu_limit,
                active: 0,
                peak_active: 0,
                pool_threads: 1,
                pool_spawn_failed: false,
                stopping: false,
                requests: BTreeMap::new(),
            }),
            ready: Condvar::new(),
            archive,
        });
        let manager = Self {
            inner,
            threads: Mutex::new(Vec::new()),
            cpu_limit,
        };
        let shared = manager.inner.clone();
        manager.threads.lock().unwrap().push(
            std::thread::Builder::new()
                .name("micro-worker".into())
                .spawn(move || worker(shared))?,
        );
        Ok(manager)
    }
    // Grow only for queued/active demand and current owner capacity. Keep one
    // fallback thread so an OS thread-creation failure cannot strand accepted
    // work. Extra threads retire after a short idle interval.
    fn grow_locked(&self, s: &mut State) {
        let desired = s
            .limit
            .min(self.inner.compute.admission_capacity())
            .min(s.active + s.queue.len());
        let mut threads = self.threads.lock().unwrap();
        threads.retain(|t| !t.is_finished());
        while !s.stopping && s.pool_threads < desired {
            let shared = self.inner.clone();
            match std::thread::Builder::new()
                .name("micro-worker".into())
                .spawn(move || worker(shared))
            {
                Ok(thread) => {
                    s.pool_threads += 1;
                    s.pool_spawn_failed = false;
                    threads.push(thread);
                }
                Err(_) => {
                    s.pool_spawn_failed = true;
                    break;
                }
            }
        }
    }
    pub fn capacity_changed(&self) {
        let mut s = self.inner.state.lock().unwrap();
        reap_archived(&self.inner, &mut s);
        self.grow_locked(&mut s);
        self.inner.ready.notify_all();
    }
    pub fn occupied(&self) -> bool {
        !self.inner.state.lock().unwrap().jobs.is_empty()
    }
    pub fn commitment(&self, batch: &str) -> Option<String> {
        self.inner
            .state
            .lock()
            .unwrap()
            .batches
            .get(batch)
            .map(|b| b.commitment.clone())
    }
    pub fn request(&self, batch: &str) -> Option<(String, bool)> {
        let s = self.inner.state.lock().unwrap();
        s.batches
            .get(batch)
            .map(|b| (b.commitment.clone(), true))
            .or_else(|| s.requests.get(batch).map(|c| (c.clone(), false)))
    }
    pub fn active(&self) -> bool {
        self.inner.state.lock().unwrap().active > 0
    }
    pub fn configure(&self, workers: usize) -> Result<(), &'static str> {
        let mut s = self.inner.state.lock().unwrap();
        if workers == 0 || workers > self.cpu_limit {
            return Err("worker_limit");
        }
        if s.active > 0 || !s.queue.is_empty() || s.stopping {
            return Err("busy");
        }
        s.limit = self.cpu_limit;
        self.inner.ready.notify_all();
        Ok(())
    }
    /// All validation/admission is atomic: a rejected batch queues no jobs.
    pub fn submit(
        &self,
        spec: BatchSpec,
        input: Arc<MicroInput>,
        commitment: &str,
    ) -> Result<(), &'static str> {
        self.submit_inner(spec, input, commitment, (None, None, None), None)
    }
    pub fn submit_prepared(
        &self,
        spec: BatchSpec,
        prepared: crate::local_input::Prepared,
        commitment: &str,
    ) -> Result<(), &'static str> {
        self.submit_prepared_with_workers(spec, prepared, commitment, None)
    }
    pub fn submit_prepared_with_workers(
        &self,
        spec: BatchSpec,
        prepared: crate::local_input::Prepared,
        commitment: &str,
        workers: Option<usize>,
    ) -> Result<(), &'static str> {
        let snapshot = prepared
            .details
            .as_ref()
            .and_then(|d| d["snapshotId"].as_str());
        self.submit_inner(
            spec,
            prepared.input,
            commitment,
            (snapshot, workers, None),
            None,
        )
    }
    pub fn submit_package(
        &self,
        spec: BatchSpec,
        prepared: crate::local_input::Prepared,
        commitment: &str,
        workers: Option<usize>,
        bytes: &[u8],
    ) -> Result<(), &'static str> {
        let snapshot = prepared
            .details
            .as_ref()
            .and_then(|v| v["snapshotId"].as_str());
        self.submit_inner(
            spec,
            prepared.input,
            commitment,
            (snapshot, workers, Some(bytes)),
            None,
        )
    }
    pub fn submit_public(
        &self,
        spec: BatchSpec,
        prepared: crate::local_input::Prepared,
        commitment: &str,
        workers: usize,
        bytes: &[u8],
        op: &crate::research::PublicOperation,
    ) -> Result<(), &'static str> {
        let snapshot = prepared
            .details
            .as_ref()
            .and_then(|v| v["snapshotId"].as_str());
        self.submit_inner(
            spec,
            prepared.input,
            commitment,
            (snapshot, Some(workers), Some(bytes)),
            Some(op),
        )
    }
    fn submit_inner(
        &self,
        spec: BatchSpec,
        input: Arc<MicroInput>,
        commitment: &str,
        options: (Option<&str>, Option<usize>, Option<&[u8]>),
        operation: Option<&crate::research::PublicOperation>,
    ) -> Result<(), &'static str> {
        let (snapshot, workers, package) = options;
        if !valid_id(&spec.batch) || spec.jobs.is_empty() || spec.jobs.len() > MAX_JOBS {
            return Err("batch_schema");
        }
        let mut ids = std::collections::BTreeSet::new();
        let mut seeds = std::collections::BTreeSet::new();
        let mut jobs = Vec::new();
        for j in &spec.jobs {
            if workers.is_some() && !seeds.insert(j.seed.clone()) {
                return Err("duplicate_seed");
            }
            if !valid_id(&j.id) || !ids.insert(j.id.clone()) {
                return Err("duplicate_job");
            }
            let run = Arc::new(
                input
                    .with_run(&j.seed, j.cycles)
                    .map_err(|_| "job_config")?,
            );
            let config = run.configuration().clone();
            let mut setup = run.run_metadata();
            tournamentai_micro_league_v2::ScientificVersion::V8.label(&mut setup);
            if let Some(id) = snapshot {
                setup["snapshotId"] = json!(id);
            }
            let metadata = serde_json::to_vec(&setup).map_err(|_| "metadata_encoding")?;
            if metadata.len() > 256 * 1024 {
                return Err("metadata_limit");
            }
            jobs.push((
                j.id.clone(),
                Job {
                    activity: None,
                    archive_attempt: None,
                    archive_league: None,
                    metadata: Arc::new(metadata),
                    batch: spec.batch.clone(),
                    config,
                    input: Some(run),
                    phase: Phase::Queued,
                    cancel: Arc::new(AtomicBool::new(false)),
                    progress: None,
                    result: None,
                    sha: String::new(),
                    error: None,
                    since: None,
                    terminal: None,
                },
            ));
        }
        let mut s = self.inner.state.lock().unwrap();
        if let (Some(a), Some(op)) = (&self.inner.archive, operation) {
            if a.public_lookup(op)?.is_some() {
                return Ok(());
            }
        }
        if s.stopping {
            return Err("shutting_down");
        }
        if let Some(old) = s.batches.get(&spec.batch) {
            if operation.is_some() {
                return Err("legacy_request_identity_conflict");
            }
            return if old.commitment == commitment {
                Ok(())
            } else {
                Err("request_conflict")
            };
        }
        if let Some(old) = s.requests.get(&spec.batch) {
            return Err(if old == commitment {
                "request_released"
            } else {
                "request_conflict"
            });
        }
        if let Some(workers) = workers {
            if !crate::application::valid_workers(workers, self.cpu_limit) {
                return Err("worker_limit");
            }
            if self.inner.archive.is_none() && s.requests.len() >= crate::application::MAX_REQUESTS
            {
                return Err("request_capacity");
            }
        }
        if s.batches.len() >= MAX_BATCHES || s.jobs.len() + jobs.len() > MAX_JOBS {
            return Err("job_capacity");
        }
        if jobs.iter().any(|(id, _)| s.jobs.contains_key(id)) {
            return Err("duplicate_job");
        }
        if let Some(archive) = &self.inner.archive {
            let setup = jobs
                .iter()
                .map(|(id, j)| (id.clone(), j.metadata.as_ref().clone()))
                .collect::<Vec<_>>();
            let accepted = if let Some(op) = operation {
                archive.accept_batch_public(
                    &spec,
                    package.ok_or("archive_input_missing")?,
                    commitment,
                    workers.unwrap_or(s.limit),
                    &setup,
                    op,
                )
            } else {
                archive.accept_batch(
                    &spec,
                    package.ok_or("archive_input_missing")?,
                    commitment,
                    workers.unwrap_or(s.limit),
                    &setup,
                )
            }?;
            if accepted.replay {
                return Ok(());
            }
            for ((_, job), id) in jobs.iter_mut().zip(accepted.jobs) {
                job.archive_attempt = Some(id.attempt);
                job.archive_league = Some(id.league);
            }
        }
        if let Some(workers) = workers {
            s.limit = if self.inner.archive.is_some() {
                self.cpu_limit
            } else {
                workers
            };
            if self.inner.archive.is_none() {
                s.requests.insert(spec.batch.clone(), commitment.into());
            }
        }
        s.batches.insert(
            spec.batch,
            Batch {
                commitment: commitment.into(),
                since: Instant::now(),
                terminal: None,
            },
        );
        for (id, mut job) in jobs {
            job.activity = Some(self.inner.compute.activity.track(
                job.archive_attempt.clone().unwrap_or_else(|| id.clone()),
                "league",
                "",
                job.cancel.clone(),
            ));
            if let (Some(a), Some(activity), Some(attempt)) =
                (&self.inner.archive, &job.activity, &job.archive_attempt)
            {
                if let Ok(info) = a.activity_brief(attempt) {
                    activity.describe(info);
                }
            }
            s.queue.push_back(id.clone());
            s.jobs.insert(id, job);
        }
        self.grow_locked(&mut s);
        self.inner.ready.notify_all();
        Ok(())
    }
    /// Discovery is capped at 256 IDs; full status is fetched one job at a time.
    pub fn snapshot(&self) -> Value {
        let s = self.inner.state.lock().unwrap();
        self.snapshot_locked(&s)
    }
    fn snapshot_locked(&self, s: &State) -> Value {
        json!({"contract":1,"workers":s.limit,"cpuLimit":self.cpu_limit,"active":s.active,"peakActive":s.peak_active,"poolThreads":s.pool_threads,"poolSpawnFailed":s.pool_spawn_failed,"queued":s.queue.len(),"jobLimit":MAX_JOBS,"batchLimit":MAX_BATCHES,"resultByteLimit":MAX_JOBS*MAX_RESULT,"retainedResults":s.jobs.values().filter(|j|j.result.is_some()).count(),"retainedResultBytes":s.jobs.values().filter_map(|j|j.result.as_ref()).map(|r|r.len()).sum::<usize>(),"jobs":s.jobs.keys().collect::<Vec<_>>(),"batches":s.batches.keys().collect::<Vec<_>>(),"retainedHistory":0})
    }
    pub fn status(&self, id: &str) -> Result<Value, &'static str> {
        let s = self.inner.state.lock().unwrap();
        let j = s.jobs.get(id).ok_or("unknown_job")?;
        Ok(Self::job_status(id, j))
    }
    fn job_status(id: &str, j: &Job) -> Value {
        json!({"job":id,"batch":j.batch,"attemptId":j.archive_attempt,"leagueId":j.archive_league,"state":j.phase.name(),"config":j.config,"progress":j.progress,"elapsedMs":j.since.map_or(0,|t|j.terminal.unwrap_or_else(Instant::now).duration_since(t).as_millis() as u64),"resultAvailable":j.result.is_some(),"resultSha256":j.sha,"resultBytes":j.result.as_ref().map_or(0,|r|r.len()),"error":j.error,"retainedHistory":0})
    }
    pub fn batch_status(&self, id: &str) -> Result<Value, &'static str> {
        let s = self.inner.state.lock().unwrap();
        let b = s.batches.get(id).ok_or("unknown_batch")?;
        Ok(Self::batch_status_locked(&s, id, b))
    }
    fn batch_status_locked(s: &State, id: &str, b: &Batch) -> Value {
        let jobs: Vec<_> = s.jobs.values().filter(|j| j.batch == id).collect();
        let elapsed = b
            .terminal
            .unwrap_or_else(Instant::now)
            .duration_since(b.since)
            .as_millis() as u64;
        json!({"batch":id,"elapsedMs":elapsed,"completedCycles":jobs.iter().map(|j|j.progress.map_or(0,|p|p.completed)).sum::<u64>(),"totalCycles":jobs.iter().map(|j|j.config["cycles"].as_u64().unwrap_or(0)).sum::<u64>(),"retainedJobs":jobs.len(),"terminal":b.terminal.is_some()})
    }
    pub fn inventory(&self) -> Value {
        let s = self.inner.state.lock().unwrap();
        json!({"manager":self.snapshot_locked(&s),
            "jobs":s.jobs.iter().map(|(id,j)|Self::job_status(id,j)).collect::<Vec<_>>(),
            "batches":s.batches.iter().map(|(id,b)|Self::batch_status_locked(&s,id,b)).collect::<Vec<_>>(),
            "applicationRequestRecords":s.requests.len()})
    }
    pub fn result(&self, id: &str) -> Result<(Arc<Vec<u8>>, String), &'static str> {
        let s = self.inner.state.lock().unwrap();
        let j = s.jobs.get(id).ok_or("unknown_job")?;
        Ok((j.result.clone().ok_or("result_unavailable")?, j.sha.clone()))
    }
    pub fn metadata(&self, id: &str) -> Result<(Arc<Vec<u8>>, String), &'static str> {
        let s = self.inner.state.lock().unwrap();
        let j = s.jobs.get(id).ok_or("unknown_job")?;
        Ok((j.metadata.clone(), digest(&j.metadata)))
    }
    pub fn cancel(&self, id: &str) -> Result<(), &'static str> {
        let mut s = self.inner.state.lock().unwrap();
        let j = s.jobs.get_mut(id).ok_or("unknown_job")?;
        cancel_job(j);
        if let (Some(archive), Some(attempt)) = (&self.inner.archive, &j.archive_attempt) {
            if matches!(j.phase, Phase::Stopped | Phase::StopRequested) {
                archive.state(attempt, j.phase.name(), None)?;
            }
        }
        s.queue.retain(|x| x != id);
        update_terminals(&mut s);
        self.inner.ready.notify_all();
        Ok(())
    }
    pub fn cancel_batch(&self, batch: &str) -> Result<(), &'static str> {
        let mut s = self.inner.state.lock().unwrap();
        if !s.batches.contains_key(batch) {
            return Err("unknown_batch");
        }
        for j in s.jobs.values_mut().filter(|j| j.batch == batch) {
            cancel_job(j);
            if let (Some(archive), Some(attempt)) = (&self.inner.archive, &j.archive_attempt) {
                if matches!(j.phase, Phase::Stopped | Phase::StopRequested) {
                    archive.state(attempt, j.phase.name(), None)?;
                }
            }
        }
        let queued: std::collections::BTreeSet<_> = s
            .jobs
            .iter()
            .filter(|(_, j)| j.phase == Phase::Queued)
            .map(|(id, _)| id.clone())
            .collect();
        s.queue.retain(|id| queued.contains(id));
        update_terminals(&mut s);
        self.inner.ready.notify_all();
        Ok(())
    }
    pub fn release(&self, id: &str) -> Result<(), &'static str> {
        let mut s = self.inner.state.lock().unwrap();
        let j = s.jobs.get(id).ok_or("unknown_job")?;
        if !j.phase.terminal() {
            return Err("busy");
        }
        let batch = j.batch.clone();
        s.jobs.remove(id);
        if !s.jobs.values().any(|j| j.batch == batch) {
            s.batches.remove(&batch);
        }
        Ok(())
    }
    pub fn run_archived(
        &self,
        request: &str,
        attempt: &str,
        retry: bool,
    ) -> Result<serde_json::Value, &'static str> {
        self.run_archived_public(request, attempt, retry, None, None)
    }
    pub fn run_archived_public(
        &self,
        request: &str,
        attempt: &str,
        retry: bool,
        workers: Option<usize>,
        operation: Option<&crate::research::PublicOperation>,
    ) -> Result<serde_json::Value, &'static str> {
        let archive = self.inner.archive.as_ref().ok_or("archive_unavailable")?;
        if let Some(op) = operation {
            if let Some(old) = archive.public_lookup(op)? {
                return Ok(old);
            }
        }
        if let Some(mut outcome) = archive.recovery_lookup(request, attempt, retry)? {
            if operation.is_some() {
                return Err("legacy_request_identity_conflict");
            }
            outcome["replayed"] = json!(true);
            return Ok(outcome);
        }
        let mut s = self.inner.state.lock().unwrap();
        if let Some(op) = operation {
            if let Some(old) = archive.public_lookup(op)? {
                return Ok(old);
            }
        }
        let requested = workers.unwrap_or(s.limit);
        if !crate::application::valid_workers(requested, self.cpu_limit) {
            return Err("worker_limit");
        }
        if (s.active > 0 || !s.queue.is_empty()) && requested != s.limit {
            return Err("worker_conflict");
        }
        if s.stopping || s.jobs.len() >= MAX_JOBS || s.batches.len() >= MAX_BATCHES {
            return Err("job_capacity");
        }
        let job = if retry {
            format!("retry-{request}")
        } else {
            archive.attempt(attempt)?["legacyJob"]
                .as_str()
                .ok_or("archive_operation")?
                .to_string()
        };
        if s.jobs.contains_key(&job) {
            return Err("duplicate_job");
        }
        let recovered = archive.activate_public(request, attempt, retry, requested, operation)?;
        let outcome = json!({"attemptId":recovered.attempt,"leagueId":recovered.league,"batch":recovered.batch,"job":recovered.job,"replayed":recovered.replay});
        if recovered.replay {
            return Ok(outcome);
        }
        s.limit = requested;
        let prepared = crate::package::admit_job(&recovered.package)?;
        let metadata: Value =
            serde_json::from_slice(&recovered.metadata).map_err(|_| "archive_content")?;
        let input = prepared
            .input
            .with_run(
                metadata["config"]["seed"].as_str().ok_or("job_config")?,
                metadata["config"]["cycles"].as_u64().ok_or("job_config")?,
            )
            .map_err(|_| "job_config")?;
        if s.jobs.contains_key(&recovered.job) {
            return Err("duplicate_job");
        }
        s.batches.insert(
            recovered.batch.clone(),
            Batch {
                commitment: request.into(),
                since: Instant::now(),
                terminal: None,
            },
        );
        s.queue.push_back(recovered.job.clone());
        s.jobs.insert(
            recovered.job,
            Job {
                activity: None,
                archive_attempt: Some(recovered.attempt),
                archive_league: Some(recovered.league),
                metadata: Arc::new(recovered.metadata),
                batch: recovered.batch,
                config: metadata["config"].clone(),
                input: Some(Arc::new(input)),
                phase: Phase::Queued,
                cancel: Arc::new(AtomicBool::new(false)),
                progress: None,
                result: None,
                sha: String::new(),
                error: None,
                since: None,
                terminal: None,
            },
        );
        if let Some(j) = s
            .jobs
            .values_mut()
            .find(|j| j.archive_attempt.as_deref() == outcome["attemptId"].as_str())
        {
            j.activity = Some(self.inner.compute.activity.track(
                j.archive_attempt.clone().unwrap(),
                "league",
                "",
                j.cancel.clone(),
            ));
            if let (Some(a), Some(activity), Some(attempt)) =
                (&self.inner.archive, &j.activity, &j.archive_attempt)
            {
                if let Ok(info) = a.activity_brief(attempt) {
                    activity.describe(info);
                }
            }
        }
        self.grow_locked(&mut s);
        self.inner.ready.notify_all();
        Ok(outcome)
    }
    pub fn inspect<R>(&self, read: impl FnOnce(Value) -> R) -> R {
        let s = self.inner.state.lock().unwrap();
        read(
            json!({"manager":self.snapshot_locked(&s),"jobs":s.jobs.iter().map(|(id,j)|Self::job_status(id,j)).collect::<Vec<_>>()}),
        )
    }
    pub fn control_attempt(
        &self,
        attempt: &str,
        op: &crate::research::PublicOperation,
        unload: bool,
    ) -> Result<Option<Value>, &'static str> {
        let archive = self.inner.archive.as_ref().ok_or("archive_unavailable")?;
        let mut s = self.inner.state.lock().unwrap();
        if let Some(old) = archive.public_lookup(op)? {
            return Ok(Some(old));
        }
        let Some(id) = s
            .jobs
            .iter()
            .find(|(_, j)| j.archive_attempt.as_deref() == Some(attempt))
            .map(|(id, _)| id.clone())
        else {
            return Ok(None);
        };
        let j = s.jobs.get(&id).unwrap();
        let outcome = if unload {
            if !j.phase.terminal() {
                return Err("attempt_active");
            }
            if j.phase == Phase::Completed {
                archive.result(attempt)?;
            }
            json!({"attemptId":attempt,"unloaded":true,"archivePreserved":true})
        } else {
            json!({"attemptId":attempt,"state":if j.phase.terminal(){j.phase.name()}else if j.phase==Phase::Queued{"stopped"}else{"stop_requested"},"cancellationRequested":!j.phase.terminal()})
        };
        let transition = if unload || j.phase.terminal() {
            None
        } else if j.phase == Phase::Queued {
            Some("stopped")
        } else {
            Some("stop_requested")
        };
        archive.control_commit(op, attempt, transition, &outcome)?;
        if unload {
            let batch = j.batch.clone();
            s.jobs.remove(&id);
            if !s.jobs.values().any(|j| j.batch == batch) {
                s.batches.remove(&batch);
            }
        } else {
            cancel_job(s.jobs.get_mut(&id).unwrap());
            s.queue.retain(|x| x != &id);
            update_terminals(&mut s);
            self.inner.ready.notify_all();
        }
        Ok(Some(outcome))
    }
    pub fn busy(&self) -> bool {
        let s = self.inner.state.lock().unwrap();
        s.active > 0 || !s.queue.is_empty()
    }
    pub fn stop(&self) {
        let mut s = self.inner.state.lock().unwrap();
        s.stopping = true;
        for j in s.jobs.values_mut() {
            cancel_job(j);
            if let (Some(archive), Some(attempt)) = (&self.inner.archive, &j.archive_attempt) {
                if matches!(j.phase, Phase::Stopped | Phase::StopRequested) {
                    let _ = archive.state(attempt, j.phase.name(), None);
                }
            }
        }
        s.queue.clear();
        self.inner.ready.notify_all();
    }
}
impl Drop for Manager {
    fn drop(&mut self) {
        self.stop();
        for t in self.threads.get_mut().unwrap().drain(..) {
            let _ = t.join();
        }
    }
}
fn cancel_job(j: &mut Job) {
    match j.phase {
        Phase::Queued => {
            j.cancel.store(true, Ordering::Release);
            j.input = None;
            j.phase = Phase::Stopped;
            if let Some(o) = &j.activity {
                o.finish(j.error);
            }
            j.terminal = Some(Instant::now());
        }
        Phase::Running | Phase::StopRequested => {
            j.cancel.store(true, Ordering::Release);
            j.phase = Phase::StopRequested;
        }
        _ => {}
    }
}
fn worker(inner: Arc<Inner>) {
    loop {
        let (id, input, cancel, attempt, activity) = {
            let mut s = inner.state.lock().unwrap();
            let idle_since = Instant::now();
            while !s.stopping && (s.active >= s.limit || s.queue.is_empty()) {
                if s.pool_threads == 1 && s.queue.is_empty() {
                    s = inner.ready.wait(s).unwrap();
                    continue;
                }
                let remaining = Duration::from_secs(1).saturating_sub(idle_since.elapsed());
                let (next, _) = inner.ready.wait_timeout(s, remaining).unwrap();
                s = next;
                if idle_since.elapsed() >= Duration::from_secs(1)
                    && (s.queue.is_empty() || s.active >= s.limit)
                    && s.pool_threads > 1
                {
                    s.pool_threads -= 1;
                    return;
                }
            }
            if s.stopping {
                s.pool_threads -= 1;
                return;
            }
            let id = s.queue.pop_front().unwrap();
            let j = s.jobs.get_mut(&id).unwrap();
            j.phase = Phase::Running;
            j.since = Some(Instant::now());
            let input = j.input.take().unwrap();
            let cancel = j.cancel.clone();
            let attempt = j.archive_attempt.clone();
            let j_activity = j.activity.clone();
            s.active += 1;
            s.peak_active = s.peak_active.max(s.active);
            (id, input, cancel, attempt, j_activity)
        };
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _lease = inner.compute.scientific_for(&cancel, activity.as_ref())?;
            if let (Some(archive), Some(attempt)) = (&inner.archive, &attempt) {
                archive.state(attempt, "running", None)?;
            }
            tournamentai_execution_control::scoped(cancel.clone(), || {
                run(&inner, &id, input, &cancel)
            })
            .map(|bytes| {
                let sha = digest(&bytes);
                (bytes, sha)
            })
        }));
        let mut s = inner.state.lock().unwrap();
        let j = s.jobs.get_mut(&id).unwrap();
        if cancel.load(Ordering::Acquire) {
            j.phase = Phase::Stopped;
        } else {
            match outcome {
                Ok(Ok((bytes, sha))) => {
                    let committed = match (&inner.archive, &attempt) {
                        (Some(archive), Some(attempt)) => archive.complete(attempt, &bytes),
                        _ => Ok(()),
                    };
                    match committed {
                        Ok(()) => {
                            j.sha = sha;
                            j.result = Some(Arc::new(bytes));
                            j.phase = Phase::Completed;
                        }
                        Err(error) => {
                            j.error = Some(error);
                            j.phase = Phase::Failed;
                        }
                    }
                }
                Ok(Err(e)) => {
                    j.error = Some(e);
                    j.phase = Phase::Failed;
                }
                Err(_) => {
                    j.error = Some("worker_panic");
                    j.phase = Phase::Failed;
                }
            }
        }
        if let (Some(archive), Some(attempt)) = (&inner.archive, &attempt) {
            if j.phase != Phase::Completed {
                if let Err(error) = archive.state(attempt, j.phase.name(), j.error) {
                    j.error = Some(error);
                }
            }
        }
        if let Some(operation) = &j.activity {
            operation.finish(j.error);
        }
        j.terminal = Some(Instant::now());
        s.active -= 1;
        update_terminals(&mut s);
        reap_archived(&inner, &mut s);
        inner.ready.notify_all();
    }
}
fn update_terminals(s: &mut State) {
    for (id, b) in &mut s.batches {
        if b.terminal.is_none()
            && s.jobs
                .values()
                .filter(|j| &j.batch == id)
                .all(|j| j.phase.terminal())
        {
            b.terminal = Some(Instant::now());
        }
    }
}
fn run(
    inner: &Inner,
    id: &str,
    input: Arc<MicroInput>,
    cancel: &AtomicBool,
) -> Result<Vec<u8>, &'static str> {
    #[cfg(test)]
    match id {
        "unit-fail" => return Err("injected_failure"),
        "unit-panic" => panic!("injected worker panic"),
        _ => {}
    }
    if cancel.load(Ordering::Acquire) {
        return Err("cancelled");
    }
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
            let mut state = inner.state.lock().unwrap();
            let job = state.jobs.get_mut(id).unwrap();
            if let Some(activity) = &job.activity {
                activity.progress(json!({"completed":p.completed,"total":p.total,"stage":p.stage}));
            }
            job.progress = Some(p);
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
    let result = engine
        .finish_observed(0., &mut pulse, None)
        .map_err(|_| "scientific_finalization_failed")?;
    inner
        .state
        .lock()
        .unwrap()
        .jobs
        .get_mut(id)
        .unwrap()
        .progress = Some(Progress {
        completed: total,
        total,
        stage: "Completed",
        match_point_index: 0,
        totals: result.totals,
    });
    let bytes = serde_json::to_vec(&result.to_value()).map_err(|_| "result_encoding")?;
    if bytes.len() > MAX_RESULT {
        return Err("result_limit");
    }
    Ok(bytes)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn eighty_archived_leagues_release_terminal_memory_without_unload() {
        let path =
            std::env::temp_dir().join(format!("TournamentAI-phase8b-{}", crate::nonce().unwrap()));
        let archive = crate::archive::Archive::open(path).unwrap();
        let m = Manager::with_archive(Some(archive.clone())).unwrap();
        let v: Value = serde_json::from_str(include_str!(
            "../../../tests/reference-fixtures/micro-v2-1-cycle.json"
        ))
        .unwrap();
        let bytes = crate::package::encode(v["input"].clone());
        for batch in 0..20 {
            let spec = BatchSpec {
                batch: format!("b-{batch}"),
                jobs: (0..4)
                    .map(|i| JobSpec {
                        id: format!("b-{batch}-{i}"),
                        seed: format!("{i:032x}"),
                        cycles: 1,
                    })
                    .collect(),
            };
            m.submit_package(
                spec,
                crate::package::admit_job(&bytes).unwrap(),
                &crate::digest(&bytes),
                Some(1),
                &bytes,
            )
            .unwrap();
            let deadline = Instant::now() + Duration::from_secs(30);
            loop {
                let s = m.snapshot();
                if s["active"] == 0 && s["queued"] == 0 {
                    break;
                }
                assert!(Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(5));
            }
            let s = m.snapshot();
            assert_eq!(s["retainedResults"], 0);
            assert!(s["jobs"].as_array().unwrap().is_empty());
            assert!(s["batches"].as_array().unwrap().is_empty());
            let all = archive.list(0, None, 100).unwrap();
            for a in all["attempts"].as_array().unwrap() {
                assert_eq!(a["state"], "completed");
                archive.result(a["attemptId"].as_str().unwrap()).unwrap();
            }
            assert_eq!(all["attempts"].as_array().unwrap().len(), (batch + 1) * 4);
        }
        assert_eq!(archive.verify().unwrap()["complete"], true);
    }

    #[test]
    fn surplus_idle_threads_retire_despite_frequent_notifications() {
        let m = Manager::new().unwrap();
        let workers = m.cpu_limit.min(4);
        if workers < 2 {
            return;
        }
        m.configure(workers).unwrap();
        let v: Value = serde_json::from_str(include_str!(
            "../../../tests/reference-fixtures/micro-v2-1-cycle.json"
        ))
        .unwrap();
        let input = Arc::new(MicroInput::from_value(v["input"].clone()).unwrap());
        let seed = input.configuration()["seed"].as_str().unwrap().to_string();
        m.submit(
            BatchSpec {
                batch: "idle".into(),
                jobs: (0..workers)
                    .map(|i| JobSpec {
                        id: format!("idle-{i}"),
                        seed: seed.clone(),
                        cycles: 1,
                    })
                    .collect(),
            },
            input,
            "commit",
        )
        .unwrap();
        assert_eq!(m.snapshot()["poolThreads"], workers);
        let deadline = Instant::now() + Duration::from_secs(20);
        while m.snapshot()["active"] != 0 || m.snapshot()["queued"] != 0 {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        let deadline = Instant::now() + Duration::from_secs(3);
        while m.snapshot()["poolThreads"] != 1 {
            assert!(
                Instant::now() < deadline,
                "idle notifications must not retain surplus threads"
            );
            m.capacity_changed();
            std::thread::sleep(Duration::from_millis(10));
        }
        for i in 0..workers {
            assert_eq!(
                m.status(&format!("idle-{i}")).unwrap()["state"],
                "completed"
            );
        }
    }
    #[test]
    fn terminal_batch_wall_clock_freezes_until_explicit_release() {
        let v: Value = serde_json::from_str(include_str!(
            "../../../tests/reference-fixtures/micro-v2-1-cycle.json"
        ))
        .unwrap();
        let input = Arc::new(MicroInput::from_value(v["input"].clone()).unwrap());
        let seed = input.configuration()["seed"].as_str().unwrap().into();
        let m = Manager::new().unwrap();
        m.submit(
            BatchSpec {
                batch: "clock".into(),
                jobs: vec![JobSpec {
                    id: "clock-0".into(),
                    seed,
                    cycles: 1,
                }],
            },
            input,
            "commit",
        )
        .unwrap();
        let start = Instant::now();
        while m.status("clock-0").unwrap()["state"] != "completed" {
            assert!(start.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(2));
        }
        let before = m.batch_status("clock").unwrap();
        assert_eq!(before["terminal"], true);
        assert_eq!(before["completedCycles"], 1);
        std::thread::sleep(Duration::from_millis(15));
        assert_eq!(before, m.batch_status("clock").unwrap());
        m.release("clock-0").unwrap();
        assert!(m.batch_status("clock").is_err());
    }
    #[test]
    fn failures_and_panics_are_terminal_and_worker_continues() {
        let v: Value = serde_json::from_str(include_str!(
            "../../../tests/reference-fixtures/micro-v2-1-cycle.json"
        ))
        .unwrap();
        let input = Arc::new(MicroInput::from_value(v["input"].clone()).unwrap());
        let m = Manager::new().unwrap();
        m.configure(1).unwrap();
        let spec = BatchSpec {
            batch: "unit".into(),
            jobs: ["unit-fail", "unit-panic", "good"]
                .into_iter()
                .map(|id| JobSpec {
                    id: id.into(),
                    seed: input.configuration()["seed"].as_str().unwrap().into(),
                    cycles: 1,
                })
                .collect(),
        };
        m.submit(spec, input, "commit").unwrap();
        let start = Instant::now();
        while m.status("good").unwrap()["state"] != "completed" {
            assert!(start.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(5));
        }
        for id in ["unit-fail", "unit-panic"] {
            assert_eq!(m.status(id).unwrap()["state"], "failed");
            assert!(m.result(id).is_err());
        }
        assert_eq!(m.status("unit-panic").unwrap()["error"], "worker_panic");
    }
}

fn reap_archived(inner: &Inner, s: &mut State) {
    let Some(a) = &inner.archive else { return };
    let removable = s
        .jobs
        .iter()
        .filter(|(_, j)| j.phase.terminal())
        .filter_map(|(id, j)| {
            let attempt = j.archive_attempt.as_deref()?;
            let saved = a.attempt(attempt).ok()?;
            if saved["state"] != j.phase.name() {
                return None;
            }
            if j.phase == Phase::Completed && a.result(attempt).is_err() {
                return None;
            }
            Some(id.clone())
        })
        .collect::<Vec<_>>();
    for id in removable {
        s.jobs.remove(&id);
    }
    let live = s
        .jobs
        .values()
        .map(|j| j.batch.clone())
        .collect::<std::collections::BTreeSet<_>>();
    s.batches.retain(|id, _| live.contains(id));
}
