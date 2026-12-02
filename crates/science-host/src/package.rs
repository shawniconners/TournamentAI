use crate::digest;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::Arc;
use tournamentai_micro_league_v2::MicroInput;

pub const MAX_PACKAGE: usize = 20 * 1024 * 1024;
pub const MAX_RESULT: usize = 16 * 1024 * 1024;
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StageFile {
    pub stage: String,
    pub hopper_id: String,
    pub bytes: usize,
    pub sha256: String,
    pub body: String,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Package {
    pub schema: String,
    pub synthetic: bool,
    pub input: Value,
    pub practice: StageFile,
    pub championship: StageFile,
}
pub fn valid_digest(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
/// Developer helper for synthetic/frozen inputs; never reads or writes a file.
pub fn encode(mut input: Value) -> Vec<u8> {
    let mut stage = |name: &str| {
        let bucket = input.as_object_mut().unwrap().remove(name).unwrap();
        let body = serde_json::to_string(&bucket["balls"]).unwrap();
        StageFile {
            stage: name.into(),
            hopper_id: bucket["id"].as_str().unwrap().into(),
            bytes: body.len(),
            sha256: digest(body.as_bytes()),
            body,
        }
    };
    let practice = stage("practice");
    let championship = stage("championship");
    serde_json::to_vec(&Package {
        schema: "synthetic-micro-package-v1".into(),
        synthetic: true,
        input,
        practice,
        championship,
    })
    .unwrap()
}
pub fn admit(bytes: &[u8]) -> Result<Arc<MicroInput>, &'static str> {
    Ok(admit_job(bytes)?.input)
}
pub fn admit_job(bytes: &[u8]) -> Result<crate::local_input::Prepared, &'static str> {
    if bytes.starts_with(crate::local_input::MAGIC) {
        return crate::local_input::admit(bytes);
    }
    // Preserve the original synthetic admission cap. Only the binary local
    // envelope gets room for metadata beyond the 16 MiB raw-stage limit.
    if bytes.len() > 16 * 1024 * 1024 {
        return Err("package_too_large");
    }
    let mut p: Package = serde_json::from_slice(bytes).map_err(|_| "package_schema")?;
    if p.schema != "synthetic-micro-package-v1" || !p.synthetic {
        return Err("synthetic_only");
    }
    if p.input["version"] != "micro-league-v2"
        || p.input.as_object().is_none_or(|v| {
            v.len() != 4
                || !["version", "config", "birth", "source"]
                    .iter()
                    .all(|k| v.contains_key(*k))
        })
    {
        return Err("input_schema");
    }
    // The transport commitment binds exact package bytes. Stage commitments bind
    // exact embedded UTF-8 source bytes independently, before parsing them.
    for (name, file) in [("practice", p.practice), ("championship", p.championship)] {
        if file.stage != name
            || file.hopper_id != p.input["config"]["hopperId"]
            || file.body.is_empty()
            || file.bytes != file.body.len()
            || !valid_digest(&file.sha256)
            || digest(file.body.as_bytes()) != file.sha256
        {
            return Err("stage_commitment");
        }
        let balls: Value = serde_json::from_str(&file.body).map_err(|_| "stage_json")?;
        let a = balls.as_array().ok_or("stage_schema")?;
        if a.is_empty()
            || a.len() > 10_000
            || a.iter().any(|b| {
                b["stage"] != name
                    || !b["id"].is_string()
                    || b["values"].as_array().is_none_or(|v| {
                        v.len() != 100
                            || v.iter().any(|n| n.as_f64().is_none_or(|x| !x.is_finite()))
                    })
            })
        {
            return Err("stage_identity_or_schema");
        }
        let object = p.input.as_object_mut().ok_or("input_schema")?;
        if object.contains_key(name) {
            return Err("duplicate_stage");
        }
        object.insert(
            name.into(),
            serde_json::json!({"id":file.hopper_id,"balls":balls}),
        );
    }
    let input = MicroInput::from_value(p.input).map_err(|_| "scientific_admission")?;
    let s = input.config().shape;
    // Admission limits bound prototype expansion; no truncation or science repair.
    if s.code_lines > 1000 || s.constants > 100 || s.variables > 100 {
        return Err("shape_limit");
    }
    Ok(crate::local_input::Prepared {
        input: Arc::new(input),
        details: None,
    })
}
