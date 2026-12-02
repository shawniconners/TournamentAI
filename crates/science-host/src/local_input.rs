//! Offline admission of immutable cached stage bytes. No networking or science rules.
use crate::digest;
use serde_json::{json, Value};
use tournamentai_initialization_v1::{profile_from_sources, InitializationSource, Shape};
use tournamentai_micro_league_v2::{canonical, MicroInput};

pub const MAGIC: &[u8; 8] = b"TAIMIC01";
pub const MAX_STAGES: usize = 16 * 1024 * 1024;
pub struct Prepared {
    pub input: std::sync::Arc<MicroInput>,
    pub details: Option<Value>,
}
fn hex(s: &str) -> bool {
    crate::package::valid_digest(s)
}
fn integer(v: &Value, lo: u64, hi: u64) -> bool {
    v.as_f64()
        .is_some_and(|n| n.is_finite() && n.fract() == 0. && n >= lo as f64 && n <= hi as f64)
}
pub fn validate_config(config: &Value) -> Result<(), &'static str> {
    if config.as_object().is_none_or(|o| {
        o.len() != 4
            || !["seed", "cycles", "shape", "diversityPasses"]
                .iter()
                .all(|k| o.contains_key(*k))
    }) || config["seed"].as_str().is_none_or(|s| {
        s.len() != 32
            || !s
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    }) || !integer(&config["cycles"], 1, 1_000_000)
        || !integer(&config["diversityPasses"], 0, 100_000)
        || config["shape"].as_object().is_none_or(|o| o.len() != 3)
        || !integer(&config["shape"]["codeLines"], 1, 10_000)
        || !integer(&config["shape"]["constants"], 1, 1_000)
        || !integer(&config["shape"]["variables"], 1, 1_000)
    {
        return Err("local_config");
    }
    Ok(())
}
/// Rebuild the exact prepareMicro birth envelope from the stored Practice statistic.
pub fn template(config: &Value, source: &Value, p95: f64) -> Result<Value, &'static str> {
    let profile = profile_from_sources(
        &[InitializationSource {
            hopper_id: config["hopperId"].as_str().ok_or("local_config")?.into(),
            value_p95_absolute: p95,
        }],
        Shape {
            constants: config["shape"]["constants"]
                .as_f64()
                .ok_or("local_config")?,
            variables: config["shape"]["variables"]
                .as_f64()
                .ok_or("local_config")?,
        },
    )
    .map_err(|_| "local_profile")?;
    let ceiling = profile.working_ceiling;
    Ok(
        json!({"version":"micro-league-v2","config":config,"source":source,"birth":{"constantMin":-ceiling,"constantMax":ceiling,"variableMin":-ceiling,"variableMax":ceiling,"diversityPasses":config["diversityPasses"],"initialization":profile}}),
    )
}
/// Binary framing avoids JSON escaping the raw snapshots. Each exact byte sequence is committed.
pub fn encode(
    id: &str,
    config: &Value,
    manifest: &[u8],
    practice: &[u8],
    championship: &[u8],
) -> Result<Vec<u8>, &'static str> {
    if !hex(id)
        || manifest.len() > 2 * 1024 * 1024
        || practice.len().saturating_add(championship.len()) > MAX_STAGES
    {
        return Err("local_limit");
    }
    validate_config(config)?;
    let cfg = serde_json::to_vec(config).map_err(|_| "local_config")?;
    let mut b = Vec::new();
    b.extend_from_slice(MAGIC);
    b.extend_from_slice(id.as_bytes());
    for part in [manifest, cfg.as_slice(), practice, championship] {
        b.extend_from_slice(&(part.len() as u64).to_be_bytes());
        b.extend_from_slice(part);
    }
    Ok(b)
}
pub fn admit(bytes: &[u8]) -> Result<Prepared, &'static str> {
    if bytes.len() > crate::package::MAX_PACKAGE || !bytes.starts_with(MAGIC) || bytes.len() < 72 {
        return Err("local_envelope");
    }
    let id = std::str::from_utf8(&bytes[8..72]).map_err(|_| "local_envelope")?;
    let mut rest = &bytes[72..];
    fn part<'a>(rest: &mut &'a [u8], cap: usize) -> Result<&'a [u8], &'static str> {
        if rest.len() < 8 {
            return Err("local_envelope");
        }
        let n = u64::from_be_bytes(rest[..8].try_into().unwrap());
        *rest = &rest[8..];
        if n > cap as u64 || n > rest.len() as u64 {
            return Err("local_limit");
        }
        let (p, r) = rest.split_at(n as usize);
        *rest = r;
        Ok(p)
    }
    let manifest = part(&mut rest, 2 * 1024 * 1024)?;
    let cfg = part(&mut rest, 4096)?;
    let p = part(&mut rest, MAX_STAGES)?;
    let c = part(&mut rest, MAX_STAGES)?;
    if !rest.is_empty() || p.len() + c.len() > MAX_STAGES || !hex(id) || digest(manifest) != id {
        return Err("local_commitment");
    }
    let m: Value = serde_json::from_slice(manifest).map_err(|_| "local_manifest")?;
    let mut config: Value = serde_json::from_slice(cfg).map_err(|_| "local_config")?;
    validate_config(&config)?;
    // JS has one Number type: 1, 1.0 and 1e0 are the same integer and
    // stringify identically. Preserve that behavior at the native JSON boundary.
    for key in ["cycles", "diversityPasses"] {
        config[key] = json!(config[key].as_f64().unwrap() as u64);
    }
    for key in ["codeLines", "constants", "variables"] {
        config["shape"][key] = json!(config["shape"][key].as_f64().unwrap() as u64);
    }
    let hid = m["hopperId"]
        .as_str()
        .filter(|s| {
            s.len() == 36
                && s.bytes().enumerate().all(|(i, b)| {
                    if [8, 13, 18, 23].contains(&i) {
                        b == b'-'
                    } else {
                        b.is_ascii_hexdigit()
                    }
                })
        })
        .ok_or("local_manifest")?;
    if m.as_object().is_none_or(|o| {
        o.len() != 10
            || ![
                "schema",
                "hopperId",
                "name",
                "createdAt",
                "totalBalls",
                "exhibitionBalls",
                "practiceProfile",
                "sourceSha256",
                "practice",
                "championship",
            ]
            .iter()
            .all(|k| o.contains_key(*k))
    }) {
        return Err("local_manifest");
    }
    if m["schema"] != "tournamentai-local-stage-pair-v1"
        || !m["createdAt"].is_string()
        || m["name"].as_str().is_none_or(|s| s.len() > 8192)
        || m["sourceSha256"].as_str().is_none_or(|s| !hex(s))
        || m["practiceProfile"]["profileVersion"].as_f64() != Some(1.)
        || m["practiceProfile"]["scope"] != "practice"
        || !integer(&m["totalBalls"], 1, 9_007_199_254_740_991)
        || (!m["exhibitionBalls"].is_null()
            && !integer(&m["exhibitionBalls"], 0, 9_007_199_254_740_991))
    {
        return Err("local_manifest");
    }
    let p95 = m["practiceProfile"]["scale"]["valueP95Absolute"]
        .as_f64()
        .filter(|x| x.is_finite() && *x >= 0.)
        .ok_or("local_profile")?;
    config["hopperId"] = hid.into();
    let source = json!({"hopperId":hid,"name":m["name"],"sourceSha256":m["sourceSha256"],"practiceSha256":m["practice"]["sha256"],"championshipSha256":m["championship"]["sha256"]});
    let mut input = template(&config, &source, p95)?;
    let commitment = digest(canonical(&input).as_bytes());
    let mut counts = 0u64;
    for (name, raw) in [("practice", p), ("championship", c)] {
        let meta = &m[name];
        if raw.is_empty()
            || meta.as_object().is_none_or(|o| o.len() != 3)
            || meta["bytes"].as_u64() != Some(raw.len() as u64)
            || meta["sha256"]
                .as_str()
                .is_none_or(|s| !hex(s) || digest(raw) != s)
            || !integer(&meta["count"], 1, 9_007_199_254_740_991)
        {
            return Err("local_stage_commitment");
        }
        let balls: Value = serde_json::from_slice(raw).map_err(|_| "local_stage_json")?;
        let a = balls.as_array().ok_or("local_stage_schema")?;
        if meta["count"].as_u64() != Some(a.len() as u64) {
            return Err("local_stage_count");
        }
        let mut minimal = Vec::with_capacity(a.len());
        for b in a {
            if !b["id"].is_string()
                || b["stage"] != name
                || b["values"].as_array().is_none_or(|v| {
                    v.len() != 100 || v.iter().any(|n| n.as_f64().is_none_or(|f| !f.is_finite()))
                })
            {
                return Err("local_stage_schema");
            }
            minimal.push(json!({"id":b["id"],"stage":name,"values":b["values"]}));
        }
        counts = counts
            .checked_add(a.len() as u64)
            .ok_or("local_stage_count")?;
        input[name] = json!({"id":hid,"balls":minimal});
    }
    if counts.checked_add(m["exhibitionBalls"].as_u64().unwrap_or(0)) != m["totalBalls"].as_u64() {
        return Err("local_stage_count");
    }
    let details = json!({"snapshotId":id,"config":config,"practiceP95Absolute":p95,"templateSha256":commitment});
    Ok(Prepared {
        input: std::sync::Arc::new(
            MicroInput::from_value(input).map_err(|_| "scientific_admission")?,
        ),
        details: Some(details),
    })
}
