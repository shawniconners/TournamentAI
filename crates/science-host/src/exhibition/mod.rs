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
pub struct Policy {
    pub grant_id: String,
    pub max_attempts: u64,
    pub max_work_units: u64,
    pub max_candidates: u64,
    pub max_balls: u64,
    pub max_work_per_attempt: u64,
    #[serde(rename = "memoryMiB")]
    pub memory_mib: u64,
    pub max_pending: u64,
    pub cpu_seconds: u64,
    pub wall_seconds: u64,
    pub max_stage_bytes: u64,
    pub max_input_bytes: u64,
    pub storage_bytes: u64,
    pub temporary_storage_bytes: u64,
    pub physical_headroom_bytes: u64,
    pub allow_exploratory: bool,
}
impl Default for Policy {
    fn default() -> Self {
        Self {
            grant_id: String::new(),
            max_attempts: 20,
            max_work_units: 1_000_000_000,
            max_candidates: 16,
            max_balls: 25000,
            max_work_per_attempt: 100_000_000,
            memory_mib: 1024,
            max_pending: 4,
            cpu_seconds: 300,
            wall_seconds: 600,
            max_stage_bytes: 20 * 1024 * 1024,
            max_input_bytes: 64 * 1024 * 1024,
            storage_bytes: 2 * 1024 * 1024 * 1024,
            temporary_storage_bytes: 256 * 1024 * 1024,
            physical_headroom_bytes: 256 * 1024 * 1024,
            allow_exploratory: false,
        }
    }
}
impl Policy {
    pub fn validate(&self) -> Result<(), &'static str> {
        if !crate::research::operation_id(&self.grant_id)
            || self.max_attempts > 1_000_000
            || self.max_work_units > 1_000_000_000_000_000
            || self.max_candidates == 0
            || self.max_candidates > 64
            || self.max_balls == 0
            || self.max_balls > 1_000_000
            || self.max_work_per_attempt == 0
            || self.max_work_per_attempt > 1_000_000_000_000
            || !(64..=131072).contains(&self.memory_mib)
            || self.max_pending == 0
            || self.max_pending > 64
            || !(1..=86400).contains(&self.cpu_seconds)
            || !(1..=86400).contains(&self.wall_seconds)
            || self.max_stage_bytes == 0
            || self.max_stage_bytes > crate::package::MAX_PACKAGE as u64
            || self.max_input_bytes < self.max_stage_bytes
            || self.max_input_bytes > self.memory_mib * 1024 * 1024 / 4
            || self.max_input_bytes > 128 * 1024 * 1024
            || self.storage_bytes < RESULT_LIMIT + DEFINITION_LIMIT
            || self.storage_bytes > i64::MAX as u64
            || self.temporary_storage_bytes < self.max_input_bytes
            || self.temporary_storage_bytes > i64::MAX as u64
            || self.physical_headroom_bytes < 16 * 1024 * 1024
            || self.physical_headroom_bytes > i64::MAX as u64
        {
            return Err("evaluation_policy_invalid");
        }
        Ok(())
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
    pub attempt_id: String,
    pub action: String,
}
#[derive(Clone)]
pub struct Job {
    pub id: String,
    pub evaluation_id: String,
    pub policy: Policy,
    pub implementation: String,
}
pub fn guide() -> Value {
    json!({"contract":VERSION,"workflow":["Discover runtime evaluation capability, permissions and finite owner grant.","Use preparation_inspect to find a frozen local Hopper and research reads to enumerate completed archived Champions. Choose every candidate before any evaluation result.","evaluation_check with spec {evaluationVersion:native-exhibition-v1,hopperId,candidates:[{kind:archived-champion,championId}],researchUse:first-use}. This validates metadata only; does not execute, disclose, reserve or spend.","Retain a caller UUID operationId, submit the unchanged spec and expectedCheckDigest. Acceptance fixes the entire scientific cohort and reserves first-use observations atomically.","evaluation_inspect view attempt by attemptId until terminal. No partial candidate metrics are disclosed.","With separate --evaluation-results permission, inspect result by completed attemptId, paging all candidate summaries. Interpret exposure, units and descriptive comparisons.","Use evaluation_control cancel, retry or start_paused explicitly. Disconnect does not cancel. After restart interrupted work is not automatically retried; funded paused work can be activated without a second charge.","Retrieve operations with research_get kind operation and original operationId. Evaluation definitions, attempts, events and results remain in the archive after disconnect/restart."],"scientificVersions":{"micro":"micro-league-v2","engine":"tai-engine-v8","tennis":"tai-tennis-v9","felt":"felt-v1","gen0":"gen0-v2"},"scope":"One complete local three-stage Hopper per evaluation. Initially candidates are source-linked archived Champions. Candidate kind and protocol versions leave room for future approved external algorithms; none are implemented.","exposure":{"first-use":"One frozen cohort committed before locally recorded use of any protected origin. External knowledge remains unknown.","repeated":"Same scientific definition already exists; returns its identity without new work or a new blind claim.","exploratory":"Explicit owner-enabled reuse; cannot replace a protected first-use commitment.","unknown":"Incomplete legacy overlap/exposure coverage. Requires owner exploratory authority; cannot claim first use."},"integrity":"Raw source hashes and source rows survive identical imports. Separate raw-observation keys also detect subset/reformatted imports using declared availability time and group values, including revised values at an already known origin. Keys exclude filenames, plan transformations and column names. Origin collisions conservatively count as overlap; independent series sharing undeclared group/time identity cannot claim fresh holdout. Missing legacy identity coverage or accepted legacy experiments without a raw-observation lineage is unknown. Creating later identity metadata never clears that historical gap. Origin and partition-history unions are conservative and may make additional observations ineligible for first-use. Manipulated group/time declarations and external knowledge cannot be independently detected.","commitment":"Exact source/partition/recipe/Hopper, ordered Exhibition bytes/hash/count, explicit ordered candidate IDs, full Player fingerprints/artifact hashes, archived birth/seed/versions, deterministic Gen-0 specification commitments and metric/baseline/comparison versions. Operational policies and measurements are separately retained per attempt.","failure":"No partial result publication. Operational failures/cancellation allow unchanged explicit retries; scientific failures close that commitment. Every new attempt spends admission and full planned work without refunds. Replays and retained funded paused activation are free.","scheduling":"One evaluation at a time; excludes preparation and League compute. One acquisition may overlap within owner capacity, using a separate contained-child affinity slot. Running Leagues retain their leases to completion. Queue waiting is distinct from active elapsed deadline. No changes to natural rallies.","resourceUnits":"workUnits are conservative admission estimates: three Player evaluations per candidate per Ball, including shape/99-input work, plus Gen-0 diversity initialization. They are not CPU seconds. Read measured child CPU/committed memory/working set separately. Limits are owner policies within separately advertised artifact/implementation envelopes.","conventions":tournamentai_exhibition_v1::conventions(),"verificationClaims":"Attribute returned SHA-256 and scientific fingerprints to runtime consistency verification. A tool returning a digest is not evidence that an AI caller independently recomputed it. Do not claim independent caller hashing or full League replay without an actual independent computation. Native evaluation does not replay the League.","privacy":"Only IDs/specifications cross submission. No arbitrary code, filesystem paths, Ball values or external executables. No raw or per-Ball diagnostics through MCP. Result access needs separate permission; generic artifact reads cannot bypass it. Owner local-file access is outside this application boundary."})
}
