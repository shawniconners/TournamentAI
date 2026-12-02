use crate::*;
use tournamentai_felt_v1::felt_num;
use tournamentai_random_v1::stream;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Stage {
    Practice,
    Championship,
}
impl fmt::Display for Stage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Practice => "practice",
            Self::Championship => "championship",
        })
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Ball {
    pub id: String,
    pub stage: Stage,
    pub values: Vec<f64>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Hopper {
    pub id: String,
    pub balls: Vec<Ball>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Selection {
    pub hopper_index: usize,
    pub ball_index: usize,
    pub hopper_id: String,
    pub ball_id: String,
    pub values: Vec<f64>,
}
#[derive(Debug, Clone, PartialEq)]
pub struct SelectionTrace {
    pub selection: Selection,
    pub initial_state: [u32; 4],
    pub final_state: [u32; 4],
}
pub fn validate_hoppers(hoppers: &[Hopper], stage: Stage) -> Result<(), TennisError> {
    if hoppers.is_empty() {
        return Err(error("Select at least one tournament BallHopper."));
    }
    for h in hoppers {
        if h.balls.is_empty()
            || h.balls.iter().any(|b| {
                b.stage != stage || b.values.len() != 100 || b.values.iter().any(|x| !x.is_finite())
            })
        {
            return Err(error(format!(
                "Only nonempty, valid {stage} Balls are allowed."
            )));
        }
    }
    Ok(())
}
pub fn select_point_ball(
    seed: &str,
    id: &str,
    index: f64,
    hoppers: &[Hopper],
    stage: Stage,
) -> Result<Selection, TennisError> {
    Ok(select_point_ball_with_trace(seed, id, index, hoppers, stage)?.selection)
}
pub fn select_point_ball_with_trace(
    seed: &str,
    id: &str,
    index: f64,
    hoppers: &[Hopper],
    stage: Stage,
) -> Result<SelectionTrace, TennisError> {
    if !index.is_finite() || index.fract() != 0. || !(0. ..=9007199254740991.).contains(&index) {
        return Err(error("Invalid match point index."));
    }
    let mut rng = stream(
        seed,
        &format!("{id}/point/{}/{BALL_SCHEDULE_VERSION}", number(index)),
    )
    .map_err(error)?;
    let initial_state = rng.state();
    if hoppers.is_empty() {
        return Err(error("Select at least one tournament BallHopper."));
    }
    let hi = rng.uniform_int(hoppers.len() as u64).map_err(error)? as usize;
    let hopper = &hoppers[hi];
    if hopper.balls.is_empty() {
        return Err(error("Missing tournament BallHopper."));
    }
    let bi = rng.uniform_int(hopper.balls.len() as u64).map_err(error)? as usize;
    let ball = &hopper.balls[bi];
    if ball.stage != stage {
        return Err(error("Sealed stage is forbidden."));
    }
    if ball.values.len() != 100 || ball.values.iter().any(|x| !x.is_finite()) {
        return Err(error("Invalid tournament Ball."));
    }
    Ok(SelectionTrace {
        selection: Selection {
            hopper_index: hi,
            ball_index: bi,
            hopper_id: hopper.id.clone(),
            ball_id: ball.id.clone(),
            values: ball.values.iter().copied().map(felt_num).collect(),
        },
        initial_state,
        final_state: rng.state(),
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Coin {
    Heads,
    Tails,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoinResult {
    pub coin: Coin,
    pub winner: Side,
}
fn flip(seed: &str, path: &str) -> Result<CoinResult, TennisError> {
    let w = stream(seed, path)
        .map_err(error)?
        .uniform_int(2)
        .map_err(error)?;
    Ok(CoinResult {
        coin: if w == 0 { Coin::Heads } else { Coin::Tails },
        winner: if w == 0 { Side::Zero } else { Side::One },
    })
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CoinToss {
    pub toss: Coin,
    pub first_server: Side,
}
pub fn coin_toss(seed: &str, id: &str) -> Result<CoinToss, TennisError> {
    let c = flip(seed, &format!("{id}/coin"))?;
    Ok(CoinToss {
        toss: c.coin,
        first_server: c.winner,
    })
}
pub fn game_deadlock_coin(
    seed: &str,
    id: &str,
    set: u64,
    game: u64,
) -> Result<CoinResult, TennisError> {
    flip(
        seed,
        &format!("{id}/set/{set}/game/{game}/game-deadlock-coin-v1"),
    )
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TiebreakEnding {
    pub kind: String,
    pub trigger_score: Pair,
    pub coin: Coin,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetResolution {
    pub winner: Side,
    pub ending: TiebreakEnding,
}
pub fn tiebreak_deadlock_coin(
    seed: &str,
    id: &str,
    set: u64,
) -> Result<SetResolution, TennisError> {
    let c = flip(seed, &format!("{id}/set/{set}/tiebreak-deadlock-coin-v1"))?;
    Ok(SetResolution {
        winner: c.winner,
        ending: TiebreakEnding {
            kind: "tiebreak-coin".into(),
            trigger_score: [TIEBREAK_CAP; 2],
            coin: c.coin,
        },
    })
}
