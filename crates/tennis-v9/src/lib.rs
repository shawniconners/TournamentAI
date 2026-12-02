//! Tennis v9 changes only rally termination. Historical tennis-v8 stays frozen.
#![forbid(unsafe_code)]
mod point;
pub use point::*;
// Match scoring, seeded selection and coins are unchanged v8 implementations.
pub use tournamentai_tennis_v8::{
    coin_toss, game_deadlock_coin, play_tennis, select_point_ball, tiebreak_deadlock_coin,
    CompetitiveMatch, FeltScratch, Hopper, MatchResult, PointReason, PointResult, Racket, Shape,
    Shot, Side, Stage, TennisError,
};
pub const TAI_TOURNAMENT_VERSION: &str = "tai-tennis-v9";
fn error(e: impl std::fmt::Display) -> TennisError {
    TennisError(e.to_string())
}
pub fn play_match(
    rackets: &mut [Racket; 2],
    shape: Shape,
    hoppers: &[Hopper],
    stage: Stage,
    seed: &str,
    match_id: &str,
) -> Result<CompetitiveMatch, TennisError> {
    tournamentai_tennis_v8::validate_hoppers(hoppers, stage)?;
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
