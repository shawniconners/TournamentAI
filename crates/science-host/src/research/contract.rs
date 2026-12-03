use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const INTERFACE_VERSION: u32 = 2;
pub const MAX_REPLY: usize = 24 * 1024;
pub const MAX_PAGE: usize = 25;
pub const MAX_CHUNK: usize = 8 * 1024;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Access {
    pub workspace_path: String,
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
}
impl ExperimentSpec {
    pub fn config(&self) -> Value {
        json!({"seed":self.seeds.first(),"cycles":self.cycles,"shape":self.shape,"diversityPasses":self.diversity_passes})
    }
    pub fn validate(&self, _cpu: usize) -> Result<(), &'static str> {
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
        crate::local_input::validate_config(&self.config())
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
    pub decision_id: Option<String>,
}
/// Explanatory text only. The engine never interprets these strings.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DecisionRecord {
    pub workspace_id: String,
    pub operation_id: String,
    pub intent: String,
    pub basis: String,
    pub rationale: String,
    pub origin_reference: Option<String>,
}
impl DecisionRecord {
    pub fn validate(&self) -> Result<(), &'static str> {
        for text in [&self.intent, &self.basis, &self.rationale] {
            if text.trim().is_empty() || text.len() > 2000 {
                return Err("decision_text_limit: each field must contain 1..2000 UTF-8 bytes");
            }
        }
        if self
            .origin_reference
            .as_ref()
            .is_some_and(|s| s.trim().is_empty() || s.len() > 1000)
        {
            return Err(
                "decision_origin_limit: optional reference must contain 1..1000 UTF-8 bytes",
            );
        }
        let prose = json!({"intent":self.intent,"basis":self.basis,"rationale":self.rationale,"originReference":self.origin_reference});
        if serde_json::to_vec(&prose)
            .map_err(|_| "request_encoding")?
            .len()
            > 10_000
        {
            return Err("decision_text_limit: encoded explanation exceeds 10000 bytes");
        }
        Ok(())
    }
}
impl PublicOperation {
    pub fn new(id: &str, kind: &str, args: &Value) -> Result<Self, &'static str> {
        if !operation_id(id) {
            return Err("operation_identity");
        }
        let decision_id = match args.get("decisionId") {
            None | Some(Value::Null) => None,
            Some(Value::String(id)) if crate::package::valid_digest(id) => Some(id.clone()),
            _ => return Err("decision_identity"),
        };
        Ok(Self {
            decision_id,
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
    pub decision_id: Option<String>,
    pub spec: ExperimentSpec,
    pub expected_spec_digest: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Control {
    pub workspace_id: String,
    pub operation_id: String,
    pub decision_id: Option<String>,
    pub attempt_id: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Recover {
    pub workspace_id: String,
    pub operation_id: String,
    pub decision_id: Option<String>,
    pub attempt_id: String,
    pub action: String,
}

#[cfg(test)]
mod recovery_tests {
    use super::*;
    #[test]
    fn recovery_uses_owner_capacity_without_a_request_pool_parameter() {
        let mut request = json!({"workspaceId":"a".repeat(64),"operationId":"10000000-0000-4000-8000-000000000001","attemptId":"b".repeat(64),"action":"retry"});
        assert!(serde_json::from_value::<Recover>(request.clone()).is_ok());
        request["workers"] = json!(1);
        assert!(serde_json::from_value::<Recover>(request).is_err());
    }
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
