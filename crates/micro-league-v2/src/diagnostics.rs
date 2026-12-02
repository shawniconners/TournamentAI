//! Fixed first/latest/partial ten-cycle windows; never scientific provenance.
use serde::Serialize;
use serde_json::{json, Value};
use std::time::Instant;
use tournamentai_tennis_v8::{GameObservation, SetScore};

pub enum DiagnosticClock {
    Elapsed(Instant),
    Counter { next: f64, step: f64 },
}
impl DiagnosticClock {
    fn now(&mut self) -> f64 {
        match self {
            Self::Elapsed(t) => t.elapsed().as_secs_f64() * 1000.,
            Self::Counter { next, step } => {
                let t = *next;
                *next += *step;
                t
            }
        }
    }
}
#[derive(Default, Clone, Copy)]
struct Length {
    matches: u64,
    sets: u64,
    games: u64,
    tiebreaks: u64,
    true_deuces: u64,
    game_coins: u64,
    tiebreak_coins: u64,
    max_game_points: u64,
    long_games: u64,
    normal_points: u64,
    tiebreak_points: u64,
}
impl Length {
    fn add(&mut self, b: Self) {
        self.matches += b.matches;
        self.sets += b.sets;
        self.games += b.games;
        self.tiebreaks += b.tiebreaks;
        self.true_deuces += b.true_deuces;
        self.game_coins += b.game_coins;
        self.tiebreak_coins += b.tiebreak_coins;
        self.max_game_points = self.max_game_points.max(b.max_game_points);
        self.long_games += b.long_games;
        self.normal_points += b.normal_points;
        self.tiebreak_points += b.tiebreak_points;
    }
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Window {
    first_cycle: u64,
    last_cycle: u64,
    cycles: u64,
    ms_per_cycle: f64,
    avg_points_per_match: f64,
    avg_shots_per_match: f64,
    matches: u64,
    avg_sets_per_match: f64,
    avg_games_per_match: f64,
    avg_tiebreaks_per_match: f64,
    avg_true_deuces_per_match: f64,
    game_coins: u64,
    tiebreak_coins: u64,
    max_game_points: u64,
    long_games: u64,
    avg_points_per_normal_game: f64,
    avg_points_per_tiebreak: f64,
}
pub(crate) struct Diagnostics {
    clock: DiagnosticClock,
    first: Option<Window>,
    latest: Option<Window>,
    phase: &'static str,
    started: f64,
    practice_started: f64,
    window_started: f64,
    window_cycles: u64,
    window_points: u64,
    window_shots: u128,
    length: Length,
    pending: Length,
    completed: u64,
    previous_points: u64,
    previous_shots: u128,
    initialization_ms: f64,
    practice_ms: f64,
    championship_started: f64,
    championship_ms: Option<f64>,
    finalization_started: f64,
    finalization_ms: f64,
    ended: Option<f64>,
}
impl Diagnostics {
    pub fn new(mut clock: DiagnosticClock) -> Self {
        let started = clock.now();
        Self {
            clock,
            first: None,
            latest: None,
            phase: "initializing",
            started,
            practice_started: 0.,
            window_started: 0.,
            window_cycles: 0,
            window_points: 0,
            window_shots: 0,
            length: Length::default(),
            pending: Length::default(),
            completed: 0,
            previous_points: 0,
            previous_shots: 0,
            initialization_ms: 0.,
            practice_ms: 0.,
            championship_started: 0.,
            championship_ms: None,
            finalization_started: 0.,
            finalization_ms: 0.,
            ended: None,
        }
    }
    pub fn begin_practice(&mut self) {
        let now = self.clock.now();
        self.initialization_ms = now - self.started;
        self.practice_started = now;
        self.window_started = now;
        self.phase = "Practice";
    }
    pub fn observe(&mut self, g: GameObservation) {
        if g.kind == "game" {
            self.pending.true_deuces += g.true_deuces;
            self.pending.normal_points += g.points;
            self.pending.max_game_points = self.pending.max_game_points.max(g.points);
            if g.points >= 30 {
                self.pending.long_games += 1;
            }
        } else {
            self.pending.tiebreak_points += g.points;
        }
    }
    pub fn matched(&mut self, sets: &[SetScore]) {
        self.pending.matches += 1;
        self.pending.sets += sets.len() as u64;
        for s in sets {
            self.pending.games += s.games.iter().sum::<u64>();
            if s.tiebreak.is_some() {
                self.pending.tiebreaks += 1;
            }
            self.pending.game_coins += s.game_deadlocks.len() as u64;
            if s.deadlock
                .as_ref()
                .is_some_and(|d| d.ending.kind == "tiebreak-coin")
            {
                self.pending.tiebreak_coins += 1;
            }
        }
    }
    pub fn cycle(&mut self, completed: u64, points: u64, shots: u128) {
        self.length.add(self.pending);
        self.pending = Length::default();
        self.completed = completed;
        self.window_cycles += 1;
        self.window_points += points - self.previous_points;
        self.window_shots += shots - self.previous_shots;
        self.previous_points = points;
        self.previous_shots = shots;
        if self.window_cycles == 10 {
            let now = self.clock.now();
            let window = self.window(now);
            if self.first.is_none() {
                self.first = Some(window.clone());
            }
            self.latest = Some(window);
            self.window_cycles = 0;
            self.window_points = 0;
            self.window_shots = 0;
            self.window_started = now;
            self.length = Length::default();
        }
    }
    fn window(&self, now: f64) -> Window {
        let l = &self.length;
        let matches = (2 * self.window_cycles) as f64;
        let normal = l.games - l.tiebreaks;
        Window {
            first_cycle: self.completed - self.window_cycles + 1,
            last_cycle: self.completed,
            cycles: self.window_cycles,
            ms_per_cycle: (now - self.window_started) / self.window_cycles as f64,
            avg_points_per_match: self.window_points as f64 / matches,
            avg_shots_per_match: self.window_shots as f64 / matches,
            matches: l.matches,
            avg_sets_per_match: l.sets as f64 / matches,
            avg_games_per_match: l.games as f64 / matches,
            avg_tiebreaks_per_match: l.tiebreaks as f64 / matches,
            avg_true_deuces_per_match: l.true_deuces as f64 / matches,
            game_coins: l.game_coins,
            tiebreak_coins: l.tiebreak_coins,
            max_game_points: l.max_game_points,
            long_games: l.long_games,
            avg_points_per_normal_game: if normal > 0 {
                l.normal_points as f64 / normal as f64
            } else {
                0.
            },
            avg_points_per_tiebreak: if l.tiebreaks > 0 {
                l.tiebreak_points as f64 / l.tiebreaks as f64
            } else {
                0.
            },
        }
    }
    pub fn begin_championship(&mut self) {
        let now = self.clock.now();
        self.practice_ms = now - self.practice_started;
        self.championship_started = now;
        self.phase = "Championship";
    }
    pub fn end_championship(&mut self) {
        let now = self.clock.now();
        self.championship_ms = Some(now - self.championship_started);
        self.finalization_started = now;
        self.phase = "finalizing";
    }
    pub fn finish(&mut self) {
        let ended = self.clock.now();
        self.ended = Some(ended);
        self.finalization_ms = ended - self.finalization_started;
        self.phase = "complete";
    }
    pub fn snapshot(&mut self) -> Value {
        let now = self.ended.unwrap_or_else(|| self.clock.now());
        let practice_end = if self.phase == "Practice" {
            now
        } else {
            self.championship_started
        };
        json!({"phase":self.phase,"first":self.first,"latest":self.latest,"partial":if self.window_cycles>0{Some(self.window(practice_end))}else{None},"initializationMs":self.initialization_ms,"practiceMs":if self.phase=="Practice"{now-self.practice_started}else{self.practice_ms},"championshipMs":self.championship_ms,"finalizationMs":self.finalization_ms,"overallMs":now-self.started})
    }
}
