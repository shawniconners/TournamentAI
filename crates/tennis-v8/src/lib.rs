//! Explicit current v8 semantics. No tournament orchestration or retained history.
#![forbid(unsafe_code)]
mod point;
mod scoring;
mod selection;
pub use point::*;
pub use scoring::*;
pub use selection::*;
use serde::{Deserialize, Serialize};
use std::{error::Error, fmt};
pub use tournamentai_felt_v1::FeltScratch;
pub use tournamentai_felt_v1::{Instruction, Racket, Shape, Shot};

pub const TAI_TOURNAMENT_VERSION: &str = "tai-tennis-v8";
pub const BALL_SCHEDULE_VERSION: &str = "random-point-v1";
pub const MAX_RALLY_SHOTS: u64 = 100_000;
pub const MAX_MATCH_POINTS: u64 = 1_000_000;
pub const GAME_DEUCE_CAP: u64 = 33;
pub const TIEBREAK_CAP: u64 = 33;
pub const SETS_TO_WIN: u64 = 2;
pub type Pair = [u64; 2];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TennisError(pub String);
impl fmt::Display for TennisError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl Error for TennisError {}
pub(crate) fn error(e: impl fmt::Display) -> TennisError {
    TennisError(e.to_string())
}
pub(crate) fn number(x: f64) -> String {
    ryu_js::Buffer::new().format(x).to_owned()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Zero,
    One,
}
impl Side {
    pub fn index(self) -> usize {
        match self {
            Self::Zero => 0,
            Self::One => 1,
        }
    }
    pub fn other(self) -> Self {
        match self {
            Self::Zero => Self::One,
            Self::One => Self::Zero,
        }
    }
}
impl Serialize for Side {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_u8(self.index() as u8)
    }
}
impl<'de> Deserialize<'de> for Side {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        match u8::deserialize(d)? {
            0 => Ok(Self::Zero),
            1 => Ok(Self::One),
            _ => Err(serde::de::Error::custom("side must be 0 or 1")),
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PointReason {
    Ace,
    Winner,
    ReturnError,
    RuntimeError,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PointResult {
    pub winner: Side,
    pub reason: PointReason,
    pub shots: u64,
}

/// Single competitive match. Callers retain the same Rackets for later matches.
/// Selection/coins are per identity and point index; no shared stream exists.
pub fn play_match(
    rackets: &mut [Racket; 2],
    shape: Shape,
    hoppers: &[Hopper],
    stage: Stage,
    seed: &str,
    match_id: &str,
) -> Result<CompetitiveMatch, TennisError> {
    validate_hoppers(hoppers, stage)?;
    let toss = coin_toss(seed, match_id)?;
    let mut scratch = FeltScratch::default();
    let mut point = |server, index| {
        let selected = select_point_ball(seed, match_id, index as f64, hoppers, stage)?;
        play_point_reusing(rackets, shape, &selected.values, server, &mut scratch)
    };
    let mut set_coin = |set| tiebreak_deadlock_coin(seed, match_id, set);
    let mut game_coin = |set, game| game_deadlock_coin(seed, match_id, set, game);
    let result = play_tennis(
        toss.first_server,
        &mut point,
        Some(&mut set_coin),
        Some(&mut game_coin),
        None,
    )?;
    Ok(CompetitiveMatch {
        toss: toss.toss,
        first_server: toss.first_server,
        result,
    })
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompetitiveMatch {
    pub toss: Coin,
    pub first_server: Side,
    #[serde(flatten)]
    pub result: MatchResult,
}
