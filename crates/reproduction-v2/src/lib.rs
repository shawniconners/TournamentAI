//! Pure tai-reproduction-v2. Parents and input children are borrowed immutably.
//! Normal execution retains no RNG/event history; observation is opt-in.
#![forbid(unsafe_code)]

use std::{error::Error, fmt};
pub use tournamentai_felt_v1::Shape;
use tournamentai_felt_v1::{Instruction, Racket};
pub use tournamentai_gen0_v2::Player;
use tournamentai_gen0_v2::{
    assert_player, generate_instruction, position_kind, structural_count, uniform_felt, Mutation,
};
use tournamentai_initialization_v1::{band_at, InitializationProfile};
use tournamentai_random_v1::{stream, Rng};
use tournamentai_weights_v1::{normalize_integer_weights, redistribute_pair, triggers};

pub const REPRODUCTION_VERSION: &str = "tai-reproduction-v2";
/// Mandatory explicit version. Historical/default stream modes are not exposed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Version {
    V2,
}
/// Only the v2 input used by REPLACE. Legacy global envelopes cannot be sampled.
#[derive(Debug, Clone)]
pub struct ReproductionBirth {
    pub initialization: Option<InitializationProfile>,
}
impl From<&tournamentai_gen0_v2::BirthSpec> for ReproductionBirth {
    fn from(b: &tournamentai_gen0_v2::BirthSpec) -> Self {
        Self {
            initialization: Some(b.initialization.clone()),
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReproductionError(pub String);
impl fmt::Display for ReproductionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl Error for ReproductionError {}
fn error(e: impl fmt::Display) -> ReproductionError {
    ReproductionError(e.to_string())
}
fn missing() -> ReproductionError {
    error("Missing structural position.")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamEvent {
    Created {
        id: usize,
        path: String,
        state: [u32; 4],
    },
    Finished {
        id: usize,
        state: [u32; 4],
    },
}
pub type Observer<'a> = dyn FnMut(StreamEvent) + 'a;
struct Context<'a> {
    key: &'a str,
    observer: Option<&'a mut Observer<'a>>,
    next_id: usize,
}
impl Context<'_> {
    fn run<T>(
        &mut self,
        path: &str,
        f: impl FnOnce(&mut Rng) -> Result<T, ReproductionError>,
    ) -> Result<T, ReproductionError> {
        let mut rng = stream(self.key, path).map_err(error)?;
        let id = self.next_id;
        self.next_id += 1;
        if let Some(o) = &mut self.observer {
            o(StreamEvent::Created {
                id,
                path: path.into(),
                state: rng.state(),
            });
        }
        let result = f(&mut rng);
        if let Some(o) = &mut self.observer {
            o(StreamEvent::Finished {
                id,
                state: rng.state(),
            });
        }
        result
    }
    fn unused(&mut self, path: &str) -> Result<(), ReproductionError> {
        self.run(path, |_| Ok(()))
    }
}
#[derive(Debug, Clone, Copy)]
enum Array {
    Swap,
    Replace,
    Redistribute,
}
impl Array {
    fn name(self) -> &'static str {
        match self {
            Self::Swap => "racketSwap",
            Self::Replace => "racketReplace",
            Self::Redistribute => "dnaRedistribute",
        }
    }
    fn get(self, p: &Player) -> &[f64] {
        match self {
            Self::Swap => &p.mutation.racket_swap,
            Self::Replace => &p.mutation.racket_replace,
            Self::Redistribute => &p.mutation.dna_redistribute,
        }
    }
    fn get_mut(self, p: &mut Player) -> &mut Vec<f64> {
        match self {
            Self::Swap => &mut p.mutation.racket_swap,
            Self::Replace => &mut p.mutation.racket_replace,
            Self::Redistribute => &mut p.mutation.dna_redistribute,
        }
    }
}
const ARRAYS: [Array; 3] = [Array::Swap, Array::Replace, Array::Redistribute];
fn inherit_max(
    a: &[f64],
    b: &[f64],
    path: &str,
    ctx: &mut Context<'_>,
) -> Result<(Vec<f64>, Vec<bool>), ReproductionError> {
    // The reference creates this base stream even though all v2 ties use positions.
    ctx.unused(path)?;
    let mut values = Vec::with_capacity(a.len());
    let mut from_a = Vec::with_capacity(a.len());
    for (i, &av) in a.iter().enumerate() {
        if tournamentai_execution_control::cancelled() {
            return Err(error("execution interrupted"));
        }
        let bv = *b.get(i).ok_or_else(missing)?;
        let take_a = if av > bv {
            true
        } else if av < bv {
            false
        } else {
            ctx.run(&format!("{path}/position/{i}"), |rng| {
                Ok(rng.uniform_int(2).map_err(error)? == 0)
            })?
        };
        values.push(if take_a { av } else { bv });
        from_a.push(take_a);
    }
    Ok((values, from_a))
}
#[derive(Debug, Clone, Copy)]
enum Element {
    Instruction(Instruction),
    Number(f64),
}
fn get(p: &Player, s: Shape, i: usize) -> Result<Element, ReproductionError> {
    let k = position_kind(s, i as f64);
    let j = k.offset as usize;
    match k.kind {
        "instruction" => p
            .racket
            .instructions
            .get(j)
            .copied()
            .map(Element::Instruction),
        "constant" => p.racket.constants.get(j).copied().map(Element::Number),
        _ => p.racket.variables.get(j).copied().map(Element::Number),
    }
    .ok_or_else(missing)
}
fn write<T>(v: &mut Vec<T>, i: usize, value: T) -> Result<(), ReproductionError> {
    if i == v.len() {
        v.push(value);
    } else if let Some(slot) = v.get_mut(i) {
        *slot = value;
    } else {
        return Err(missing());
    }
    Ok(())
}
fn set(p: &mut Player, s: Shape, i: usize, value: Element) -> Result<(), ReproductionError> {
    let k = position_kind(s, i as f64);
    let j = k.offset as usize;
    match (k.kind, value) {
        ("instruction", Element::Instruction(v)) => write(&mut p.racket.instructions, j, v),
        ("constant", Element::Number(v)) => write(&mut p.racket.constants, j, v),
        ("variable", Element::Number(v)) => write(&mut p.racket.variables, j, v),
        _ => Err(missing()),
    }
}
fn inherit_impl(
    a: &Player,
    b: &Player,
    s: Shape,
    ctx: &mut Context<'_>,
) -> Result<Player, ReproductionError> {
    let n = structural_count(s);
    let (weights, from_a) = inherit_max(&a.dna, &b.dna, "inherit/dna", ctx)?;
    let dna = normalize_integer_weights(&weights, Some(n as f64)).map_err(error)?;
    let mut child = Player {
        racket: Racket {
            instructions: vec![],
            constants: vec![],
            variables: vec![],
        },
        dna,
        mutation: Mutation {
            racket_swap: vec![],
            racket_replace: vec![],
            dna_redistribute: vec![],
        },
    };
    for i in 0..n {
        if tournamentai_execution_control::cancelled() {
            return Err(error("execution interrupted"));
        }
        let parent = if from_a.get(i).copied().unwrap_or(false) {
            a
        } else {
            b
        };
        let element = get(parent, s, i)?;
        set(&mut child, s, i, element)?;
    }
    for m in ARRAYS {
        if tournamentai_execution_control::cancelled() {
            return Err(error("execution interrupted"));
        }
        let (values, _) = inherit_max(
            m.get(a),
            m.get(b),
            &format!("inherit/mutation/{}", m.name()),
            ctx,
        )?;
        *m.get_mut(&mut child) =
            normalize_integer_weights(&values, Some(n as f64)).map_err(error)?;
    }
    Ok(child)
}
fn other_index(n: usize, self_index: usize, rng: &mut Rng) -> Result<usize, ReproductionError> {
    let j = rng.uniform_int((n - 1) as u64).map_err(error)? as usize;
    Ok(if j >= self_index { j + 1 } else { j })
}
fn pair(w: &mut [f64], i: usize, j: usize, rng: &mut Rng) -> Result<(), ReproductionError> {
    let a = *w.get(i).ok_or_else(missing)?;
    let b = *w.get(j).ok_or_else(missing)?;
    let [x, y] = redistribute_pair(a, b, rng).map_err(error)?;
    w[i] = x;
    w[j] = y;
    Ok(())
}
fn mutate_impl(
    child: &Player,
    s: Shape,
    birth: &ReproductionBirth,
    ctx: &mut Context<'_>,
) -> Result<Player, ReproductionError> {
    let mut p = child.clone();
    let n = structural_count(s);
    // triggers returns the COMPLETE ascending pre-pass snapshot before any action.
    let fired = ctx.run("mutate/racketSwap", |rng| {
        triggers(Array::Swap.get(&p), rng).map_err(error)
    })?;
    for i in fired {
        if tournamentai_execution_control::cancelled() {
            return Err(error("execution interrupted"));
        }
        let k = position_kind(s, i as f64);
        if k.group_size < 2 {
            continue;
        }
        ctx.run(&format!("mutate/racketSwap/position/{i}"), |rng| {
            let j = k.group_start + other_index(k.group_size, k.offset as usize, rng)?;
            let ei = get(&p, s, i)?;
            let ej = get(&p, s, j)?;
            set(&mut p, s, i, ej)?;
            set(&mut p, s, j, ei)
        })?;
    }
    // replaceBands is checked AFTER creating the base stream and after SWAP.
    let fired = ctx.run("mutate/racketReplace", |rng| {
        if birth.initialization.is_none() {
            return Err(error(
                "tai-reproduction-v2 requires a multi-scale initialization profile.",
            ));
        }
        triggers(Array::Replace.get(&p), rng).map_err(error)
    })?;
    let init = birth.initialization.as_ref().unwrap();
    for i in fired {
        if tournamentai_execution_control::cancelled() {
            return Err(error("execution interrupted"));
        }
        let k = position_kind(s, i as f64);
        ctx.run(&format!("mutate/racketReplace/position/{i}"), |rng| {
            let value = if k.kind == "instruction" {
                Element::Instruction(generate_instruction(s, rng).map_err(error)?)
            } else {
                let bands = if k.kind == "constant" {
                    &init.constants
                } else {
                    &init.variables
                };
                let b = band_at(bands, k.offset).map_err(error)?;
                Element::Number(uniform_felt(b.min, b.max, rng).map_err(error)?)
            };
            set(&mut p, s, i, value)
        })?;
    }
    let fired = ctx.run("mutate/dnaRedistribute", |rng| {
        if n > 1 {
            triggers(Array::Redistribute.get(&p), rng).map_err(error)
        } else {
            Ok(vec![])
        }
    })?;
    for i in fired {
        if tournamentai_execution_control::cancelled() {
            return Err(error("execution interrupted"));
        }
        ctx.run(&format!("mutate/dnaRedistribute/position/{i}"), |rng| {
            let j = other_index(n, i, rng)?;
            pair(&mut p.dna, i, j, rng)
        })?;
    }
    for m in ARRAYS {
        if tournamentai_execution_control::cancelled() {
            return Err(error("execution interrupted"));
        }
        let path = format!("self/{}", m.name());
        let fired = ctx.run(&path, |rng| {
            if n > 1 {
                triggers(m.get(&p), rng).map_err(error)
            } else {
                Ok(vec![])
            }
        })?;
        for i in fired {
            if tournamentai_execution_control::cancelled() {
                return Err(error("execution interrupted"));
            }
            ctx.run(&format!("{path}/position/{i}"), |rng| {
                let j = other_index(n, i, rng)?;
                pair(m.get_mut(&mut p), i, j, rng)
            })?;
        }
    }
    assert_player(&p, s).map_err(error)?;
    Ok(p)
}
pub fn inherit(
    a: &Player,
    b: &Player,
    s: Shape,
    key: &str,
    _version: Version,
) -> Result<Player, ReproductionError> {
    inherit_impl(
        a,
        b,
        s,
        &mut Context {
            key,
            observer: None,
            next_id: 0,
        },
    )
}
pub fn mutate(
    child: &Player,
    s: Shape,
    birth: &ReproductionBirth,
    key: &str,
    _version: Version,
) -> Result<Player, ReproductionError> {
    mutate_impl(
        child,
        s,
        birth,
        &mut Context {
            key,
            observer: None,
            next_id: 0,
        },
    )
}
pub fn reproduce_player(
    a: &Player,
    b: &Player,
    s: Shape,
    birth: &ReproductionBirth,
    key: &str,
    _version: Version,
) -> Result<Player, ReproductionError> {
    reproduce_impl(
        a,
        b,
        s,
        birth,
        &mut Context {
            key,
            observer: None,
            next_id: 0,
        },
    )
}
fn reproduce_impl(
    a: &Player,
    b: &Player,
    s: Shape,
    birth: &ReproductionBirth,
    ctx: &mut Context<'_>,
) -> Result<Player, ReproductionError> {
    assert_player(a, s).map_err(error)?;
    assert_player(b, s).map_err(error)?;
    let child = inherit_impl(a, b, s, ctx)?;
    assert_player(&child, s).map_err(error)?;
    mutate_impl(&child, s, birth, ctx)
}
pub fn inherit_observed<'a>(
    a: &Player,
    b: &Player,
    s: Shape,
    key: &'a str,
    _version: Version,
    observer: &'a mut Observer<'a>,
) -> Result<Player, ReproductionError> {
    inherit_impl(
        a,
        b,
        s,
        &mut Context {
            key,
            observer: Some(observer),
            next_id: 0,
        },
    )
}
pub fn mutate_observed<'a>(
    child: &Player,
    s: Shape,
    birth: &ReproductionBirth,
    key: &'a str,
    _version: Version,
    observer: &'a mut Observer<'a>,
) -> Result<Player, ReproductionError> {
    mutate_impl(
        child,
        s,
        birth,
        &mut Context {
            key,
            observer: Some(observer),
            next_id: 0,
        },
    )
}
pub fn reproduce_player_observed<'a>(
    a: &Player,
    b: &Player,
    s: Shape,
    birth: &ReproductionBirth,
    key: &'a str,
    _version: Version,
    observer: &'a mut Observer<'a>,
) -> Result<Player, ReproductionError> {
    reproduce_impl(
        a,
        b,
        s,
        birth,
        &mut Context {
            key,
            observer: Some(observer),
            next_id: 0,
        },
    )
}
