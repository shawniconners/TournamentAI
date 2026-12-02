use super::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
const MAX_SAFE: u64 = 9_007_199_254_740_991;
pub const MAX_STAGE: u64 = 50 * 1024 * 1024;
pub fn hex(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
pub fn uuid(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, b)| {
            if [8, 13, 18, 23].contains(&i) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}
// Exact accepted timestamp forms of the pinned zod datetime({offset:true}):
// valid Gregorian date, HH:MM, optional seconds/fraction, Z or numeric offset.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct StageMeta {
    pub sha256: String,
    pub bytes: u64,
    pub count: u64,
}
fn count(v: &Value) -> Result<u64> {
    v.as_f64()
        .filter(|n| n.is_finite() && n.fract() == 0. && *n >= 0. && *n <= MAX_SAFE as f64)
        .map(|n| n as u64)
        .ok_or(Error::Metadata)
}
fn text(v: &Value) -> Result<String> {
    v.as_str()
        .filter(|s| s.encode_utf16().count() <= 10000)
        .map(str::to_owned)
        .ok_or(Error::Metadata)
}
fn project_stats(v: &Value, change: bool) -> Result<Value> {
    let names = if change {
        &[
            "mean",
            "median",
            "stdDev",
            "p05",
            "p95",
            "medianAbsolute",
            "p95Absolute",
        ][..]
    } else {
        &[
            "min",
            "max",
            "mean",
            "median",
            "stdDev",
            "p01",
            "p05",
            "p25",
            "p75",
            "p95",
            "p99",
            "medianAbsolute",
            "p95Absolute",
            "zeroFraction",
            "negativeFraction",
        ][..]
    };
    let obj = v.as_object().ok_or(Error::Metadata)?;
    let mut out = Map::new();
    for name in names {
        let n = obj.get(*name).ok_or(Error::Metadata)?;
        if !n.is_null() && n.as_f64().is_none_or(|n| !n.is_finite()) {
            return Err(Error::Metadata);
        }
        out.insert((*name).into(), n.clone());
    }
    if change {
        out.insert(
            "count".into(),
            count(v.get("count").ok_or(Error::Metadata)?)?.into(),
        );
    }
    Ok(Value::Object(out))
}
fn project_scale(v: &Value) -> Result<Value> {
    let o = v.as_object().ok_or(Error::Metadata)?;
    let mut out = Map::new();
    for name in [
        "valueP95Absolute",
        "changeP95Absolute",
        "magnitudeExponent",
        "magnitudeBandLower",
        "magnitudeBandUpper",
        "suggestedSeedLower",
        "suggestedSeedUpper",
    ] {
        let n = o.get(name).ok_or(Error::Metadata)?;
        if !(name == "changeP95Absolute" && n.is_null())
            && n.as_f64().is_none_or(|n| !n.is_finite())
        {
            return Err(Error::Metadata);
        }
        out.insert(name.into(), n.clone());
    }
    if v["basis"] != "practice-p95-absolute" {
        return Err(Error::Metadata);
    }
    out.insert("basis".into(), v["basis"].clone());
    Ok(Value::Object(out))
}
pub fn project_profile(v: &Value) -> Result<Value> {
    if v["profileVersion"].as_f64() != Some(1.) || v["scope"] != "practice" {
        return Err(Error::Metadata);
    }
    let groups = v["groups"]
        .as_array()
        .filter(|a| a.len() <= 10000)
        .ok_or(Error::Metadata)?;
    let mut projected = Vec::with_capacity(groups.len());
    for g in groups {
        projected.push(json!({"group":text(&g["group"])?,"observationCount":count(&g["observationCount"])?,"value":project_stats(&g["value"],false)?,"change":project_stats(&g["change"],true)?,"scale":project_scale(&g["scale"])?}));
    }
    Ok(
        json!({"profileVersion":1,"scope":"practice","observationCount":count(&v["observationCount"])?,"groupCount":count(&v["groupCount"])?,"value":project_stats(&v["value"],false)?,"change":project_stats(&v["change"],true)?,"scale":project_scale(&v["scale"])?,"groups":projected}),
    )
}
