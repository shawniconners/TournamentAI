//! Felt v1, matching the imported JavaScript reference's number and shot semantics.
//! Values are exposed as f64 because JavaScript numbers are doubles. Every Felt
//! boundary/result is rounded to f32 and widened losslessly back to f64.
//! This crate never commits Player state; successful output belongs to the caller.
#![forbid(unsafe_code)]

use std::{error::Error, fmt};

pub const LANGUAGE_ID: &str = "felt-v1";
pub const BALL_VISIBLE: usize = 99;
pub const FIRST_PREVIOUS_SHOT: f64 = 0.0;
pub const FLOAT32_MAX: f64 = f32::MAX as f64;
pub const FLOAT32_MIN_NORMAL: f64 = f32::MIN_POSITIVE as f64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Op {
    Add = 0,
    Sub = 1,
    Mul = 2,
    Div = 3,
    Min = 4,
    Max = 5,
    Lt = 6,
    Eq = 7,
}

impl TryFrom<u8> for Op {
    type Error = FeltError;
    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::Add),
            1 => Ok(Self::Sub),
            2 => Ok(Self::Mul),
            3 => Ok(Self::Div),
            4 => Ok(Self::Min),
            5 => Ok(Self::Max),
            6 => Ok(Self::Lt),
            7 => Ok(Self::Eq),
            _ => Err(FeltError::UnknownOp(value)),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shape {
    pub code_lines: usize,
    pub constants: usize,
    pub variables: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Instruction {
    pub op: u8,
    pub dst: usize,
    pub a: usize,
    pub b: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Racket {
    pub instructions: Vec<Instruction>,
    pub constants: Vec<f64>,
    /// Heritable/start state; execute_felt_shot reads the separate current state.
    pub variables: Vec<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Shot {
    pub variables: Vec<f64>,
    pub shot: f64,
}
/// Caller-owned working memory. No Player state lives here; outputs remain owned
/// and only the tennis caller decides whether to commit a successful Shot.
pub struct FeltScratch {
    ball: [f64; BALL_VISIBLE],
    constants: Vec<f64>,
    variables: Vec<f64>,
}
impl Default for FeltScratch {
    fn default() -> Self {
        Self {
            ball: [0.; BALL_VISIBLE],
            constants: Vec::new(),
            variables: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FeltError {
    UnknownOp(u8),
    ShapeOverflow,
    BallLength { actual: usize },
    RacketShape,
    InvalidInstruction { index: usize },
    InvalidCurrentVariables,
    NonFiniteInputs,
    InvalidVariableCount,
    FinalVariableCount { expected: usize, actual: usize },
    NonFiniteFinalVariable { index: usize },
}

impl fmt::Display for FeltError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Felt v1: {self:?}")
    }
}
impl Error for FeltError {}

/// Math.fround first, then saturation/flush. A value just below MIN_NORMAL may
/// round UP to MIN_NORMAL and must not be flushed before that rounding occurs.
pub fn felt_num(value: f64) -> f64 {
    if value.is_nan() {
        return 0.0;
    }
    let rounded = value as f32;
    if rounded >= f32::MAX {
        FLOAT32_MAX
    } else if rounded <= -f32::MAX {
        -FLOAT32_MAX
    } else if rounded.abs() < f32::MIN_POSITIVE {
        0.0
    } else {
        f64::from(rounded)
    }
}

/// Raw operand behavior matches applyOp: inputs are NOT normalized here.
/// Shot execution normalizes inputs before resolving any source address.
pub fn apply_op(op: Op, x: f64, y: f64) -> f64 {
    match op {
        Op::Add => felt_num(x + y),
        Op::Sub => felt_num(x - y),
        Op::Mul => felt_num(x * y),
        Op::Div => {
            if y == 0.0 {
                0.0
            } else {
                felt_num(x / y)
            }
        }
        // Rust min/max skip a single NaN, unlike JavaScript Math.min/max.
        // Zero signs are immaterial here because felt_num canonicalizes either.
        Op::Min => felt_num(if x.is_nan() || y.is_nan() {
            f64::NAN
        } else {
            x.min(y)
        }),
        Op::Max => felt_num(if x.is_nan() || y.is_nan() {
            f64::NAN
        } else {
            x.max(y)
        }),
        Op::Lt => {
            if x < y {
                1.0
            } else {
                0.0
            }
        }
        Op::Eq => {
            if x == y {
                1.0
            } else {
                0.0
            }
        }
    }
}

pub fn previous_shot_address(shape: Shape) -> Result<usize, FeltError> {
    BALL_VISIBLE
        .checked_add(shape.constants)
        .and_then(|count| count.checked_add(shape.variables))
        .ok_or(FeltError::ShapeOverflow)
}

pub fn source_count(shape: Shape) -> Result<usize, FeltError> {
    previous_shot_address(shape)?
        .checked_add(1)
        .ok_or(FeltError::ShapeOverflow)
}

pub fn is_valid_instruction(instruction: Instruction, shape: Shape) -> bool {
    let Ok(count) = source_count(shape) else {
        return false;
    };
    instruction.op < 8
        && instruction.dst < shape.variables
        && instruction.a < count
        && instruction.b < count
}

/// Fresh-point convenience wrapper. It normalizes visible Ball values and
/// PreviousShot before the strict call, exactly like executeFelt in TypeScript.
pub fn execute_felt(
    racket: &Racket,
    shape: Shape,
    visible_ball: &[f64],
    previous_shot: f64,
) -> Result<Shot, FeltError> {
    let ball: Vec<_> = visible_ball.iter().copied().map(felt_num).collect();
    let current: Vec<_> = racket.variables.iter().copied().map(felt_num).collect();
    execute_felt_shot(racket, shape, &ball, felt_num(previous_shot), &current)
}

/// Pure shot execution. Neither Racket, Ball, nor caller-owned current Variables
/// can be mutated. Partial writes are private scratch and are discarded on error.
pub fn execute_felt_shot(
    racket: &Racket,
    shape: Shape,
    visible_ball: &[f64],
    previous_shot: f64,
    current_variables: &[f64],
) -> Result<Shot, FeltError> {
    let mut scratch = FeltScratch::default();
    let shot = execute_into(
        racket,
        shape,
        visible_ball,
        previous_shot,
        current_variables,
        &mut scratch,
    )?;
    Ok(Shot {
        variables: scratch.variables,
        shot,
    })
}
/// Same checked execution with reusable normalization buffers. The returned
/// Variables are owned, so a later execution cannot overwrite an earlier Shot.
pub fn execute_felt_shot_reusing(
    racket: &Racket,
    shape: Shape,
    visible_ball: &[f64],
    previous_shot: f64,
    current_variables: &[f64],
    scratch: &mut FeltScratch,
) -> Result<Shot, FeltError> {
    let shot = execute_into(
        racket,
        shape,
        visible_ball,
        previous_shot,
        current_variables,
        scratch,
    )?;
    Ok(Shot {
        variables: scratch.variables.clone(),
        shot,
    })
}
fn execute_into(
    racket: &Racket,
    shape: Shape,
    visible_ball: &[f64],
    previous_shot: f64,
    current_variables: &[f64],
    scratch: &mut FeltScratch,
) -> Result<f64, FeltError> {
    if visible_ball.len() != BALL_VISIBLE {
        return Err(FeltError::BallLength {
            actual: visible_ball.len(),
        });
    }
    if racket.instructions.len() != shape.code_lines
        || racket.constants.len() != shape.constants
        || racket.variables.len() != shape.variables
    {
        return Err(FeltError::RacketShape);
    }
    let previous_address = previous_shot_address(shape)?;
    source_count(shape)?;
    for (index, instruction) in racket.instructions.iter().enumerate() {
        if !is_valid_instruction(*instruction, shape) {
            return Err(FeltError::InvalidInstruction { index });
        }
    }
    if current_variables.len() != shape.variables
        || current_variables.iter().any(|value| !value.is_finite())
    {
        return Err(FeltError::InvalidCurrentVariables);
    }
    if visible_ball
        .iter()
        .chain(&racket.constants)
        .chain(&racket.variables)
        .any(|value| !value.is_finite())
        || !previous_shot.is_finite()
    {
        return Err(FeltError::NonFiniteInputs);
    }
    for (out, value) in scratch.ball.iter_mut().zip(visible_ball) {
        *out = felt_num(*value);
    }
    scratch.constants.clear();
    scratch
        .constants
        .extend(racket.constants.iter().copied().map(felt_num));
    scratch.variables.clear();
    scratch
        .variables
        .extend(current_variables.iter().copied().map(felt_num));
    let ball = &scratch.ball;
    let constants = &scratch.constants;
    let variables = &mut scratch.variables;
    let previous = felt_num(previous_shot);
    let variable_base = BALL_VISIBLE + shape.constants;
    for instruction in &racket.instructions {
        let read = |address: usize| {
            if address < BALL_VISIBLE {
                ball[address]
            } else if address < variable_base {
                constants[address - BALL_VISIBLE]
            } else if address < previous_address {
                variables[address - variable_base]
            } else {
                previous
            }
        };
        let result = apply_op(
            Op::try_from(instruction.op)?,
            read(instruction.a),
            read(instruction.b),
        );
        variables[instruction.dst] = result;
    }
    final_shot(variables, shape.variables)
}

/// Fixed left-to-right f64 accumulation; no f32 reduction, FMA or reassociation.
/// This helper checks finite values but does not normalize each input itself.
pub fn final_shot(variables: &[f64], expected_count: usize) -> Result<f64, FeltError> {
    if expected_count == 0 {
        return Err(FeltError::InvalidVariableCount);
    }
    if variables.len() != expected_count {
        return Err(FeltError::FinalVariableCount {
            expected: expected_count,
            actual: variables.len(),
        });
    }
    let mut sum = 0.0_f64;
    for (index, value) in variables.iter().enumerate() {
        if !value.is_finite() {
            return Err(FeltError::NonFiniteFinalVariable { index });
        }
        sum += value;
    }
    Ok(felt_num(sum / expected_count as f64))
}
