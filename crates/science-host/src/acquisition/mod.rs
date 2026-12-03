//! Runtime-owned remote acquisition. Only data definitions cross the application API.
#[cfg(windows)]
mod runtime;
#[cfg(windows)]
mod supervisor;
use serde::Deserialize;
use serde_json::{json, Value};
pub use tournamentai_file_acquisition::*;
#[derive(Clone)]
pub struct Job {
    pub id: String,
    pub run: String,
    pub definition: Definition,
    pub implementation: String,
    pub retry_of: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Submit {
    pub workspace_id: String,
    pub operation_id: String,
    pub decision_id: Option<String>,
    pub definition: Definition,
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
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Inspect {
    pub workspace_id: String,
    pub view: String,
    pub id: Option<String>,
    pub cursor: Option<String>,
    pub limit: Option<usize>,
}
pub fn guide() -> Value {
    json!({"version":VERSION,"workflow":["Submit one complete public HTTPS file with an operationId, url and format.","Poll the returned attemptId. Acceptance is not completion.","Prepare the returned immutable snapshot; partition before seeing values."],"scope":"CSV, TSV, JSON record arrays. No authentication, local imports, pagination or extraction. Complete transfer does not attest scientific coverage or historical availability."})
}
pub fn definition_schema() -> Value {
    json!({"type":"object","additionalProperties":false,"properties":{"version":{"const":VERSION},"url":{"type":"string"},"format":{"enum":["csv","tsv","json-records"]},"title":{"type":"string","maxLength":200},"expectedSha256":{"type":"string","pattern":"^[a-f0-9]{64}$"}},"required":["version","url","format"]})
}
