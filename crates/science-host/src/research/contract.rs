use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const INTERFACE_VERSION: u32 = 1;
pub const MAX_REPLY: usize = 24 * 1024;
pub const MAX_PAGE: usize = 25;
pub const MAX_CHUNK: usize = 8 * 1024;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Access {
    pub workspace_path: String,
    pub operate: bool,
    pub artifacts: bool,
    #[serde(default, skip_serializing_if = "permission_false")]
    pub practice: bool,
    #[serde(default, skip_serializing_if = "permission_false")]
    pub evaluation_results: bool,
    #[serde(default, skip_serializing_if = "permission_false")]
    pub remote_acquisition: bool,
}
fn permission_false(value: &bool) -> bool {
    !*value
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Versions {
    pub micro: String,
    pub engine: String,
    pub tennis: String,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Shape {
    pub code_lines: u64,
    pub constants: u64,
    pub variables: u64,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExperimentSpec {
    pub dataset_version_id: String,
    pub scientific_versions: Versions,
    pub seeds: Vec<String>,
    pub cycles: u64,
    pub shape: Shape,
    pub diversity_passes: u64,
    pub workers: usize,
}
impl ExperimentSpec {
    pub fn config(&self) -> Value {
        json!({"seed":self.seeds.first(),"cycles":self.cycles,"shape":self.shape,"diversityPasses":self.diversity_passes})
    }
    pub fn validate(&self, cpu: usize) -> Result<(), &'static str> {
        if self.scientific_versions.micro != "micro-league-v2"
            || self.scientific_versions.engine != "tai-engine-v8"
            || self.scientific_versions.tennis != "tai-tennis-v9"
        {
            return Err("scientific_version");
        }
        if !crate::package::valid_digest(&self.dataset_version_id)
            || self.seeds.is_empty()
            || self.seeds.len() > crate::manager::MAX_JOBS
        {
            return Err("experiment_schema");
        }
        let mut unique = std::collections::BTreeSet::new();
        for seed in &self.seeds {
            if seed.len() != 32
                || !seed
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                || !unique.insert(seed)
            {
                return Err("experiment_seeds");
            }
        }
        if !crate::application::valid_workers(self.workers, cpu) {
            return Err("worker_limit");
        }
        crate::local_input::validate_config(&self.config())
    }
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Authority {
    pub grant_id: String,
    pub max_attempts: u64,
    pub max_cycle_units: u64,
    pub max_cycles_per_league: u64,
    pub max_leagues_per_experiment: usize,
    pub max_workers: usize,
    pub max_code_lines: u64,
    pub max_constants: u64,
    pub max_variables: u64,
    pub max_diversity_passes: u64,
}
impl Authority {
    pub fn validate(&self) -> Result<(), &'static str> {
        if !operation_id(&self.grant_id)
            || self.max_attempts > 1_000_000
            || self.max_cycle_units > 1_000_000_000_000
            || self.max_cycles_per_league == 0
            || self.max_cycles_per_league > 1_000_000
            || self.max_leagues_per_experiment == 0
            || self.max_leagues_per_experiment > 256
            || self.max_workers == 0
            || self.max_workers > crate::owner_settings::MAX_WORKER_VALUE
            || self.max_code_lines == 0
            || self.max_code_lines > 10_000
            || self.max_constants == 0
            || self.max_constants > 1000
            || self.max_variables == 0
            || self.max_variables > 1000
            || self.max_diversity_passes > 100_000
        {
            return Err("authority_schema");
        }
        Ok(())
    }
    pub fn workload(&self, configs: &[Value], workers: usize) -> Result<u64, &'static str> {
        if workers > self.max_workers {
            return Err("authority_workers");
        }
        if configs.len() > self.max_leagues_per_experiment {
            return Err("authority_leagues");
        }
        let mut cycles = 0;
        for c in configs {
            let n = c["cycles"].as_u64().ok_or("job_config")?;
            if n > self.max_cycles_per_league
                || c["shape"]["codeLines"].as_u64().ok_or("job_config")? > self.max_code_lines
                || c["shape"]["constants"].as_u64().ok_or("job_config")? > self.max_constants
                || c["shape"]["variables"].as_u64().ok_or("job_config")? > self.max_variables
                || c["diversityPasses"].as_u64().ok_or("job_config")? > self.max_diversity_passes
            {
                return Err("authority_workload");
            }
            cycles += n;
        }
        Ok(cycles)
    }
}
pub fn operation_id(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| {
            if [8, 13, 18, 23].contains(&i) {
                b == b'-'
            } else {
                b.is_ascii_digit() || (b'a'..=b'f').contains(&b)
            }
        })
}
#[derive(Clone, Debug)]
pub struct PublicOperation {
    pub id: String,
    pub kind: String,
    pub commitment: String,
}
impl PublicOperation {
    pub fn new(id: &str, kind: &str, args: &Value) -> Result<Self, &'static str> {
        if !operation_id(id) {
            return Err("operation_identity");
        }
        Ok(Self {
            id: id.into(),
            kind: kind.into(),
            commitment: crate::digest(
                serde_json::to_vec(&json!({"kind":kind,"arguments":args}))
                    .map_err(|_| "request_encoding")?
                    .as_slice(),
            ),
        })
    }
    pub fn key(&self) -> String {
        format!("public:{}", self.id)
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Check {
    pub workspace_id: String,
    pub spec: ExperimentSpec,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Submit {
    pub workspace_id: String,
    pub operation_id: String,
    pub spec: ExperimentSpec,
    pub expected_spec_digest: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Control {
    pub workspace_id: String,
    pub operation_id: String,
    pub attempt_id: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Recover {
    pub workspace_id: String,
    pub operation_id: String,
    pub attempt_id: String,
    pub action: String,
    pub workers: usize,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DatasetQuery {
    pub workspace_id: String,
    pub dataset_id: Option<String>,
    pub dataset_version_id: Option<String>,
    pub cursor: Option<String>,
    pub limit: Option<usize>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Filters {
    pub dataset_version_id: Option<String>,
    pub experiment_id: Option<String>,
    pub league_id: Option<String>,
    pub state: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResearchList {
    pub workspace_id: String,
    pub kind: String,
    pub filters: Option<Filters>,
    pub cursor: Option<String>,
    pub limit: Option<usize>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResearchGet {
    pub workspace_id: String,
    pub kind: String,
    pub id: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ArtifactRead {
    pub workspace_id: String,
    pub artifact_id: String,
    pub offset: Option<u64>,
    pub length: Option<usize>,
}
