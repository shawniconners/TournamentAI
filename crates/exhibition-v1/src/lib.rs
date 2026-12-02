//! Independent-Ball evaluation. No I/O, mutable Player state, fitting or selection.
#![forbid(unsafe_code)]
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tournamentai_felt_v1::{execute_felt, felt_num};
use tournamentai_gen0_v2::{
    create_initial_player, player_from_value, validate_player, BirthSpec, Player, Shape,
};

pub const VERSION: &str = "native-exhibition-v1";
pub const BASELINE_VERSION: &str = "exhibition-baselines-v1";
pub const METRIC_VERSION: &str = "absolute-error-v1";
pub const COMPARISON_VERSION: &str = "paired-descriptive-v1";
pub const REFERENCES: [&str; 5] = [
    "original/0",
    "original/1",
    "lastValue",
    "visibleMean",
    "linearExtrapolation",
];
pub type Result<T> = std::result::Result<T, &'static str>;

pub fn canonical(v: &Value) -> String {
    match v {
        Value::Array(a) => format!(
            "[{}]",
            a.iter().map(canonical).collect::<Vec<_>>().join(",")
        ),
        Value::Object(o) => {
            let mut keys: Vec<_> = o.keys().collect();
            keys.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
            format!(
                "{{{}}}",
                keys.iter()
                    .map(|k| format!(
                        "{}:{}",
                        serde_json::to_string(k).unwrap(),
                        canonical(&o[*k])
                    ))
                    .collect::<Vec<_>>()
                    .join(",")
            )
        }
        Value::Number(n) => ryu_js::Buffer::new().format(n.as_f64().unwrap()).to_owned(),
        _ => serde_json::to_string(v).unwrap(),
    }
}
pub fn fingerprint(v: &Value) -> String {
    format!("{:x}", Sha256::digest(canonical(v).as_bytes()))
}
pub fn shape(v: &Value) -> Result<Shape> {
    Ok(Shape {
        code_lines: v["codeLines"]
            .as_u64()
            .ok_or("evaluation_shape")?
            .try_into()
            .map_err(|_| "evaluation_shape")?,
        constants: v["constants"]
            .as_u64()
            .ok_or("evaluation_shape")?
            .try_into()
            .map_err(|_| "evaluation_shape")?,
        variables: v["variables"]
            .as_u64()
            .ok_or("evaluation_shape")?
            .try_into()
            .map_err(|_| "evaluation_shape")?,
    })
}
pub fn birth(v: &Value) -> Result<BirthSpec> {
    let n = |k: &str| {
        v[k].as_f64()
            .filter(|x| x.is_finite())
            .ok_or("evaluation_birth")
    };
    Ok(BirthSpec {
        constant_min: n("constantMin")?,
        constant_max: n("constantMax")?,
        variable_min: n("variableMin")?,
        variable_max: n("variableMax")?,
        diversity_passes: n("diversityPasses")?,
        initialization: serde_json::from_value(v["initialization"].clone())
            .map_err(|_| "evaluation_birth")?,
    })
}
/// Uses the archived birth profile and seed, never the evaluation Hopper's scale.
pub fn originals(s: Shape, b: &Value, seed: &str) -> Result<[Player; 2]> {
    let spec = birth(b)?;
    tournamentai_initialization_v1::assert_initialization_profile(
        &b["initialization"],
        tournamentai_initialization_v1::Shape {
            constants: s.constants as f64,
            variables: s.variables as f64,
        },
    )
    .map_err(|_| "evaluation_birth")?;
    Ok([
        create_initial_player(s, &spec, seed, 0.).map_err(|_| "evaluation_gen0")?,
        create_initial_player(s, &spec, seed, 1.).map_err(|_| "evaluation_gen0")?,
    ])
}
pub fn baseline_predictions(visible: &[f64]) -> Result<[f64; 3]> {
    if visible.len() != 99 || visible.iter().any(|x| !x.is_finite()) {
        return Err("evaluation_ball");
    }
    let v: Vec<_> = visible.iter().copied().map(felt_num).collect();
    let mut sum = 0.;
    for x in &v {
        sum += x;
    }
    Ok([
        felt_num(v[98]),
        felt_num(sum / 99.),
        felt_num(v[98] + (v[98] - v[97])),
    ])
}
#[derive(Clone, Copy, Debug)]
pub struct ErrorScore {
    pub prediction: f64,
    pub absolute_error: f64,
    pub squared_error: f64,
    pub exact_hit: bool,
}
fn error_score(prediction: f64, target: f64) -> ErrorScore {
    let absolute_error = (prediction - target).abs();
    ErrorScore {
        prediction,
        absolute_error,
        squared_error: absolute_error * absolute_error,
        exact_hit: prediction == target,
    }
}
pub fn evaluate_ball(p: &Player, s: Shape, values: &[f64]) -> Result<ErrorScore> {
    if values.len() != 100 || values.iter().any(|x| !x.is_finite()) {
        return Err("evaluation_ball");
    }
    // execute_felt copies the frozen Variables. No write-back occurs here.
    let execution =
        execute_felt(&p.racket, s, &values[..99], 0.).map_err(|_| "evaluation_execution")?;
    if !execution.shot.is_finite() || execution.variables.iter().any(|v| !v.is_finite()) {
        return Err("evaluation_nonfinite");
    }
    Ok(error_score(execution.shot, felt_num(values[99])))
}
#[derive(Default, Clone, Copy)]
struct Accumulator {
    count: u64,
    absolute_sum: f64,
    squared_sum: f64,
    exact_hits: u64,
}
impl Accumulator {
    fn add(&mut self, e: ErrorScore) {
        self.count += 1;
        self.absolute_sum += e.absolute_error;
        self.squared_sum += e.squared_error;
        if e.exact_hit {
            self.exact_hits += 1;
        }
    }
    fn metrics(self) -> Result<Metrics> {
        if self.count == 0 {
            return Err("evaluation_empty");
        }
        let m = Metrics {
            count: self.count,
            mae: self.absolute_sum / self.count as f64,
            rmse: (self.squared_sum / self.count as f64).sqrt(),
            exact_hits: self.exact_hits,
        };
        if !m.mae.is_finite() || !m.rmse.is_finite() {
            return Err("evaluation_nonfinite");
        }
        Ok(m)
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Metrics {
    pub count: u64,
    pub mae: f64,
    pub rmse: f64,
    pub exact_hits: u64,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reference {
    pub name: String,
    pub metrics: Metrics,
    pub wins: u64,
    pub ties: u64,
    pub losses: u64,
    pub mae_improvement_pct: Option<f64>,
    pub rmse_improvement_pct: Option<f64>,
    pub mean_paired_absolute_error_difference: f64,
    pub mean_paired_squared_error_difference: f64,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub total_balls: u64,
    pub champion: Metrics,
    pub references: Vec<Reference>,
}
pub fn improvement(champion: f64, reference: f64) -> Option<f64> {
    if reference == 0. {
        None
    } else {
        Some(((reference - champion) / reference) * 100.)
    }
}
/// O(1) scoring memory in Ball count. The caller supplies the complete fixed order.
pub fn score(
    champion: &Player,
    originals: &[Player; 2],
    s: Shape,
    balls: &[Vec<f64>],
) -> Result<Summary> {
    for p in [champion, &originals[0], &originals[1]] {
        if !validate_player(p, s).is_empty() {
            return Err("evaluation_player");
        }
    }
    let mut total = Accumulator::default();
    let mut refs = [Accumulator::default(); 5];
    let mut counts = [[0u64; 3]; 5];
    let mut differences = [[0.; 2]; 5];
    for values in balls {
        let e = evaluate_ball(champion, s, values)?;
        let target = felt_num(values[99]);
        let b = baseline_predictions(&values[..99])?;
        let evaluations = [
            evaluate_ball(&originals[0], s, values)?,
            evaluate_ball(&originals[1], s, values)?,
            error_score(b[0], target),
            error_score(b[1], target),
            error_score(b[2], target),
        ];
        total.add(e);
        for (i, r) in evaluations.into_iter().enumerate() {
            refs[i].add(r);
            let c = if e.absolute_error < r.absolute_error {
                0
            } else if e.absolute_error == r.absolute_error {
                1
            } else {
                2
            };
            counts[i][c] += 1;
            differences[i][0] += e.absolute_error - r.absolute_error;
            differences[i][1] += e.squared_error - r.squared_error;
        }
    }
    let champion = total.metrics()?;
    let mut references = Vec::new();
    for i in 0..5 {
        let m = refs[i].metrics()?;
        references.push(Reference {
            name: REFERENCES[i].into(),
            mae_improvement_pct: improvement(champion.mae, m.mae),
            rmse_improvement_pct: improvement(champion.rmse, m.rmse),
            metrics: m,
            wins: counts[i][0],
            ties: counts[i][1],
            losses: counts[i][2],
            mean_paired_absolute_error_difference: differences[i][0] / total.count as f64,
            mean_paired_squared_error_difference: differences[i][1] / total.count as f64,
        });
    }
    Ok(Summary {
        total_balls: total.count,
        champion,
        references,
    })
}
/// Strict JSON harness also used by the contained native worker. No traces escape.
pub fn score_value(v: &Value) -> Result<Value> {
    let s = shape(&v["shape"])?;
    let champion = player_from_value(&v["champion"], s).map_err(|_| "evaluation_player")?;
    let controls = if let Some(a) = v["originals"].as_array() {
        if a.len() != 2 {
            return Err("evaluation_controls");
        }
        [
            player_from_value(&a[0], s).map_err(|_| "evaluation_player")?,
            player_from_value(&a[1], s).map_err(|_| "evaluation_player")?,
        ]
    } else {
        originals(s, &v["birth"], v["seed"].as_str().ok_or("evaluation_seed")?)?
    };
    let balls = v["balls"]
        .as_array()
        .ok_or("evaluation_ball")?
        .iter()
        .map(|b| {
            if b["stage"] != "exhibition" {
                return Err("evaluation_stage");
            }
            serde_json::from_value::<Vec<f64>>(b["values"].clone()).map_err(|_| "evaluation_ball")
        })
        .collect::<Result<Vec<_>>>()?;
    serde_json::to_value(score(&champion, &controls, s, &balls)?).map_err(|_| "evaluation_encoding")
}
pub fn conventions() -> Value {
    json!({"evaluationVersion":VERSION,"baselineVersion":BASELINE_VERSION,"metricVersion":METRIC_VERSION,"comparisonVersion":COMPARISON_VERSION,"state":"Each Ball starts with frozen post-Championship Variables and PreviousShot zero; discard temporary Variables.","normalization":"Existing felt-v1: float32 rounding, saturation, subnormal/negative-zero flush. Target and predictions normalized identically.","arithmetic":"Binary64 errors and squared errors; left-to-right sums in archived Ball order; MAE=sum(abs(error))/count; RMSE=sqrt(sum(error^2)/count). Canonical ECMAScript number formatting.","units":"MAE/RMSE are in the declared prepared target units after Felt normalization, not necessarily raw-source units. Paired absolute-error difference has target units; paired squared-error difference has squared units; improvement is percent; exact hits and wins/ties/losses are counts.","pairedSign":"candidate error minus reference error; negative favors candidate. Differences averaged per Ball; separate from difference of rounded aggregate metrics.","weighting":"Every committed Ball has equal weight. Overlapping windows and serial dependence are not independent replicates.","availability":"Every baseline uses only the 99 visible observations. Target is scoring-only. Gen-0 uses archived Practice-only initialization, never heldout scale.","interpretation":"Descriptive comparisons only; no p-values, independent-observation confidence intervals, predictive-superiority or attested-source claims."})
}
