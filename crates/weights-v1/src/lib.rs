//! Literal dense-numeric-array semantics of the imported weights.ts.
//! JavaScript Numbers are represented by f64; valid scientific weights are
//! nonnegative integers. Do not move validation or RNG calls across boundaries.
#![forbid(unsafe_code)]

use std::{cmp::Ordering, error::Error, fmt};
use tournamentai_random_v1::Rng;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorKind {
    ArrayLength,
    Allocation,
    RandomBound,
    Target,
    EmptyArray,
    Weight { index: usize },
    ZeroTotal,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WeightsError {
    pub kind: ErrorKind,
    pub message: String,
}
impl fmt::Display for WeightsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}
impl Error for WeightsError {}

fn error(kind: ErrorKind, message: impl Into<String>) -> WeightsError {
    WeightsError {
        kind,
        message: message.into(),
    }
}
fn number(value: f64) -> String {
    ryu_js::Buffer::new().format(value).to_owned()
}
fn integer(value: f64) -> bool {
    value.is_finite() && value.fract() == 0.0
}
fn allocate<T>(length: usize) -> Result<Vec<T>, WeightsError> {
    let mut result = Vec::new();
    result
        .try_reserve_exact(length)
        .map_err(|_| error(ErrorKind::Allocation, "Weight array allocation failed."))?;
    Ok(result)
}
fn draw(bound: f64, rng: &mut Rng) -> Result<u32, WeightsError> {
    rng.uniform_int_number(bound).map_err(|_| {
        error(
            ErrorKind::RandomBound,
            format!(
                "uniformInt bound must be an integer in 1..2^32, got {}.",
                number(bound)
            ),
        )
    })
}

/// Mirrors new Array(n).fill(1), including its numeric length validation.
pub fn neutral_weights(n: f64) -> Result<Vec<f64>, WeightsError> {
    if !integer(n) || !(0.0..=u32::MAX as f64).contains(&n) {
        return Err(error(ErrorKind::ArrayLength, "Invalid array length"));
    }
    let mut result = allocate(n as usize)?;
    result.resize(n as usize, 1.0);
    Ok(result)
}

/// Only the sum-derived RNG bound is validated, exactly like the source.
/// In particular (0,0) consumes no word and returns (0,0), never neutral mass.
pub fn redistribute_pair(a: f64, b: f64, rng: &mut Rng) -> Result<[f64; 2], WeightsError> {
    let total = a + b;
    let x = f64::from(draw(total + 1.0, rng)?);
    Ok([x, total - x])
}

/// Array.from({length:n}) uses ToLength, unlike new Array(n). Fractions <=1,
/// negatives and NaN can therefore produce an empty result without an RNG call.
pub fn fisher_yates(n: f64, rng: &mut Rng) -> Result<Vec<usize>, WeightsError> {
    let length = if n.is_nan() || n <= 0.0 {
        0.0
    } else {
        n.floor()
    };
    if length > u32::MAX as f64 {
        return Err(error(ErrorKind::ArrayLength, "Invalid array length"));
    }
    let mut indices = allocate(length as usize)?;
    indices.extend(0..length as usize);
    let mut index = n - 1.0;
    while index > 0.0 {
        let j = draw(index + 1.0, rng)? as usize;
        indices.swap(index as usize, j);
        index -= 1.0;
    }
    Ok(indices)
}

/// Keeps the source's numeric loop: finite positive fractional pass counts run
/// ceil(passes) iterations; negative/NaN counts run none. Valid application input
/// is integer 0..100000. +Infinity is nonterminating in the source and here.
pub fn apply_diversity_passes(
    weights: &[f64],
    passes: f64,
    rng: &mut Rng,
) -> Result<Vec<f64>, WeightsError> {
    let mut result = weights.to_vec();
    let mut pass = 0.0;
    while pass < passes {
        if tournamentai_execution_control::cancelled() {
            return Err(error(ErrorKind::Allocation, "execution interrupted"));
        }
        let order = fisher_yates(result.len() as f64, rng)?;
        for &[i, j] in order.as_chunks::<2>().0 {
            let [a, b] = redistribute_pair(result[i], result[j], rng)?;
            result[i] = a;
            result[j] = b;
        }
        pass += 1.0;
    }
    Ok(result)
}

/// Hamilton normalization in the exact JavaScript evaluation order. The source
/// guarantees exact integer products for supported sizes (<2^53); keeping f64
/// also preserves its numeric validation and signed-zero behavior.
pub fn normalize_integer_weights(
    weights: &[f64],
    target: Option<f64>,
) -> Result<Vec<f64>, WeightsError> {
    let target = target.unwrap_or(weights.len() as f64);
    if !integer(target) || target < 0.0 {
        return Err(error(
            ErrorKind::Target,
            format!(
                "normalizeIntegerWeights: target must be a nonnegative integer, got {}.",
                number(target)
            ),
        ));
    }
    let n = weights.len();
    if n == 0 {
        return if target > 0.0 {
            Err(error(
                ErrorKind::EmptyArray,
                format!(
                    "normalizeIntegerWeights: cannot normalize an empty weight array to total {}.",
                    number(target)
                ),
            ))
        } else {
            Ok(vec![])
        };
    }
    for (index, &weight) in weights.iter().enumerate() {
        if !integer(weight) || weight < 0.0 {
            return Err(error(ErrorKind::Weight {index},format!("normalizeIntegerWeights: weight[{index}] must be a nonnegative integer, got {}.",number(weight))));
        }
    }
    let mut sum = 0.0;
    for weight in weights {
        sum += weight;
    }
    if sum == 0.0 {
        return Err(error(ErrorKind::ZeroTotal,format!("normalizeIntegerWeights: weight array totals 0 (target {}); a valid weight array always totals N>0 — refusing to reset it to neutral.",number(target))));
    }
    if sum == target {
        return Ok(weights.to_vec());
    }
    let mut out = allocate(n)?;
    let mut remainders = allocate(n)?;
    let mut used = 0.0;
    for &weight in weights {
        let product = weight * target;
        let floor = (product / sum).floor();
        out.push(floor);
        remainders.push(product - floor * sum);
        used += floor;
    }
    let mut order: Vec<_> = (0..n).collect();
    order.sort_by(|&a, &b| {
        (remainders[b] - remainders[a])
            .partial_cmp(&0.0)
            .unwrap_or(Ordering::Equal)
            .then_with(|| a.cmp(&b))
    });
    // In the supported domain remaining is an integer smaller than n. Matching
    // indexed Array results is sufficient; Rust has no JS expando properties.
    let remaining = target - used;
    for (rank, index) in order.into_iter().enumerate() {
        if (rank as f64).partial_cmp(&remaining) != Some(Ordering::Less) {
            break;
        }
        out[index] += 1.0;
    }
    Ok(out)
}

/// Represents the unknown-element check performed by Number.isInteger, without
/// coercing strings/null/bools/objects into numbers. None represents a non-array.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WeightValue {
    Number(f64),
    Other,
}

pub fn validate_weights(weights: Option<&[WeightValue]>, n: f64, label: &str) -> Option<String> {
    let Some(weights) = weights.filter(|weights| weights.len() as f64 == n) else {
        return Some(format!("{label} must have {} weights.", number(n)));
    };
    let mut sum = 0.0;
    for weight in weights {
        let WeightValue::Number(value) = weight else {
            return Some(format!("{label} weights must be nonnegative integers."));
        };
        if !integer(*value) || *value < 0.0 {
            return Some(format!("{label} weights must be nonnegative integers."));
        }
        sum += value;
    }
    if sum == n {
        None
    } else {
        Some(format!(
            "{label} weights must total {}, got {}.",
            number(n),
            number(sum)
        ))
    }
}

pub fn validate_numeric_weights(weights: &[f64], n: f64, label: &str) -> Option<String> {
    let values: Vec<_> = weights.iter().copied().map(WeightValue::Number).collect();
    validate_weights(Some(&values), n, label)
}

/// Calls uniformInt(N) for EVERY position, even weight 0/N. Empty input calls
/// nothing; for N=1 the verified RNG itself consumes no word. Output is ascending.
pub fn triggers(snapshot: &[f64], rng: &mut Rng) -> Result<Vec<usize>, WeightsError> {
    let mut fired = Vec::new();
    let n = snapshot.len() as f64;
    for (index, &weight) in snapshot.iter().enumerate() {
        if f64::from(draw(n, rng)?) < weight {
            fired.push(index);
        }
    }
    Ok(fired)
}
