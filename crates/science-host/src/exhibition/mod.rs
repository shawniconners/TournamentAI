//! Runtime-owned Exhibition protocol. Scoring lives in the separate pure crate.
#[cfg(windows)]
mod runtime;
pub mod worker;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
pub use tournamentai_exhibition_v1::{
    BASELINE_VERSION, COMPARISON_VERSION, METRIC_VERSION, VERSION,
};
pub const RESULT_LIMIT: u64 = 1024 * 1024;
pub const DEFINITION_LIMIT: u64 = 1024 * 1024;
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct ExecutionLimits {
    pub max_candidates: u64,
    pub max_balls: u64,
    #[serde(rename = "memoryMiB")]
    pub memory_mib: u64,
    pub max_pending: u64,
    pub max_stage_bytes: u64,
    pub max_input_bytes: u64,
    pub physical_headroom_bytes: u64,
}
impl Default for ExecutionLimits {
    fn default() -> Self {
        Self {
            max_candidates: 16,
            max_balls: 25000,
            memory_mib: 1024,
            max_pending: 4,
            max_stage_bytes: 20 * 1024 * 1024,
            max_input_bytes: 64 * 1024 * 1024,
            physical_headroom_bytes: 256 * 1024 * 1024,
        }
    }
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Candidate {
    pub kind: String,
    pub champion_id: String,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Spec {
    pub evaluation_version: String,
    pub hopper_id: String,
    pub candidates: Vec<Candidate>,
    pub research_use: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Check {
    pub workspace_id: String,
    pub spec: Spec,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Submit {
    pub workspace_id: String,
    pub operation_id: String,
    pub decision_id: Option<String>,
    pub spec: Spec,
    pub expected_check_digest: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Inspect {
    pub workspace_id: String,
    pub view: String,
    pub id: Option<String>,
    pub cursor: Option<String>,
    pub limit: Option<usize>,
    pub offset: Option<usize>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Control {
    pub workspace_id: String,
    pub operation_id: String,
    pub decision_id: Option<String>,
    pub attempt_id: String,
    pub action: String,
}
#[derive(Clone)]
pub struct Job {
    pub id: String,
    pub evaluation_id: String,
    pub limits: ExecutionLimits,
    pub implementation: String,
}
pub fn guide() -> Value {
    json!({"version":VERSION,"inspectIds":{"attempt/result":"evaluation attemptId","definition":"evaluationId"},"scientificUse":"first-use requires locally unexposed origins; repeated retrieves the identical earlier commitment; exploratory/unknown never claim new blind validation","workflow":["Commit all candidates before evaluation.","Read complete results with their actual exposure qualification."],"integrity":"Repeated holdout use is not new blind validation. No partial cohort results or sealed raw values are returned.","conventions":tournamentai_exhibition_v1::conventions()})
}
