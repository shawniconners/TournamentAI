//! Trusted local preparation under runtime authority. No scientific engine rules.
#[cfg(windows)]
mod runtime;
pub mod worker;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const CONTRACT: &str = "predictive-preparation-v2";
pub const MAX_REPLY: usize = 16 * 1024;
pub const CHUNK: usize = 4 * 1024 * 1024;
pub const NODE_SHA: &str = "f5109dc868ec38703ad8f305e0aceece717cb60d4889873f434017af4e96cccb";
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct ExecutionLimits {
    #[serde(rename = "memoryMiB")]
    pub memory_mib: u64,
    pub concurrency: usize,
    pub max_pending: usize,
    pub temporary_bytes: u64,
    pub physical_headroom_bytes: u64,
    pub max_input_bytes: u64,
    pub max_rows: u64,
    pub max_columns: u64,
    pub max_cells: u64,
    pub max_generated_rows: u64,
    pub max_periods: u64,
    pub max_series: u64,
    pub max_balls: u64,
    pub max_materialized_cells: u64,
    pub max_cell_bytes: u64,
    pub max_artifact_bytes: u64,
}
impl Default for ExecutionLimits {
    fn default() -> Self {
        Self {
            memory_mib: 1024,
            concurrency: 1,
            max_pending: 4,
            temporary_bytes: 128 * 1024 * 1024,
            physical_headroom_bytes: 256 * 1024 * 1024,
            max_input_bytes: 64 * 1024 * 1024,
            max_rows: 200_000,
            max_columns: 200,
            max_cells: 2_000_000,
            max_generated_rows: 100_000,
            max_periods: 200_000,
            max_series: 128,
            max_balls: 25_000,
            max_materialized_cells: 64_000_000,
            max_cell_bytes: 65536,
            max_artifact_bytes: 20 * 1024 * 1024,
        }
    }
}
impl ExecutionLimits {
    pub fn worker_limits(&self) -> Value {
        json!({"maxInputBytes":self.max_input_bytes,"maxRows":self.max_rows,"maxColumns":self.max_columns,"maxCells":self.max_cells,
      "maxGeneratedRows":self.max_generated_rows,"maxPeriods":self.max_periods,"maxSeries":self.max_series,"maxBalls":self.max_balls,
      "maxMaterializedCells":self.max_materialized_cells,"maxCellBytes":self.max_cell_bytes,"maxArtifactBytes":self.max_artifact_bytes})
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Define {
    pub workspace_id: String,
    pub operation_id: String,
    pub decision_id: Option<String>,
    pub action: String,
    pub snapshot_id: Option<String>,
    pub study_id: Option<String>,
    pub expected_revision: Option<u64>,
    pub definition: Value,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Check {
    pub workspace_id: String,
    pub study_id: String,
    pub task: String,
    #[serde(default = "empty_options")]
    pub options: Value,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Execute {
    pub workspace_id: String,
    pub operation_id: String,
    pub decision_id: Option<String>,
    pub study_id: String,
    pub task: String,
    #[serde(default = "empty_options")]
    pub options: Value,
    pub expected_check_digest: String,
}
fn empty_options() -> Value {
    json!({})
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Inspect {
    pub workspace_id: String,
    pub view: String,
    pub id: Option<String>,
    pub cursor: Option<String>,
    pub limit: Option<usize>,
    pub columns: Option<Vec<String>>,
    pub topic: Option<String>,
}
#[derive(Clone)]
pub struct Job {
    pub id: String,
    pub study: Option<String>,
    pub task: String,
    pub arguments: Value,
    pub limits: ExecutionLimits,
    pub implementation: String,
}
pub fn guide() -> Value {
    json!({
     "contract":CONTRACT,
     "workflow":["Discover raw snapshots acquired from complete public files; create a Study.","Execute structure, declare partition, then execute partition before reading values.","Inspect only Practice profile/sample; define a deterministic DataPlan and execute practice.","Execute finalize to freeze sealed intent. Read result.publication.nativeProjection.datasetVersionId for Leagues and result.publication.hopperId for evaluation."],
     "definitions":{"study":{"title":"short title","goal":"scientific objective","researchUse":"predictive or exploratory"},"revisions":"For partition/plan/findings supply studyId and the current expectedRevision from inspect study.","partition":{"contract":CONTRACT,"researchUse":"same as Study","timeColumn":"strict ISO date/time column","targetColumn":"numeric prediction target","groupColumns":[],"practiceEnd":"ISO boundary, exclusive","championshipEnd":"ISO boundary, exclusive","availability":"at-observation or period-close","bucketFrequency":"null, day, week or month; precommit period-close aggregation","cadence":"day, week, month or irregular","observationUnit":"what one row represents","sourceVintage":"availability/vintage assumptions; retrieval time does not establish historical availability"}},
     "execution":"check(studyId,task,options) returns checkDigest; execute the identical request with expectedCheckDigest and a durable operationId. Acceptance is not completion. Poll inspect attempt using attemptId. Generic attempt cancel/recover handles preparation too.",
     "options":{"structure":"optional timeColumn; only structural chronology is disclosed","finalize":"optional stride integer 1..100; default 1; all generated scientific windows follow that explicit specification","otherTasks":"empty object"},
     "inspectIds":{"study":"studyId","structure":"studyId","attempt":"attemptId","hopper":"hopperId","profile/sample/reconciliation":"completed preparation attemptId; Practice only"},
     "dataplan":"Inspect guide topic dataplan for the full supported DSL. No arbitrary code, imports or user modules.",
     "integrity":"Role locks, purged chronology, immutable seals and source-wide exposure survive revisions and historical reformatting. Exploratory work retains its exposure qualification. Raw/sealed values are never returned; external exposure is unknown.",
     "formats":"New public JSON requires a complete flat record array. Historical records retain their actual provenance and parsing contract.",
     "implementation":"Bounded materialized preparation, not an out-of-core processor; inspect status for execution limits. Unsupported inputs fail explicitly without repair, truncation or changed scientific intent."
    })
}
