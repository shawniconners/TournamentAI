//! Pure, Practice-only multi-scale-v1. No random sampling or Player construction.
#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{cmp::Ordering, error::Error, fmt};
use tournamentai_felt_v1::felt_num;
pub use tournamentai_felt_v1::{FLOAT32_MAX, FLOAT32_MIN_NORMAL};

pub const INITIALIZATION_VERSION: &str = "multi-scale-v1";
pub const INITIALIZATION_BASIS: &str = "selected-practice-p95-absolute";
pub const ALLOCATION_VERSION: &str = "hamilton-min1-even-subset-v1";
pub const MIN_EXPONENT: i32 = -37;
pub const MAX_EXPONENT: i32 = 39;
pub const VARIABLE_WEIGHTS: [f64; 7] = [20., 20., 15., 15., 15., 10., 5.];
pub const CONSTANT_WEIGHTS: [f64; 10] = [15., 15., 15., 15., 10., 10., 8., 5., 4., 3.];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InitializationError(pub String);
impl fmt::Display for InitializationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl Error for InitializationError {}
fn err(message: &str) -> InitializationError {
    InitializationError(message.into())
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shape {
    pub constants: f64,
    pub variables: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InitializationSource {
    pub hopper_id: String,
    pub value_p95_absolute: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InitializationBand {
    pub start: f64,
    pub end: f64,
    pub count: f64,
    pub exponent: f64,
    pub min: f64,
    pub max: f64,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InitializationProfile {
    pub version: String,
    pub basis: String,
    pub allocation: String,
    pub combined_practice_p95_absolute: f64,
    pub working_ceiling: f64,
    pub ceiling_exponent: f64,
    pub sources: Vec<InitializationSource>,
    pub constants: Vec<InitializationBand>,
    pub variables: Vec<InitializationBand>,
}

/// Intentionally contains only the stored Practice statistic used by this contract.
/// Other Practice statistics, Championship and Exhibition inputs have no field here.
#[derive(Debug, Clone)]
pub struct StoredPracticeProfile {
    pub profile_version: f64,
    pub scope: String,
    pub value_p95_absolute: f64,
}
#[derive(Debug, Clone)]
pub struct PracticeHopper {
    pub id: String,
    pub name: Option<String>,
    pub practice_profile: Option<StoredPracticeProfile>,
}

/// Decimal-string conversion, NOT powf: JS uses Number(`1e${e}`).
fn pow10(e: f64) -> f64 {
    let text = format!("1e{}", ryu_js::Buffer::new().format(e));
    text.parse::<f64>().unwrap_or(f64::NAN)
}
pub fn band_magnitude(e: f64) -> f64 {
    if e >= f64::from(MAX_EXPONENT) {
        FLOAT32_MAX
    } else {
        pow10(e)
    }
}
pub fn ceiling_exponent(m: f64) -> Result<f64, InitializationError> {
    if !m.is_finite() || m < 0. {
        return Err(err(
            "Practice magnitude must be a finite nonnegative number.",
        ));
    }
    if m == 0. {
        return Ok(0.);
    }
    let mut e = m.log10().ceil();
    while pow10(e - 1.) >= m {
        e -= 1.;
    }
    while pow10(e) < m {
        e += 1.;
    }
    Ok(e.clamp(f64::from(MIN_EXPONENT), f64::from(MAX_EXPONENT)))
}

/// Reference allocation is distinct from weights-v1 normalization: q % W,
/// followed by minimum-one transfers. Do not replace with a different allocator.
pub fn allocate(count: f64, weights: &[f64]) -> Result<Vec<f64>, InitializationError> {
    let k = weights.len();
    if !count.is_finite() || count.fract() != 0. || count < 1. || k == 0 {
        return Err(err("Invalid allocation input."));
    }
    let mut out = vec![0.; k];
    if count < k as f64 {
        if count == 1. {
            out[k - 1] = 1.;
            return Ok(out);
        }
        let mut i = 0.;
        while i < count {
            let index =
                ((2. * i * (k - 1) as f64 + (count - 1.)) / (2. * (count - 1.))).floor() as usize;
            out[index] = 1.;
            i += 1.;
        }
        return Ok(out);
    }
    let total = weights.iter().fold(0., |a, b| a + b);
    let mut rem = Vec::with_capacity(k);
    let mut used = 0.;
    for (i, w) in weights.iter().enumerate() {
        let q = count * w;
        out[i] = (q / total).floor();
        used += out[i];
        rem.push((i, q % total));
    }
    rem.sort_by(|a, b| {
        (b.1 - a.1)
            .partial_cmp(&0.)
            .unwrap_or(Ordering::Equal)
            .then_with(|| a.0.cmp(&b.0))
    });
    let mut j = 0;
    while (j as f64) < count - used {
        let Some(&(i, _)) = rem.get(j) else {
            return Err(err("Allocation remainder index is undefined."));
        };
        out[i] += 1.;
        j += 1;
    }
    for i in 0..k {
        if out[i] == 0. {
            let mut big = 0;
            for j in 1..k {
                if out[j] > out[big] {
                    big = j;
                }
            }
            out[big] -= 1.;
            out[i] = 1.;
        }
    }
    Ok(out)
}

fn bands(
    count: f64,
    e: f64,
    weights: &[f64],
) -> Result<Vec<InitializationBand>, InitializationError> {
    let retained: Vec<_> = weights
        .iter()
        .enumerate()
        .map(|(i, &w)| (w, e - (weights.len() - 1 - i) as f64))
        .filter(|&(_, e)| e >= f64::from(MIN_EXPONENT))
        .collect();
    let counts = allocate(count, &retained.iter().map(|&(w, _)| w).collect::<Vec<_>>())?;
    let mut result = Vec::new();
    let mut start = 0.;
    for ((_, exponent), count) in retained.into_iter().zip(counts) {
        if count == 0. {
            continue;
        }
        let max = band_magnitude(exponent);
        result.push(InitializationBand {
            start,
            end: start + count,
            count,
            exponent,
            min: -max,
            max,
        });
        start += count;
    }
    Ok(result)
}
pub fn profile_from_sources(
    sources: &[InitializationSource],
    shape: Shape,
) -> Result<InitializationProfile, InitializationError> {
    if sources.is_empty() {
        return Err(err("Choose at least one BallHopper."));
    }
    let mut ids = std::collections::HashSet::new();
    for source in sources {
        if source.hopper_id.is_empty() || !ids.insert(&source.hopper_id) {
            return Err(err("Each BallHopper may be chosen once."));
        }
        let m = source.value_p95_absolute;
        if !m.is_finite() || !(0. ..=FLOAT32_MAX).contains(&m) {
            return Err(err("Practice profile scale is invalid."));
        }
    }
    let mut sorted = sources.to_vec();
    // JavaScript relational string comparison is lexicographic UTF-16, not UTF-8.
    sorted.sort_by(|a, b| a.hopper_id.encode_utf16().cmp(b.hopper_id.encode_utf16()));
    let mut combined = f64::NEG_INFINITY;
    for source in &sorted {
        let m = source.value_p95_absolute;
        if m > combined || (m == 0. && combined == 0. && m.is_sign_positive()) {
            combined = m;
        }
    }
    let e = ceiling_exponent(combined)?;
    Ok(InitializationProfile {
        version: INITIALIZATION_VERSION.into(),
        basis: INITIALIZATION_BASIS.into(),
        allocation: ALLOCATION_VERSION.into(),
        combined_practice_p95_absolute: combined,
        working_ceiling: band_magnitude(e),
        ceiling_exponent: e,
        sources: sorted,
        constants: bands(shape.constants, e, &CONSTANT_WEIGHTS)?,
        variables: bands(shape.variables, e, &VARIABLE_WEIGHTS)?,
    })
}
pub fn build_initialization_profile(
    hoppers: &[PracticeHopper],
    shape: Shape,
) -> Result<InitializationProfile, InitializationError> {
    let missing: Vec<_> = hoppers
        .iter()
        .filter(|h| {
            h.practice_profile
                .as_ref()
                .is_none_or(|p| p.profile_version != 1. || p.scope != "practice")
        })
        .collect();
    if !missing.is_empty() {
        let names = missing
            .iter()
            .map(|h| format!("“{}”", h.name.as_ref().unwrap_or(&h.id)))
            .collect::<Vec<_>>()
            .join(", ");
        return Err(InitializationError(format!("League creation is blocked: {names} ha{} no Practice profile. Automatic initialization uses Practice profiles only; choose BallHoppers built with one.", if missing.len() == 1 { "s" } else { "ve" })));
    }
    let sources: Vec<_> = hoppers
        .iter()
        .map(|h| InitializationSource {
            hopper_id: h.id.clone(),
            value_p95_absolute: h.practice_profile.as_ref().unwrap().value_p95_absolute,
        })
        .collect();
    profile_from_sources(&sources, shape)
}

/// Canonical comparison mirrors sortedJson: object order ignored, array order
/// retained, Number spelling follows JS (including -0 -> 0).
fn canonical(value: &Value) -> String {
    match value {
        Value::Array(items) => format!(
            "[{}]",
            items.iter().map(canonical).collect::<Vec<_>>().join(",")
        ),
        Value::Object(items) => {
            let mut keys: Vec<_> = items.keys().collect();
            keys.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
            format!(
                "{{{}}}",
                keys.iter()
                    .map(|key| format!(
                        "{}:{}",
                        serde_json::to_string(key).unwrap(),
                        canonical(&items[*key])
                    ))
                    .collect::<Vec<_>>()
                    .join(",")
            )
        }
        Value::Number(n) => ryu_js::Buffer::new().format(n.as_f64().unwrap()).to_owned(),
        _ => serde_json::to_string(value).unwrap(),
    }
}
pub fn assert_initialization_profile(
    p: &Value,
    shape: Shape,
) -> Result<InitializationProfile, InitializationError> {
    if !p.is_object() || p["version"] != INITIALIZATION_VERSION || !p["sources"].is_array() {
        return Err(err("Unsupported initialization profile."));
    }
    let mut sources = Vec::new();
    let mut ids = std::collections::HashSet::new();
    for s in p["sources"].as_array().unwrap() {
        let id = s["hopperId"]
            .as_str()
            .ok_or_else(|| err("Each BallHopper may be chosen once."))?;
        if id.is_empty() || !ids.insert(id) {
            return Err(err("Each BallHopper may be chosen once."));
        }
        let magnitude = s["valueP95Absolute"]
            .as_f64()
            .ok_or_else(|| err("Practice profile scale is invalid."))?;
        if !magnitude.is_finite() || !(0. ..=FLOAT32_MAX).contains(&magnitude) {
            return Err(err("Practice profile scale is invalid."));
        }
        sources.push(InitializationSource {
            hopper_id: id.into(),
            value_p95_absolute: magnitude,
        });
    }
    let rebuilt = profile_from_sources(&sources, shape)?;
    if canonical(&serde_json::to_value(&rebuilt).unwrap()) != canonical(p) {
        return Err(err(
            "Initialization profile does not match its Practice sources.",
        ));
    }
    // Typed equivalent of the validated stored profile. No numeric repairs.
    serde_json::from_value(p.clone())
        .map_err(|_| err("Initialization profile does not match its Practice sources."))
}

pub fn band_index(
    bs: &[InitializationBand],
    count: f64,
) -> Result<Vec<&InitializationBand>, InitializationError> {
    let mut result = Vec::new();
    for band in bs {
        let mut i = band.start;
        while i < band.end {
            result.push(band);
            i += 1.;
        }
    }
    if result.len() as f64 != count {
        return Err(err("Initialization bands do not cover the Universe."));
    }
    Ok(result)
}
pub fn band_at(
    bs: &[InitializationBand],
    offset: f64,
) -> Result<&InitializationBand, InitializationError> {
    bs.iter()
        .find(|b| offset >= b.start && offset < b.end)
        .ok_or_else(|| err("No initialization band for this position."))
}
pub fn felt_bounds(band: &InitializationBand) -> [f64; 2] {
    [felt_num(band.min), felt_num(band.max)]
}
