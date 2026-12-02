use crate::*;

pub fn is_deuce(p: Pair) -> bool {
    p[0] == p[1] && p[0] >= 3
}
pub fn game_winner(p: Pair) -> Option<Side> {
    if p[0] >= 4 && p[0] >= p[1] + 2 {
        Some(Side::Zero)
    } else if p[1] >= 4 && p[1] >= p[0] + 2 {
        Some(Side::One)
    } else {
        None
    }
}
pub fn set_winner(p: Pair) -> Option<Side> {
    if p[0] >= 6 && p[0] >= p[1] + 2 {
        Some(Side::Zero)
    } else if p[1] >= 6 && p[1] >= p[0] + 2 {
        Some(Side::One)
    } else {
        None
    }
}
pub fn tiebreak_winner(p: Pair) -> Option<Side> {
    if p[0] >= 7 && p[0] >= p[1] + 2 {
        Some(Side::Zero)
    } else if p[1] >= 7 && p[1] >= p[0] + 2 {
        Some(Side::One)
    } else {
        None
    }
}
pub fn game_score(p: Pair) -> [&'static str; 2] {
    if p[0] >= 3 && p[1] >= 3 {
        if p[0] == p[1] {
            ["Deuce", "Deuce"]
        } else if p[0] > p[1] {
            ["Advantage", "40"]
        } else {
            ["40", "Advantage"]
        }
    } else {
        let labels = ["Love", "15", "30", "40"];
        [labels[p[0].min(3) as usize], labels[p[1].min(3) as usize]]
    }
}
pub fn tiebreak_server(index: u64, first: Side) -> Side {
    if index == 0 || ((index - 1) / 2) % 2 == 1 {
        first
    } else {
        first.other()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PointStats {
    pub total_points: u64,
    pub aces: Pair,
    pub winners: Pair,
    pub return_errors: Pair,
    pub runtime_errors: Pair,
    pub total_shots: u64,
    pub max_rally: u64,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameDeadlock {
    pub game: u64,
    pub deuce_count: u64,
    pub coin: Coin,
    pub winner: Side,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetDeadlock {
    #[serde(flatten)]
    pub ending: TiebreakEnding,
    pub winner: Side,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetScore {
    pub games: Pair,
    pub tiebreak: Option<Pair>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deadlock: Option<SetDeadlock>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub game_deadlocks: Vec<GameDeadlock>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum MatchEnding {
    Normal,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchResult {
    pub winner: Side,
    pub sets: Pair,
    pub set_scores: Vec<SetScore>,
    pub stats: PointStats,
    pub ending: MatchEnding,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameObservation {
    pub kind: &'static str,
    pub points: u64,
    pub true_deuces: u64,
    pub coin: bool,
}
pub type SetResolver<'a> = dyn FnMut(u64) -> Result<SetResolution, TennisError> + 'a;
pub type GameResolver<'a> = dyn FnMut(u64, u64) -> Result<CoinResult, TennisError> + 'a;
pub type GameObserver<'a> = dyn FnMut(GameObservation) -> Result<(), TennisError> + 'a;
fn notify(observer: &mut Option<&mut GameObserver<'_>>, event: GameObservation) {
    if let Some(f) = observer {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(event)));
    }
}
fn next_point<F>(server: Side, point: &mut F, stats: &mut PointStats) -> Result<Side, TennisError>
where
    F: FnMut(Side, u64) -> Result<PointResult, TennisError>,
{
    if stats.total_points >= MAX_MATCH_POINTS {
        return Err(error("Match scoring correctness tripwire reached (endless deuce/tiebreak); tournament aborted."));
    }
    let p = point(server, stats.total_points)?;
    stats.total_points += 1;
    stats.total_shots += p.shots;
    stats.max_rally = stats.max_rally.max(p.shots);
    match p.reason {
        PointReason::Ace => stats.aces[p.winner.index()] += 1,
        PointReason::Winner => stats.winners[p.winner.index()] += 1,
        PointReason::ReturnError => stats.return_errors[p.winner.other().index()] += 1,
        PointReason::RuntimeError => stats.runtime_errors[p.winner.other().index()] += 1,
    };
    Ok(p.winner)
}
/// Explicit v8. Optional resolvers permit direct scorer/tripwire testing; the
/// competitive wrapper always supplies both seeded coins. No stateless detector.
pub fn play_tennis<F>(
    first_server: Side,
    point: &mut F,
    mut deadlock: Option<&mut SetResolver<'_>>,
    mut game_deadlock: Option<&mut GameResolver<'_>>,
    mut observer: Option<&mut GameObserver<'_>>,
) -> Result<MatchResult, TennisError>
where
    F: FnMut(Side, u64) -> Result<PointResult, TennisError>,
{
    let mut sets = [0, 0];
    let mut set_scores = Vec::with_capacity(3);
    let mut stats = PointStats::default();
    let mut server = first_server;
    while sets[0] < SETS_TO_WIN && sets[1] < SETS_TO_WIN {
        let mut games = [0, 0];
        let mut tb = None;
        let mut winner = None;
        let mut resolution = None;
        let mut game_deadlocks = Vec::new();
        while winner.is_none() {
            if games == [6, 6] {
                let mut points = [0, 0];
                let first = server;
                let mut tw = None;
                while tw.is_none() {
                    let serving = tiebreak_server(points[0] + points[1], first);
                    let won = next_point(serving, point, &mut stats)?;
                    points[won.index()] += 1;
                    tw = tiebreak_winner(points);
                    if tw.is_none() && points == [TIEBREAK_CAP; 2] {
                        if let Some(f) = deadlock.as_mut() {
                            let r = f(set_scores.len() as u64 + 1)?;
                            tw = Some(r.winner);
                            resolution = Some(SetDeadlock {
                                ending: r.ending,
                                winner: r.winner,
                            });
                        }
                    }
                }
                let won = tw.unwrap();
                games[won.index()] += 1;
                winner = Some(won);
                server = first.other();
                tb = Some(points);
                notify(
                    &mut observer,
                    GameObservation {
                        kind: "tiebreak",
                        points: points[0] + points[1],
                        true_deuces: 0,
                        coin: resolution
                            .as_ref()
                            .is_some_and(|r| r.ending.kind == "tiebreak-coin"),
                    },
                );
            } else {
                let mut points = [0, 0];
                let mut gw = None;
                let mut deuces = 0;
                while gw.is_none() {
                    let won = next_point(server, point, &mut stats)?;
                    points[won.index()] += 1;
                    gw = game_winner(points);
                    if gw.is_none() && is_deuce(points) {
                        deuces += 1;
                    }
                    if gw.is_none() && deuces == GAME_DEUCE_CAP {
                        if let Some(f) = game_deadlock.as_mut() {
                            let game = games[0] + games[1] + 1;
                            let c = f(set_scores.len() as u64 + 1, game)?;
                            game_deadlocks.push(GameDeadlock {
                                game,
                                deuce_count: GAME_DEUCE_CAP,
                                coin: c.coin,
                                winner: c.winner,
                            });
                            gw = Some(c.winner);
                        }
                    }
                }
                games[gw.unwrap().index()] += 1;
                server = server.other();
                winner = set_winner(games);
                notify(
                    &mut observer,
                    GameObservation {
                        kind: "game",
                        points: points[0] + points[1],
                        true_deuces: deuces,
                        coin: game_deadlock.is_some() && deuces == GAME_DEUCE_CAP,
                    },
                );
            }
        }
        sets[winner.unwrap().index()] += 1;
        set_scores.push(SetScore {
            games,
            tiebreak: tb,
            deadlock: resolution,
            game_deadlocks,
        });
    }
    Ok(MatchResult {
        winner: if sets[0] == SETS_TO_WIN {
            Side::Zero
        } else {
            Side::One
        },
        sets,
        set_scores,
        stats,
        ending: MatchEnding::Normal,
    })
}
