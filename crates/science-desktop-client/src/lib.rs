//! Native-only synthetic desktop bridge. No evolution, credentials or HTTP here.
#![cfg(windows)]
pub mod application;
pub mod archive;
pub mod experiments;
pub mod foundations;
pub mod monitor;
pub mod research;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{path::Path, time::Duration};
use tokio::{net::windows::named_pipe::ClientOptions, sync::Mutex};
use tournamentai_gen0_v2::{player_fingerprint, player_from_value, Shape};
use tournamentai_science_host::{
    digest, package,
    protocol::{self, Offer, Request},
    transport,
    windows::{spawn_engine_in_workspace, Endpoint},
};

type Result<T> = std::result::Result<T, String>;
fn err(code: &str) -> String {
    code.into()
}
fn parse_shots(v: &Value) -> Result<u128> {
    if let Some(n) = v.as_u64() {
        return Ok(u128::from(n));
    }
    v.as_str()
        .filter(|s| !s.is_empty() && s.len() <= 39 && s.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| err("Invalid shot count."))
}
fn deserialize_shots<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<u128, D::Error> {
    parse_shots(&Value::deserialize(d)?).map_err(serde::de::Error::custom)
}
fn result_version(
    s: &WireStatus,
    value: &Value,
) -> Result<tournamentai_micro_league_v2::ScientificVersion> {
    use tournamentai_micro_league_v2::ScientificVersion;
    let version = ScientificVersion::from_result(value)
        .map_err(|_| err("Unknown scientific result version."))?;
    if (s.host_contract == 3) != (version == ScientificVersion::V8) {
        return Err(err("Host/result scientific version mismatch."));
    }
    Ok(version)
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Preset {
    FrozenOne,
    FrozenThree,
    FrozenDiverse,
    Endurance,
    LargeRacket,
}
impl Preset {
    pub fn cycles(self) -> u64 {
        match self {
            Self::FrozenOne | Self::LargeRacket => 1,
            Self::FrozenThree | Self::FrozenDiverse => 3,
            Self::Endurance => 10_000,
        }
    }
    fn prefix(self) -> &'static str {
        match self {
            Self::FrozenOne => "one",
            Self::FrozenThree => "three",
            Self::FrozenDiverse => "diverse",
            Self::Endurance => "endurance",
            Self::LargeRacket => "large",
        }
    }
    pub fn fixture(self) -> Value {
        let text = match self {
            Self::FrozenThree => {
                include_str!("../../../tests/reference-fixtures/micro-v2-3-cycles.json")
            }
            Self::FrozenDiverse => {
                include_str!("../../../tests/reference-fixtures/micro-v2-diverse-3-cycles.json")
            }
            _ => include_str!("../../../tests/reference-fixtures/micro-v2-1-cycle.json"),
        };
        serde_json::from_str(text).expect("compiled frozen synthetic fixture")
    }
    pub fn input(self) -> Value {
        let mut input = self.fixture()["input"].clone();
        input["config"]["cycles"] = self.cycles().into();
        if self == Self::LargeRacket {
            input["config"]["shape"]["codeLines"] = 1000.into();
        }
        input
    }
    fn from_job(job: &str) -> Option<Self> {
        [
            Self::FrozenOne,
            Self::FrozenThree,
            Self::FrozenDiverse,
            Self::Endurance,
            Self::LargeRacket,
        ]
        .into_iter()
        .find(|p| {
            job.strip_prefix(&format!("ui-{}-", p.prefix()))
                .is_some_and(valid_id)
        })
    }
}
fn valid_id(s: &str) -> bool {
    s.len() == 32
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Identity {
    pub instance: String,
    pub job: String,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Start {
    pub request_id: String,
    pub preset: Preset,
    pub expected: Option<Identity>,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Totals {
    matches: u64,
    points: u64,
    #[serde(deserialize_with = "deserialize_shots")]
    shots: u128,
    runtime_errors: u64,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Progress {
    completed: u64,
    total: u64,
    stage: String,
    match_point_index: u64,
    totals: Totals,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WireStatus {
    #[serde(default)]
    build: Option<Value>,
    #[serde(default)]
    host_contract: u32,
    #[serde(default)]
    engine_version: Option<String>,
    #[serde(default)]
    tennis_version: Option<String>,
    #[serde(default)]
    local_league: Option<Value>,
    protocol: u32,
    scientific_version: String,
    instance: String,
    pid: u32,
    job: String,
    state: String,
    progress: Option<Progress>,
    elapsed_ms: u64,
    result_available: bool,
    result_sha256: String,
    result_bytes: usize,
    error: Option<String>,
    retained_history: u64,
    prepared_inputs: u64,
    active_workers: u64,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Reply {
    ok: bool,
    status: Option<WireStatus>,
    #[allow(dead_code)] // Historical wire DTO; fixture builds still use bulk uploads.
    upload: Option<Offer>,
    download: Option<Offer>,
    error: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub build: Option<Value>,
    pub host_contract: u32,
    pub local_league: Option<Value>,
    pub preset: Option<Preset>,
    pub identity: Identity,
    pub pid: u32,
    pub state: String,
    pub stage: String,
    pub configured_cycles: u64,
    pub completed_cycles: u64,
    pub elapsed_ms: u64,
    pub matches: String,
    pub points: String,
    pub shots: String,
    pub result_available: bool,
    pub error: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub engine_version: String,
    pub tennis_version: String,
    pub identity: Identity,
    pub champion_identity: String,
    pub champion_fingerprint: String,
    pub provenance_fingerprint: String,
    pub completed_cycles: u64,
    pub matches: String,
    pub points: String,
    pub shots: String,
    pub runtime_errors: String,
    pub set_scores: Vec<SetSummary>,
    pub result_bytes: usize,
    pub verified_frozen_fixture: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetSummary {
    pub games: [u64; 2],
    pub tiebreak: Option<[u64; 2]>,
}
fn checked(v: Value) -> Result<Reply> {
    let r: Reply =
        serde_json::from_value(v).map_err(|_| err("Scientific host sent an invalid response."))?;
    if !r.ok {
        return Err(match r.error.as_deref() {
            Some("busy" | "transfer_busy") => "Scientific host is busy. Refresh and retry.",
            Some("invalid_transition" | "unknown_job" | "request_conflict") => {
                "Scientific state changed. Refresh before retrying."
            }
            Some("result_unavailable") => "Scientific result is not available.",
            _ => "Scientific host rejected the request.",
        }
        .into());
    }
    if let Some(s) = &r.status {
        if let Some(b) = &s.build {
            if b.as_object().is_none_or(|o| o.len() != 4)
                || !matches!(b["profile"].as_str(), Some("debug" | "release"))
                || !matches!(
                    b["optimizationLevel"].as_str(),
                    Some("0" | "1" | "2" | "3" | "s" | "z")
                )
                || !b["debugAssertions"].is_boolean()
                || b["version"].as_str().is_none_or(|v| {
                    v.is_empty()
                        || v.len() > 40
                        || !v
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b".-+".contains(&b))
                })
            {
                return Err(err("Invalid host build diagnostics."));
            }
        }
        let preset = Preset::from_job(&s.job);
        if let Some(l) = &s.local_league {
            let mut config = l["config"].clone();
            if config
                .as_object_mut()
                .is_none_or(|o| o.remove("hopperId").is_none())
                || tournamentai_science_host::local_input::validate_config(&config).is_err()
                || l["snapshotId"]
                    .as_str()
                    .is_none_or(|s| !package::valid_digest(s))
                || l["templateSha256"]
                    .as_str()
                    .is_none_or(|s| !package::valid_digest(s))
                || l["practiceP95Absolute"]
                    .as_f64()
                    .is_none_or(|f| !f.is_finite() || f < 0.)
                || !matches!(s.host_contract, 2 | 3)
                || !s.job.starts_with("local-")
            {
                return Err(err("Invalid local League metadata."));
            }
        }
        if s.protocol != protocol::VERSION
            || (s.host_contract == 3
                && (s.engine_version.as_deref()
                    != Some(tournamentai_micro_league_v2::CURRENT_ENGINE_VERSION)
                    || s.tennis_version.as_deref()
                        != Some(tournamentai_micro_league_v2::CURRENT_TENNIS_VERSION)))
            || s.scientific_version != "micro-league-v2"
            || !package::valid_digest(&s.instance)
            || s.pid == 0
            || s.retained_history != 0
            || s.prepared_inputs > 1
            || s.active_workers > 1
            || s.elapsed_ms > 9_007_199_254_740_991
            || !matches!(
                s.state.as_str(),
                "idle"
                    | "preparing"
                    | "ready"
                    | "running"
                    | "stop_requested"
                    | "stopped"
                    | "completed"
                    | "failed"
            )
            || (s.state != "idle"
                && preset.is_none()
                && !s.job.strip_prefix("local-").is_some_and(valid_id))
            || s.error.as_ref().is_some_and(|e| {
                e.len() > 80 || !e.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
            })
        {
            return Err(err(
                "Scientific host protocol mismatch. No run was started.",
            ));
        }
        if s.result_available != (s.state == "completed")
            || s.result_available
                && (!package::valid_digest(&s.result_sha256)
                    || s.result_bytes == 0
                    || s.result_bytes > package::MAX_RESULT)
        {
            return Err(err("Invalid scientific result metadata."));
        }
        if let Some(p) = &s.progress {
            if p.total
                != preset.map_or_else(
                    || {
                        s.local_league
                            .as_ref()
                            .and_then(|l| l["config"]["cycles"].as_u64())
                            .unwrap_or(0)
                    },
                    Preset::cycles,
                )
                || p.completed > p.total
                || s.state == "completed" && (p.completed != p.total || p.stage != "Completed")
                || p.match_point_index > 1_000_000
                || !matches!(
                    p.stage.as_str(),
                    "Initializing" | "Practice" | "Championship" | "Finalizing" | "Completed"
                )
            {
                return Err(err("Invalid scientific progress."));
            }
        }
    }
    Ok(r)
}
fn dto(s: &WireStatus) -> Snapshot {
    Snapshot {
        build: s.build.clone(),
        host_contract: s.host_contract,
        local_league: s.local_league.clone(),
        preset: Preset::from_job(&s.job),
        identity: Identity {
            instance: s.instance.clone(),
            job: s.job.clone(),
        },
        pid: s.pid,
        state: s.state.clone(),
        stage: s
            .progress
            .as_ref()
            .map_or_else(|| s.state.clone(), |p| p.stage.clone()),
        configured_cycles: Preset::from_job(&s.job).map_or_else(
            || {
                s.local_league
                    .as_ref()
                    .and_then(|l| l["config"]["cycles"].as_u64())
                    .unwrap_or(0)
            },
            Preset::cycles,
        ),
        completed_cycles: s.progress.as_ref().map_or(0, |p| p.completed),
        elapsed_ms: s.elapsed_ms,
        matches: s
            .progress
            .as_ref()
            .map_or(0, |p| p.totals.matches)
            .to_string(),
        points: s
            .progress
            .as_ref()
            .map_or(0, |p| p.totals.points)
            .to_string(),
        shots: s
            .progress
            .as_ref()
            .map_or(0, |p| p.totals.shots)
            .to_string(),
        result_available: s.result_available,
        error: s.error.clone(),
    }
}
fn check_profile(s: &WireStatus, profile: &str) -> Result<()> {
    let good = s.build.as_ref().is_some_and(|b| {
        b["profile"] == profile && (profile != "release" || b["optimizationLevel"] != "0")
    });
    if good {
        Ok(())
    } else {
        Err(err("Connected host has a different or unknown build profile. No League was started. Use the explicit idle-host restart controls; retained Champions require acknowledgement."))
    }
}
pub struct Client {
    workspace: Option<std::path::PathBuf>,
    endpoint: Endpoint,
    instance_name: String,
    actions: Mutex<()>,
    results: Mutex<Option<Summary>>,
}
impl Client {
    pub fn desktop() -> Result<Self> {
        let id = match std::env::var("TOURNAMENTAI_SCIENCE_TEST_INSTANCE") {
            Ok(s) if s.starts_with("desktop-test-") => s,
            Ok(_) => return Err(err("Invalid scientific test namespace.")),
            Err(_) => "desktop-synthetic-v1".into(),
        };
        match std::env::var_os("TOURNAMENTAI_RESEARCH_WORKSPACE") {
            Some(path) => Self::with_workspace(&id, std::path::PathBuf::from(path)),
            None => Self::new(&id),
        }
    }
    pub fn new(id: &str) -> Result<Self> {
        Ok(Self {
            workspace: None,
            endpoint: Endpoint::test_instance(id)
                .map_err(|_| err("Invalid scientific namespace."))?,
            instance_name: id.into(),
            actions: Mutex::new(()),
            results: Mutex::new(None),
        })
    }
    pub fn with_workspace(id: &str, workspace: std::path::PathBuf) -> Result<Self> {
        if !workspace.is_absolute()
            || workspace
                .components()
                .any(|p| matches!(p, std::path::Component::ParentDir))
        {
            return Err(err("Workspace requires an absolute local path."));
        }
        let mut client = Self::new(id)?;
        client.workspace = Some(workspace);
        Ok(client)
    }
    pub(crate) async fn check_workspace(&self) -> Result<()> {
        if let Some(expected) = &self.workspace {
            let response = transport::request(&self.endpoint, &Request::ArchiveStatus)
                .await
                .map_err(|_| err("Connected runtime has no durable workspace interface."))?;
            let actual = response["workspace"]["path"]
                .as_str()
                .ok_or("Connected workspace unavailable.")?;
            let normalize = |p: &Path| {
                p.components()
                    .collect::<std::path::PathBuf>()
                    .to_string_lossy()
                    .to_lowercase()
            };
            if normalize(Path::new(actual)) != normalize(expected) {
                return Err(err("Another workspace owns this runtime endpoint. Close it explicitly before selecting another workspace."));
            }
        }
        Ok(())
    }
    async fn call(&self, r: Request) -> Result<Reply> {
        checked(
            transport::request(&self.endpoint, &r).await.map_err(|_| {
                err("Scientific host connection failed. Reconnection will be retried.")
            })?,
        )
    }
    async fn wire_status(&self) -> Result<Option<WireStatus>> {
        let operation = async {
            let mut p = match ClientOptions::new().open(self.endpoint.pipe_name()) {
                Ok(p) => p,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
                Err(e) if e.raw_os_error() == Some(231) => {
                    return self
                        .call(Request::Status)
                        .await?
                        .status
                        .ok_or_else(|| err("Missing scientific status."))
                        .map(Some)
                }
                Err(_) => return Err(err("Scientific connection unavailable.")),
            };
            protocol::write(&mut p, &Request::Status)
                .await
                .map_err(|_| err("Scientific request failed."))?;
            let v = protocol::read(&mut p)
                .await
                .map_err(|_| err("Scientific host sent malformed or interrupted data."))?;
            checked(v)?
                .status
                .ok_or_else(|| err("Missing scientific status."))
                .map(Some)
        };
        tokio::time::timeout(Duration::from_secs(5), operation)
            .await
            .map_err(|_| err("Scientific host did not respond. Progress is stale."))?
    }
    pub async fn status(&self) -> Result<Option<Snapshot>> {
        let status = self.wire_status().await?;
        if status.is_some() {
            self.check_workspace().await?;
        }
        Ok(status.as_ref().map(dto))
    }
    fn check_offer(&self, o: &Offer, cap: usize) -> Result<()> {
        let suffix = o
            .pipe
            .strip_prefix(&format!("{}.Bulk.", self.endpoint.pipe_name()));
        if suffix.is_none_or(|s| !package::valid_digest(s))
            || !package::valid_digest(&o.token)
            || !package::valid_digest(&o.sha256)
            || o.length == 0
            || o.length > cap
        {
            return Err(err("Invalid native bulk offer."));
        }
        Ok(())
    }
    async fn ensure(&self, path: &Path) -> Result<WireStatus> {
        if let Some(s) = self.wire_status().await? {
            self.check_workspace().await?;
            return Ok(s);
        }
        if let Some(root) = self.workspace.as_ref() {
            tournamentai_science_host::archive::validate_workspace_layout(root).map_err(err)?;
        }
        if !path.is_file() {
            return Err(err(
                "Scientific host executable is missing. Run npm run tauri dev to rebuild it.",
            ));
        }
        let child =
            spawn_engine_in_workspace(path, Some(&self.instance_name), self.workspace.as_deref())
                .map_err(|_| err("Could not launch the scientific host."))?;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
        while tokio::time::Instant::now() < deadline {
            if let Some(receipt) = child
                .startup_diagnostic()
                .map_err(|_| err("startup_receipt_invalid"))?
            {
                if receipt["ready"] == false {
                    return Err(err(&format!("startup_{}: Check workspace ownership, migration and storage; no unrelated process was changed.",receipt["code"].as_str().unwrap_or("initialization_failed"))));
                }
            }
            if child
                .exited()
                .map_err(|_| err("startup_process_observation_failed"))?
            {
                return Err(err(&format!("startup_process_exited_{}: Runtime ended before readiness; inspect workspace ownership and migration.",child.exit_code().unwrap_or(u32::MAX))));
            }
            if let Ok(Ok(Some(s))) =
                tokio::time::timeout(Duration::from_millis(250), self.wire_status()).await
            {
                self.check_workspace().await?;
                return Ok(s);
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        if !child.exited().unwrap_or(true) {
            let _ = child.terminate();
        }
        Err(err(
            "Scientific host startup failed. Only this launch was cleaned up.",
        ))
    }
    #[cfg(feature = "verification-fixtures")]
    pub async fn start(&self, path: &Path, args: Start) -> Result<Snapshot> {
        self.start_internal(path, args, None).await
    }
    #[cfg(feature = "verification-fixtures")]
    pub async fn start_profile(&self, path: &Path, args: Start, profile: &str) -> Result<Snapshot> {
        self.start_internal(path, args, Some(profile)).await
    }
    #[cfg(feature = "verification-fixtures")]
    async fn start_internal(
        &self,
        path: &Path,
        args: Start,
        profile: Option<&str>,
    ) -> Result<Snapshot> {
        if !valid_id(&args.request_id) {
            return Err(err("Invalid scientific request ID."));
        }
        let job = format!("ui-{}-{}", args.preset.prefix(), args.request_id);
        self.start_bytes(
            path,
            job,
            args.expected,
            package::encode(args.preset.input()),
            false,
            profile,
        )
        .await
    }
    #[cfg(feature = "verification-fixtures")]
    pub async fn start_local(
        &self,
        path: &Path,
        request_id: &str,
        expected: Option<Identity>,
        bytes: Vec<u8>,
    ) -> Result<Snapshot> {
        self.start_local_internal(path, request_id, expected, bytes, None)
            .await
    }
    #[cfg(feature = "verification-fixtures")]
    pub async fn start_local_profile(
        &self,
        path: &Path,
        request_id: &str,
        expected: Option<Identity>,
        bytes: Vec<u8>,
        profile: &str,
    ) -> Result<Snapshot> {
        self.start_local_internal(path, request_id, expected, bytes, Some(profile))
            .await
    }
    #[cfg(feature = "verification-fixtures")]
    async fn start_local_internal(
        &self,
        path: &Path,
        request_id: &str,
        expected: Option<Identity>,
        bytes: Vec<u8>,
        profile: Option<&str>,
    ) -> Result<Snapshot> {
        if !valid_id(request_id) {
            return Err(err("Invalid local League request ID."));
        }
        // Repeat the host's offline admission before opening any transport.
        tournamentai_science_host::local_input::admit(&bytes)
            .map_err(|_| err("Local snapshots or League configuration failed verification."))?;
        self.start_bytes(
            path,
            format!("local-{request_id}"),
            expected,
            bytes,
            true,
            profile,
        )
        .await
    }
    #[cfg(feature = "verification-fixtures")]
    async fn start_bytes(
        &self,
        path: &Path,
        job: String,
        expected: Option<Identity>,
        bytes: Vec<u8>,
        local: bool,
        profile: Option<&str>,
    ) -> Result<Snapshot> {
        let _guard = self.actions.lock().await;
        let s = self.ensure(path).await?;
        if !local && s.local_league.is_some() && s.state == "completed" {
            return Err(err("A frozen local Champion is retained. Use the Local Micro League controls to explicitly replace it."));
        }
        if s.host_contract != 3 || !application::durable(&s) {
            return Err(err("An older host is open. Stop its test, then use Restart idle host before running a local League."));
        }
        if let Some(profile) = profile {
            check_profile(&s, profile)?;
        }
        if s.job != job && s.state != "idle" && expected.as_ref() != Some(&dto(&s).identity)
            || expected
                .as_ref()
                .is_some_and(|id| id.instance != s.instance)
        {
            return Err(err(
                "Scientific state changed. Refresh before starting another run.",
            ));
        }
        let r = self
            .call(Request::PrepareChecked {
                instance: s.instance.clone(),
                expected_job: s.job.clone(),
                replace_completed: expected.as_ref() == Some(&dto(&s).identity),
                job: job.clone(),
                length: bytes.len(),
                sha256: digest(&bytes),
            })
            .await?;
        if let Some(o) = r.upload {
            self.check_offer(&o, package::MAX_PACKAGE)?;
            let reply = transport::upload(&o, &bytes).await.map_err(|_| {
                err("Input upload was interrupted. Refresh; use a new request after failure.")
            })?;
            let r = checked(reply)?;
            if r.status.as_ref().is_none_or(|s| s.state != "ready") {
                return Err(err("Scientific preparation was not ready."));
            }
        }
        let deadline = tokio::time::Instant::now() + Duration::from_secs(12);
        loop {
            let current = self
                .wire_status()
                .await?
                .ok_or("Host exited during admission.")?;
            if current.instance != s.instance || current.job != job {
                return Err(err("Scientific identity changed during admission."));
            }
            match current.state.as_str() {
                "ready" => break,
                "running" | "stop_requested" | "completed" => return Ok(dto(&current)),
                "preparing" if tokio::time::Instant::now() < deadline => {
                    tokio::time::sleep(Duration::from_millis(25)).await
                }
                _ => {
                    return Err(err(
                        "Scientific admission did not complete. Reconnect before retrying.",
                    ))
                }
            }
        }
        *self.results.lock().await = None;
        self.call(Request::StartChecked {
            instance: s.instance,
            job,
        })
        .await?
        .status
        .as_ref()
        .map(dto)
        .ok_or_else(|| err("Missing scientific status."))
    }
    /// Explicit idle-only protocol upgrade. Never terminates a discovered process.
    pub async fn restart_idle(&self, expected: Identity, discard_completed: bool) -> Result<()> {
        let _guard = self.actions.lock().await;
        let s = self
            .wire_status()
            .await?
            .ok_or_else(|| err("Host is already closed."))?;
        if dto(&s).identity != expected
            || !(matches!(s.state.as_str(), "idle" | "stopped" | "failed")
                || (s.state == "completed" && discard_completed))
        {
            return Err(err("Only an idle, stopped, or failed host can be restarted. Completed Champions must remain available."));
        }
        let original = tournamentai_science_host::windows::ObservedProcess::pin(s.pid)
            .map_err(|_| err("original_process_identity_unavailable; refresh before handoff"))?;
        let confirmed = self
            .wire_status()
            .await?
            .ok_or_else(|| err("original_process_identity_changed"))?;
        if confirmed.pid != s.pid || confirmed.instance != s.instance {
            return Err(err("original_process_identity_changed"));
        }
        let request = if s.build.is_some() {
            Request::ShutdownIfIdle {
                instance: expected.instance,
                job: expected.job,
                discard_completed,
            }
        } else {
            Request::Shutdown
        };
        self.call(request).await?;
        original.wait().await.map_err(|_| {
            err("original_process_termination_unconfirmed; no replacement was launched")
        })?;
        Ok(())
    }
    #[cfg(feature = "verification-fixtures")]
    pub async fn restart_profile(
        &self,
        expected: Identity,
        discard_completed: bool,
        path: &Path,
        profile: &str,
    ) -> Result<Snapshot> {
        let instance = expected.instance.clone();
        self.restart_idle(expected, discard_completed).await?;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
        loop {
            match self.wire_status().await {
                Ok(None) => break,
                Ok(Some(s)) if s.instance != instance => {
                    return Err(err("Another host appeared. Refresh before restarting."))
                }
                _ => {}
            }
            if tokio::time::Instant::now() >= deadline {
                return Err(err(
                    "Host shutdown was not confirmed. No replacement was launched.",
                ));
            }
            // Legacy servers check shutdown on a 50 ms idle timer. Do not keep
            // resetting it with faster reconnect probes.
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let _guard = self.actions.lock().await;
        let s = self.ensure(path).await?;
        check_profile(&s, profile)?;
        Ok(dto(&s))
    }
    pub async fn stop(&self, id: Identity) -> Result<Snapshot> {
        let _guard = self.actions.lock().await;
        let s = self
            .wire_status()
            .await?
            .ok_or_else(|| err("Scientific host is no longer running. Inspect archived history after an explicit runtime launch."))?;
        if dto(&s).identity != id {
            return Err(err("Scientific state changed; Stop was not sent."));
        }
        if matches!(s.state.as_str(), "completed" | "stopped" | "failed") {
            return Ok(dto(&s));
        }
        let request = if application::supported(&s) {
            Request::CancelChecked {
                instance: id.instance,
                job: id.job,
            }
        } else {
            Request::Cancel { job: id.job }
        };
        self.call(request)
            .await?
            .status
            .as_ref()
            .map(dto)
            .ok_or_else(|| err("Missing cancellation acknowledgement."))
    }
    pub async fn result(&self, id: Identity) -> Result<Summary> {
        let mut cached = self.results.lock().await;
        let s = self
            .wire_status()
            .await?
            .ok_or_else(|| err("Scientific host exited; inspect archived results after an explicit runtime launch."))?;
        if dto(&s).identity != id || !s.result_available {
            return Err(err("Scientific result is unavailable or changed."));
        }
        if let Some(s) = cached.as_ref().filter(|s| s.identity == id) {
            return Ok(s.clone());
        }
        let o = self
            .call(Request::Result {
                job: id.job.clone(),
            })
            .await?
            .download
            .ok_or_else(|| err("Missing result bulk offer."))?;
        self.check_offer(&o, package::MAX_RESULT)?;
        if o.length != s.result_bytes || o.sha256 != s.result_sha256 {
            return Err(err("Scientific result commitment changed."));
        }
        let bytes = transport::download(&o)
            .await
            .map_err(|_| err("Scientific result transfer failed verification. Retry retrieval."))?;
        let v: Value =
            serde_json::from_slice(&bytes).map_err(|_| err("Invalid scientific result JSON."))?;
        let preset = Preset::from_job(&id.job);
        let input = if let Some(p) = preset {
            p.input()
        } else {
            let details = s
                .local_league
                .as_ref()
                .ok_or_else(|| err("Missing local League admission metadata."))?;
            if v["config"] != details["config"] {
                return Err(err("Local League configuration mismatch."));
            }
            let template = tournamentai_science_host::local_input::template(
                &v["config"],
                &v["source"],
                details["practiceP95Absolute"]
                    .as_f64()
                    .ok_or_else(|| err("Invalid Practice statistic."))?,
            )
            .map_err(|_| err("Invalid local initialization."))?;
            if digest(tournamentai_micro_league_v2::canonical(&template).as_bytes())
                != details["templateSha256"]
            {
                return Err(err("Local input commitment mismatch."));
            }
            template
        };
        let cycles = input["config"]["cycles"]
            .as_u64()
            .ok_or_else(|| err("Invalid configured cycles."))?;
        let shape = &input["config"]["shape"];
        let player = player_from_value(
            &v["champion"],
            Shape {
                code_lines: shape["codeLines"].as_u64().unwrap() as usize,
                constants: shape["constants"].as_u64().unwrap() as usize,
                variables: shape["variables"].as_u64().unwrap() as usize,
            },
        )
        .map_err(|_| err("Invalid Champion structure."))?;
        let champion = v["championIdentity"]
            .as_str()
            .filter(|s| s.len() < 64 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'/'))
            .ok_or_else(|| err("Invalid Champion identity."))?;
        let fingerprint = v["championFingerprint"]
            .as_str()
            .filter(|s| package::valid_digest(s))
            .ok_or_else(|| err("Invalid Champion fingerprint."))?;
        let provenance = v["provenanceFingerprint"]
            .as_str()
            .filter(|s| package::valid_digest(s))
            .ok_or_else(|| err("Invalid provenance fingerprint."))?;
        let frozen = matches!(
            preset,
            Some(Preset::FrozenOne | Preset::FrozenThree | Preset::FrozenDiverse)
        );
        let version = result_version(&s, &v)?;
        let expected_provenance = serde_json::json!({"version":tournamentai_micro_league_v2::MICRO_VERSION,"engine":version.engine(),"tennis":version.tennis(),"config":input["config"],"birth":input["birth"],"source":input["source"],"championFingerprint":fingerprint});
        // New version tags/provenance must differ; frozen scientific fields must not.
        let mut frozen_value = v.clone();
        frozen_value
            .as_object_mut()
            .unwrap()
            .remove("engineVersion");
        frozen_value
            .as_object_mut()
            .unwrap()
            .remove("tennisVersion");
        let mut legacy_provenance = expected_provenance.clone();
        legacy_provenance["engine"] =
            serde_json::json!(tournamentai_micro_league_v2::ENGINE_VERSION);
        legacy_provenance["tennis"] =
            serde_json::json!(tournamentai_micro_league_v2::TENNIS_VERSION);
        frozen_value["provenanceFingerprint"] = serde_json::json!(digest(
            tournamentai_micro_league_v2::canonical(&legacy_provenance).as_bytes()
        ));
        let set_scores: Vec<SetSummary> =
            serde_json::from_value(v["championship"]["setScores"].clone())
                .map_err(|_| err("Invalid Championship score summary."))?;
        if !(2..=3).contains(&set_scores.len())
            || set_scores.iter().any(|s| {
                s.games.iter().any(|n| *n > 7)
                    || s.tiebreak.is_some_and(|t| t.iter().any(|n| *n > 34))
            })
        {
            return Err(err("Invalid Championship score summary."));
        }
        let valid_identity = champion == "original/0"
            || champion == "original/1"
            || champion
                .strip_prefix("child/")
                .and_then(|s| s.strip_suffix("/0"))
                .and_then(|s| s.parse::<u64>().ok())
                .is_some_and(|n| n > 0 && n <= cycles);
        if v["version"] != "micro-league-v2"
            || v["config"] != input["config"]
            || v["source"] != input["source"]
            || v["completed"] != cycles
            || player_fingerprint(&player) != fingerprint
            || !valid_identity
            || digest(tournamentai_micro_league_v2::canonical(&expected_provenance).as_bytes())
                != provenance
            || frozen
                && digest(tournamentai_micro_league_v2::canonical(&frozen_value).as_bytes())
                    != preset.unwrap().fixture()["resultFingerprint"]
        {
            return Err(err(
                "Scientific result did not match its synthetic contract.",
            ));
        }
        let totals = s
            .progress
            .as_ref()
            .ok_or_else(|| err("Missing completed totals."))?;
        for (key, n) in [
            ("matches", totals.totals.matches),
            ("points", totals.totals.points),
            ("runtimeErrors", totals.totals.runtime_errors),
        ] {
            if v[key].as_u64() != Some(n) {
                return Err(err("Scientific result totals mismatch."));
            }
        }
        if parse_shots(&v["shots"])? != totals.totals.shots {
            return Err(err("Scientific shot totals mismatch."));
        }
        let summary = Summary {
            engine_version: version.engine().into(),
            tennis_version: version.tennis().into(),
            identity: id,
            champion_identity: champion.into(),
            champion_fingerprint: fingerprint.into(),
            provenance_fingerprint: provenance.into(),
            completed_cycles: cycles,
            matches: v["matches"].to_string(),
            points: v["points"].to_string(),
            shots: parse_shots(&v["shots"])?.to_string(),
            runtime_errors: v["runtimeErrors"].to_string(),
            set_scores,
            result_bytes: bytes.len(),
            verified_frozen_fixture: frozen,
        };
        *cached = Some(summary.clone());
        Ok(summary)
    }
}

fn monitor_process(pid: u32) -> Result<tournamentai_science_host::windows::ObservedProcess> {
    tournamentai_science_host::windows::ObservedProcess::pin(pid)
        .map_err(|_| err("Original runtime identity unavailable."))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wide_shot_counts_preserve_exact_decimal_values() {
        assert_eq!(parse_shots(&serde_json::json!(42)).unwrap(), 42);
        assert_eq!(
            parse_shots(&serde_json::json!("18446744073709551616")).unwrap(),
            u128::from(u64::MAX) + 1
        );
        for bad in [
            serde_json::json!(-1),
            serde_json::json!("1e30"),
            serde_json::json!(""),
            serde_json::json!("9".repeat(40)),
        ] {
            assert!(parse_shots(&bad).is_err());
        }
    }
    #[test]
    fn offers_cannot_redirect_native_io_and_bad_messages_are_rejected() {
        let c = Client::new("desktop-test-validation").unwrap();
        let o = Offer {
            pipe: r"\\.\pipe\other".into(),
            token: "a".repeat(64),
            length: 100,
            sha256: "b".repeat(64),
        };
        assert!(c.check_offer(&o, 1000).is_err());
        assert!(checked(serde_json::json!({"ok":true,"status":{"pid":1}})).is_err());
        assert!(
            checked(serde_json::json!({"ok":false,"error":"secret: file://private"}))
                .unwrap_err()
                .contains("rejected")
        );
    }
}
