//! Pure gen0-v2 Player creation. No global RNG, execution, inheritance or I/O.
#![forbid(unsafe_code)]

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{error::Error, fmt};
use tournamentai_felt_v1::{felt_num, is_valid_instruction, source_count};
pub use tournamentai_felt_v1::{Instruction, Racket, Shape};
use tournamentai_initialization_v1::{band_index, InitializationProfile};
use tournamentai_random_v1::{stream, Rng};
use tournamentai_weights_v1::{
    apply_diversity_passes, neutral_weights, validate_weights, WeightValue,
};

pub const POPULATION_VERSION: &str = "gen0-v2";
pub const MUTATION_ARRAYS: [&str; 3] = ["racketSwap", "racketReplace", "dnaRedistribute"];
pub const PURPOSES: [&str; 7] = [
    "instructions",
    "constants",
    "variables",
    "diversity/dna",
    "diversity/mutation/racketSwap",
    "diversity/mutation/racketReplace",
    "diversity/mutation/dnaRedistribute",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerError(pub String);
impl fmt::Display for PlayerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl Error for PlayerError {}
fn error(e: impl fmt::Display) -> PlayerError {
    PlayerError(e.to_string())
}
fn number(x: f64) -> String {
    ryu_js::Buffer::new().format(x).to_owned()
}

#[derive(Debug, Clone)]
pub struct BirthSpec {
    // Compatibility envelopes are retained but never sampled by gen0-v2.
    pub constant_min: f64,
    pub constant_max: f64,
    pub variable_min: f64,
    pub variable_max: f64,
    pub diversity_passes: f64,
    pub initialization: InitializationProfile,
}
#[derive(Debug, Clone, PartialEq)]
pub struct Mutation {
    pub racket_swap: Vec<f64>,
    pub racket_replace: Vec<f64>,
    pub dna_redistribute: Vec<f64>,
}
#[derive(Debug, Clone, PartialEq)]
pub struct Player {
    pub racket: Racket,
    pub dna: Vec<f64>,
    pub mutation: Mutation,
}

/// Observation only: taking state snapshots does not advance any stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamTrace {
    pub path: String,
    pub initial_state: [u32; 4],
    pub final_state: [u32; 4],
}
#[derive(Debug, Clone, PartialEq)]
pub struct Creation {
    pub player: Player,
    pub streams: Vec<StreamTrace>,
}

pub fn structural_count(s: Shape) -> usize {
    s.code_lines + s.constants + s.variables
}
#[derive(Debug, Clone, PartialEq)]
pub struct Position {
    pub kind: &'static str,
    pub offset: f64,
    pub group_start: usize,
    pub group_size: usize,
}
pub fn position_kind(s: Shape, i: f64) -> Position {
    if i < s.code_lines as f64 {
        Position {
            kind: "instruction",
            offset: i,
            group_start: 0,
            group_size: s.code_lines,
        }
    } else if i < (s.code_lines + s.constants) as f64 {
        Position {
            kind: "constant",
            offset: i - s.code_lines as f64,
            group_start: s.code_lines,
            group_size: s.constants,
        }
    } else {
        Position {
            kind: "variable",
            offset: i - s.code_lines as f64 - s.constants as f64,
            group_start: s.code_lines + s.constants,
            group_size: s.variables,
        }
    }
}
pub fn initial_path(player_index: f64, purpose: &str) -> String {
    format!("initial/player/{}/{purpose}", number(player_index))
}

fn draw(n: f64, rng: &mut Rng) -> Result<u32, PlayerError> {
    rng.uniform_int_number(n).map_err(|_| {
        error(format!(
            "uniformInt bound must be an integer in 1..2^32, got {}.",
            number(n)
        ))
    })
}
pub fn generate_instruction(s: Shape, rng: &mut Rng) -> Result<Instruction, PlayerError> {
    if tournamentai_execution_control::cancelled() {
        return Err(error("execution interrupted"));
    }
    let dst = draw(s.variables as f64, rng)? as usize;
    let op = draw(8., rng)? as u8;
    let count = source_count(s).map_err(error)? as f64;
    let a = draw(count, rng)? as usize;
    let b = draw(count, rng)? as usize;
    Ok(Instruction { op, dst, a, b })
}
pub fn uniform_felt(min: f64, max: f64, rng: &mut Rng) -> Result<f64, PlayerError> {
    if tournamentai_execution_control::cancelled() {
        return Err(error("execution interrupted"));
    }
    let lo = felt_num(min);
    let hi = felt_num(max);
    if lo > hi {
        return Err(error("Range minimum must be ≤ maximum."));
    }
    let width = hi - lo;
    let scaled = rng.unit53() * width;
    let x = lo + scaled;
    Ok(felt_num(x.max(lo).min(hi)))
}
fn observed<T>(
    seed: &str,
    index: f64,
    purpose: &str,
    trace: &mut Vec<StreamTrace>,
    f: impl FnOnce(&mut Rng) -> Result<T, PlayerError>,
) -> Result<T, PlayerError> {
    let path = initial_path(index, purpose);
    let mut rng = stream(seed, &path).map_err(error)?;
    let initial_state = rng.state();
    let value = f(&mut rng)?;
    trace.push(StreamTrace {
        path,
        initial_state,
        final_state: rng.state(),
    });
    Ok(value)
}
pub fn create_initial_player(
    s: Shape,
    birth: &BirthSpec,
    seed: &str,
    index: f64,
) -> Result<Player, PlayerError> {
    Ok(create_initial_player_with_trace(s, birth, seed, index)?.player)
}
pub fn create_initial_player_with_trace(
    s: Shape,
    birth: &BirthSpec,
    seed: &str,
    index: f64,
) -> Result<Creation, PlayerError> {
    if !index.is_finite() || index.fract() != 0. || index < 0. {
        return Err(error("playerIndex must be a nonnegative integer."));
    }
    // Reference creates all three streams before looking up bands.
    let mut ri = stream(seed, &initial_path(index, "instructions")).map_err(error)?;
    let mut rc = stream(seed, &initial_path(index, "constants")).map_err(error)?;
    let mut rv = stream(seed, &initial_path(index, "variables")).map_err(error)?;
    let n = structural_count(s);
    let cb = band_index(&birth.initialization.constants, s.constants as f64).map_err(error)?;
    let vb = band_index(&birth.initialization.variables, s.variables as f64).map_err(error)?;
    let mut streams = Vec::with_capacity(7);
    let before = ri.state();
    let instructions = (0..s.code_lines)
        .map(|_| generate_instruction(s, &mut ri))
        .collect::<Result<Vec<_>, _>>()?;
    streams.push(StreamTrace {
        path: initial_path(index, "instructions"),
        initial_state: before,
        final_state: ri.state(),
    });
    let before = rc.state();
    let constants = cb
        .into_iter()
        .map(|b| uniform_felt(b.min, b.max, &mut rc))
        .collect::<Result<Vec<_>, _>>()?;
    streams.push(StreamTrace {
        path: initial_path(index, "constants"),
        initial_state: before,
        final_state: rc.state(),
    });
    let before = rv.state();
    let variables = vb
        .into_iter()
        .map(|b| uniform_felt(b.min, b.max, &mut rv))
        .collect::<Result<Vec<_>, _>>()?;
    streams.push(StreamTrace {
        path: initial_path(index, "variables"),
        initial_state: before,
        final_state: rv.state(),
    });
    let mut weights = |purpose| {
        observed(seed, index, purpose, &mut streams, |rng| {
            let neutral = neutral_weights(n as f64).map_err(error)?;
            apply_diversity_passes(&neutral, birth.diversity_passes, rng).map_err(error)
        })
    };
    let dna = weights("diversity/dna")?;
    let racket_swap = weights("diversity/mutation/racketSwap")?;
    let racket_replace = weights("diversity/mutation/racketReplace")?;
    let dna_redistribute = weights("diversity/mutation/dnaRedistribute")?;
    let player = Player {
        racket: Racket {
            instructions,
            constants,
            variables,
        },
        dna,
        mutation: Mutation {
            racket_swap,
            racket_replace,
            dna_redistribute,
        },
    };
    assert_player(&player, s)?;
    Ok(Creation { player, streams })
}

pub fn player_to_value(p: &Player) -> Value {
    json!({"racket":{"instructions":p.racket.instructions.iter().map(|i|json!({"op":i.op,"dst":i.dst,"a":i.a,"b":i.b})).collect::<Vec<_>>(),"constants":p.racket.constants,"variables":p.racket.variables},"dna":p.dna,"mutation":{"racketSwap":p.mutation.racket_swap,"racketReplace":p.mutation.racket_replace,"dnaRedistribute":p.mutation.dna_redistribute}})
}
fn index_value(v: &Value) -> Option<usize> {
    let x = v.as_f64()?;
    (x.is_finite() && x >= 0. && x.fract() == 0. && x < usize::MAX as f64).then_some(x as usize)
}
fn instruction_value(v: &Value) -> Option<Instruction> {
    if !v.is_object() {
        return None;
    }
    let op = index_value(&v["op"])?;
    if op > u8::MAX as usize {
        return None;
    }
    Some(Instruction {
        op: op as u8,
        dst: index_value(&v["dst"])?,
        a: index_value(&v["a"])?,
        b: index_value(&v["b"])?,
    })
}
fn is_felt_value(v: &Value) -> bool {
    v.as_f64()
        .is_some_and(|x| felt_num(x).to_bits() == x.to_bits())
}
pub fn validate_player_value(p: &Value, s: Shape) -> Vec<String> {
    let r = &p["racket"];
    let (Some(instructions), Some(constants), Some(variables)) = (
        r["instructions"].as_array(),
        r["constants"].as_array(),
        r["variables"].as_array(),
    ) else {
        return vec!["Player has no valid Racket.".into()];
    };
    let mut errs = Vec::new();
    if instructions.len() != s.code_lines {
        errs.push(format!("Racket must have {} instructions.", s.code_lines));
    }
    if constants.len() != s.constants {
        errs.push(format!("Racket must have {} Constants.", s.constants));
    }
    if variables.len() != s.variables {
        errs.push(format!("Racket must have {} Variable starts.", s.variables));
    }
    if instructions
        .iter()
        .any(|i| instruction_value(i).is_none_or(|i| !is_valid_instruction(i, s)))
    {
        errs.push("Racket has an invalid Felt instruction.".into());
    }
    if constants.iter().any(|v| !is_felt_value(v)) {
        errs.push("Constants must be normalized Felt float32 numbers.".into());
    }
    if variables.iter().any(|v| !is_felt_value(v)) {
        errs.push("Variable starts must be normalized Felt float32 numbers.".into());
    }
    let n = structural_count(s) as f64;
    for (v, label) in std::iter::once((&p["dna"], "DNA".to_owned())).chain(
        MUTATION_ARRAYS
            .iter()
            .map(|m| (&p["mutation"][*m], format!("Mutation.{m}"))),
    ) {
        let weights = v.as_array().map(|xs| {
            xs.iter()
                .map(|x| {
                    x.as_f64()
                        .map(WeightValue::Number)
                        .unwrap_or(WeightValue::Other)
                })
                .collect::<Vec<_>>()
        });
        if let Some(e) = validate_weights(weights.as_deref(), n, &label) {
            errs.push(e);
        }
    }
    errs
}
pub fn validate_player(p: &Player, s: Shape) -> Vec<String> {
    // The typed representation cannot have missing/object-typed fields. Keep
    // the wire validator's order and messages without constructing a JSON tree.
    let mut errs = Vec::new();
    if p.racket.instructions.len() != s.code_lines {
        errs.push(format!("Racket must have {} instructions.", s.code_lines));
    }
    if p.racket.constants.len() != s.constants {
        errs.push(format!("Racket must have {} Constants.", s.constants));
    }
    if p.racket.variables.len() != s.variables {
        errs.push(format!("Racket must have {} Variable starts.", s.variables));
    }
    if p.racket.instructions.iter().any(|i| {
        // The former JSON projection widened usize indices to JS Numbers.
        // Preserve its boundary behavior even for corrupt >2^53 indices.
        let project = |n: usize| {
            let x = n as f64;
            (x < usize::MAX as f64).then_some(x as usize)
        };
        match (project(i.dst), project(i.a), project(i.b)) {
            (Some(dst), Some(a), Some(b)) => !is_valid_instruction(
                Instruction {
                    op: i.op,
                    dst,
                    a,
                    b,
                },
                s,
            ),
            _ => true,
        }
    }) {
        errs.push("Racket has an invalid Felt instruction.".into());
    }
    if p.racket
        .constants
        .iter()
        .any(|x| felt_num(*x).to_bits() != x.to_bits())
    {
        errs.push("Constants must be normalized Felt float32 numbers.".into());
    }
    if p.racket
        .variables
        .iter()
        .any(|x| felt_num(*x).to_bits() != x.to_bits())
    {
        errs.push("Variable starts must be normalized Felt float32 numbers.".into());
    }
    let n = structural_count(s) as f64;
    for (xs, label) in [
        (&p.dna, "DNA"),
        (&p.mutation.racket_swap, "Mutation.racketSwap"),
        (&p.mutation.racket_replace, "Mutation.racketReplace"),
        (&p.mutation.dna_redistribute, "Mutation.dnaRedistribute"),
    ] {
        if xs.len() as f64 != n {
            errs.push(format!("{label} must have {} weights.", number(n)));
            continue;
        }
        if xs
            .iter()
            .any(|x| !x.is_finite() || x.fract() != 0. || *x < 0.)
        {
            errs.push(format!("{label} weights must be nonnegative integers."));
            continue;
        }
        let mut sum = 0.;
        for x in xs {
            sum += x;
        }
        if sum != n {
            errs.push(format!(
                "{label} weights must total {}, got {}.",
                number(n),
                number(sum)
            ));
        }
    }
    errs
}
pub fn assert_player(p: &Player, s: Shape) -> Result<&Player, PlayerError> {
    let errs = validate_player(p, s);
    if errs.is_empty() {
        Ok(p)
    } else {
        Err(error(format!("Invalid Player: {}", errs.join(" "))))
    }
}
pub fn player_from_value(v: &Value, s: Shape) -> Result<Player, PlayerError> {
    let errs = validate_player_value(v, s);
    if !errs.is_empty() {
        return Err(error(format!("Invalid Player: {}", errs.join(" "))));
    }
    let xs = |a: &Value| {
        a.as_array()
            .unwrap()
            .iter()
            .map(|n| n.as_f64().unwrap())
            .collect::<Vec<_>>()
    };
    Ok(Player {
        racket: Racket {
            instructions: v["racket"]["instructions"]
                .as_array()
                .unwrap()
                .iter()
                .map(|i| instruction_value(i).unwrap())
                .collect(),
            constants: xs(&v["racket"]["constants"]),
            variables: xs(&v["racket"]["variables"]),
        },
        dna: xs(&v["dna"]),
        mutation: Mutation {
            racket_swap: xs(&v["mutation"]["racketSwap"]),
            racket_replace: xs(&v["mutation"]["racketReplace"]),
            dna_redistribute: xs(&v["mutation"]["dnaRedistribute"]),
        },
    })
}

fn numeric_array(xs: &[f64]) -> String {
    format!(
        "[{}]",
        xs.iter()
            .map(|&x| if x.is_finite() {
                number(x)
            } else {
                "null".into()
            })
            .collect::<Vec<_>>()
            .join(",")
    )
}
/// Exact JSON.stringify of the seven reference arrays. f32 values are formatted
/// as their widened JS Number, never using a shorter f32-only representation.
pub fn canonical_player(p: &Player) -> String {
    let instructions = format!(
        "[{}]",
        p.racket
            .instructions
            .iter()
            .map(|i| format!("[{},{},{},{}]", i.op, i.dst, i.a, i.b))
            .collect::<Vec<_>>()
            .join(",")
    );
    format!(
        "[{},{},{},{},{},{},{}]",
        instructions,
        numeric_array(&p.racket.constants),
        numeric_array(&p.racket.variables),
        numeric_array(&p.dna),
        numeric_array(&p.mutation.racket_swap),
        numeric_array(&p.mutation.racket_replace),
        numeric_array(&p.mutation.dna_redistribute)
    )
}
pub fn sha256(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.as_bytes()))
}
pub fn player_fingerprint(p: &Player) -> String {
    sha256(&canonical_player(p))
}
pub fn fingerprint_start(s: Shape, seed: &str, player_count: f64) -> String {
    sha256(&format!(
        "{POPULATION_VERSION}|{seed}|{}|{},{},{}",
        number(player_count),
        s.code_lines,
        s.constants,
        s.variables
    ))
}
pub fn fingerprint_step(prev: &str, index: f64, p: &Player) -> String {
    sha256(&format!("{prev}|{}|{}", number(index), canonical_player(p)))
}
