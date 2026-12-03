//! Bounded, RAM-only Micro League v2. No I/O, threads, API or desktop integration.
#![forbid(unsafe_code)]
mod diagnostics;
mod input;
pub use diagnostics::DiagnosticClock;
use diagnostics::Diagnostics;
pub use input::*;
use serde::Serialize;
use serde_json::{json, Value};
use std::{error::Error, fmt, sync::Arc};
use tournamentai_gen0_v2::{
    canonical_player, create_initial_player, player_to_value, sha256, Player,
};
use tournamentai_reproduction_v2::{reproduce_player, ReproductionBirth, Version};
use tournamentai_tennis_v8::{
    coin_toss, game_deadlock_coin, play_point_reusing, play_tennis, select_point_ball,
    tiebreak_deadlock_coin, FeltScratch, MatchResult, Racket, Stage,
};

pub const MICRO_VERSION: &str = "micro-league-v2";
pub const ENGINE_VERSION: &str = "tai-engine-v7";
pub const TENNIS_VERSION: &str = "tai-tennis-v8";
pub const CURRENT_ENGINE_VERSION: &str = "tai-engine-v8";
pub const CURRENT_TENNIS_VERSION: &str = "tai-tennis-v9";
/// Micro v2 orchestration and reproduction paths stay unchanged across engines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScientificVersion {
    LegacyV7,
    V8,
}
impl ScientificVersion {
    pub fn engine(self) -> &'static str {
        match self {
            Self::LegacyV7 => ENGINE_VERSION,
            Self::V8 => CURRENT_ENGINE_VERSION,
        }
    }
    pub fn tennis(self) -> &'static str {
        match self {
            Self::LegacyV7 => TENNIS_VERSION,
            Self::V8 => CURRENT_TENNIS_VERSION,
        }
    }
    pub fn label(self, value: &mut Value) {
        if self == Self::V8 {
            value["engineVersion"] = json!(self.engine());
            value["tennisVersion"] = json!(self.tennis());
        }
    }
    /// Historical results have neither field. Reject incomplete/unknown tuples.
    pub fn from_result(value: &Value) -> Result<Self, &'static str> {
        match (value.get("engineVersion"), value.get("tennisVersion")) {
            (None, None) => Ok(Self::LegacyV7),
            (Some(e), Some(t)) if e == CURRENT_ENGINE_VERSION && t == CURRENT_TENNIS_VERSION => {
                Ok(Self::V8)
            }
            _ => Err("scientific_version"),
        }
    }
}
// Numeric JSON remains byte-identical for historical/practical counts. Larger
// aggregates use exact decimal strings instead of overflowing u64/JSON Number.
pub fn serialize_shots<S: serde::Serializer>(n: &u128, s: S) -> Result<S::Ok, S::Error> {
    if *n <= 9_007_199_254_740_991 {
        s.serialize_u64(*n as u64)
    } else {
        s.serialize_str(&n.to_string())
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    Config,
    Source,
    Stage,
    Initialization,
    Scientific,
    Interrupted,
    Lifecycle,
}

#[cfg(test)]
mod verification {
    use super::*;
    #[test]
    fn real_felt_rally_tripwire_aborts_micro_without_a_winner_or_retained_field() {
        let mut v: Value = serde_json::from_str(include_str!(
            "../../../tests/reference-fixtures/micro-v2-1-cycle.json"
        ))
        .unwrap();
        let mut input = v["input"].take();
        input["config"]["shape"] = json!({"codeLines":1,"constants":1,"variables":1});
        let profile = tournamentai_initialization_v1::profile_from_sources(
            &[tournamentai_initialization_v1::InitializationSource {
                hopper_id: "11111111-1111-4111-8111-111111111111".into(),
                value_p95_absolute: 10.,
            }],
            tournamentai_initialization_v1::Shape {
                constants: 1.,
                variables: 1.,
            },
        )
        .unwrap();
        input["birth"]["initialization"] = serde_json::to_value(profile).unwrap();
        for b in input["practice"]["balls"].as_array_mut().unwrap() {
            b["values"] = json!(vec![0.; 100]);
        }
        let mut engine =
            MicroEngine::new(Arc::new(MicroInput::from_value(input).unwrap())).unwrap();
        let server = coin_toss(
            &engine.input.seed,
            "practice-main/1/round/1/bucket/1-2/pair/0",
        )
        .unwrap()
        .first_server
        .index();
        for (i, p) in engine.field.as_mut().unwrap().iter_mut().enumerate() {
            p.player.racket.instructions = vec![tournamentai_gen0_v2::Instruction {
                op: 1,
                dst: 0,
                a: 100,
                b: 99,
            }];
            p.player.racket.constants = vec![1.];
            p.player.racket.variables = vec![if i == server { 1_000_000. } else { 999_999.5 }];
        }
        let e = engine.cycle().unwrap_err();
        assert_eq!(e.kind, ErrorKind::Scientific);
        assert_eq!(
            e.message,
            "Rally correctness tripwire reached; tournament aborted."
        );
        assert!(engine.failed());
        assert_eq!(engine.completed(), 0);
        assert_eq!(engine.totals().matches, 0);
        assert!(engine.players().is_none());
        assert!(engine.finish(0.).is_err());
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MicroError {
    pub kind: ErrorKind,
    pub message: String,
}
impl fmt::Display for MicroError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}
impl Error for MicroError {}
fn err(kind: ErrorKind, e: impl fmt::Display) -> MicroError {
    MicroError {
        kind,
        message: e.to_string(),
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Identity {
    Original(u8),
    Child(u64),
}
impl fmt::Display for Identity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Original(i) => write!(f, "original/{i}"),
            Self::Child(k) => write!(f, "child/{k}/0"),
        }
    }
}
#[derive(Debug)]
pub struct Slot {
    pub identity: Identity,
    pub player: Player,
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Totals {
    pub matches: u64,
    pub points: u64,
    #[serde(serialize_with = "serialize_shots")]
    pub shots: u128,
    pub runtime_errors: u64,
}
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub completed: u64,
    pub total: u64,
    pub stage: &'static str,
    pub match_point_index: u64,
    pub totals: Totals,
}
pub type Pulse<'a> = dyn FnMut(Progress) -> Result<(), MicroError> + 'a;
/// Borrowed, transient observations. No event is stored by the engine.
pub enum Event<'a> {
    MatchBefore {
        id: &'a str,
        stage: Stage,
        players: [&'a Slot; 2],
    },
    MatchAfter {
        id: &'a str,
        stage: Stage,
        players: [&'a Slot; 2],
        result: &'a MatchResult,
    },
    Reproduction {
        key: &'a str,
        winner: &'a Slot,
        loser: &'a Slot,
        child: &'a Slot,
    },
    Cycle {
        cycle: u64,
        players: [&'a Slot; 2],
    },
}
pub type Observer<'a> = dyn for<'e> FnMut(Event<'e>) + 'a;
fn notify(observer: &mut Option<&mut Observer<'_>>, event: Event<'_>) {
    if let Some(o) = observer {
        o(event);
    }
}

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
pub struct MicroResult {
    pub scientific_version: ScientificVersion,
    pub champion: Player,
    pub champion_identity: Identity,
    pub champion_fingerprint: String,
    pub provenance_fingerprint: String,
    pub completed: u64,
    pub totals: Totals,
    pub championship: MatchResult,
    pub elapsed_ms: f64,
    config: Value,
    source: Value,
    pub diagnostics: Option<Value>,
}
impl MicroResult {
    pub fn to_value(&self) -> Value {
        let mut value = json!({"version":MICRO_VERSION,"config":self.config,"source":self.source,"champion":player_to_value(&self.champion),"championIdentity":self.champion_identity.to_string(),"championFingerprint":self.champion_fingerprint,"provenanceFingerprint":self.provenance_fingerprint,"completed":self.completed,"matches":self.totals.matches,"points":self.totals.points,"shots":serde_json::to_value(self.totals).unwrap()["shots"],"runtimeErrors":self.totals.runtime_errors,"championship":{"sets":self.championship.sets,"setScores":self.championship.set_scores},"elapsedMs":self.elapsed_ms});
        self.scientific_version.label(&mut value);
        value
    }
}
/// No match, point, generation or lineage collection exists here.
pub struct MicroEngine {
    scientific_version: ScientificVersion,
    input: Arc<MicroInput>,
    field: Option<[Slot; 2]>,
    completed: u64,
    totals: Totals,
    failed: bool,
    diagnostics: Option<Diagnostics>,
}
impl MicroEngine {
    pub fn new(input: Arc<MicroInput>) -> Result<Self, MicroError> {
        Self::new_versioned(input, ScientificVersion::LegacyV7)
    }
    pub fn new_versioned(
        input: Arc<MicroInput>,
        scientific_version: ScientificVersion,
    ) -> Result<Self, MicroError> {
        let player = |i| {
            create_initial_player(input.config.shape, &input.birth, &input.seed, f64::from(i))
                .map_err(|e| err(ErrorKind::Scientific, e))
        };
        let field = [
            Slot {
                identity: Identity::Original(0),
                player: player(0)?,
            },
            Slot {
                identity: Identity::Original(1),
                player: player(1)?,
            },
        ];
        Ok(Self {
            scientific_version,
            input,
            field: Some(field),
            completed: 0,
            totals: Totals::default(),
            failed: false,
            diagnostics: None,
        })
    }
    pub fn with_diagnostics(
        input: Arc<MicroInput>,
        clock: DiagnosticClock,
    ) -> Result<Self, MicroError> {
        let d = Diagnostics::new(clock);
        let mut engine = Self::new(input)?;
        engine.diagnostics = Some(d);
        engine.diagnostics.as_mut().unwrap().begin_practice();
        Ok(engine)
    }
    pub fn input(&self) -> &Arc<MicroInput> {
        &self.input
    }
    pub fn players(&self) -> Option<&[Slot; 2]> {
        self.field.as_ref()
    }
    pub fn completed(&self) -> u64 {
        self.completed
    }
    pub fn totals(&self) -> Totals {
        self.totals
    }
    pub fn failed(&self) -> bool {
        self.failed
    }
    pub fn bounded_state(&self) -> Value {
        let ids = self
            .field
            .as_ref()
            .map(|p| p.iter().map(|s| s.identity.to_string()).collect::<Vec<_>>())
            .unwrap_or_default();
        json!({"activePlayers":ids.len(),"retainedMatches":0,"retainedCycles":0,"ballCount":self.input.practice.balls.len()+self.input.championship.balls.len(),"identities":ids})
    }
    pub fn cycle(&mut self) -> Result<(), MicroError> {
        self.cycle_observed(&mut |_| Ok(()), None)
    }
    pub fn cycle_observed(
        &mut self,
        pulse: &mut Pulse<'_>,
        mut observer: Option<&mut Observer<'_>>,
    ) -> Result<(), MicroError> {
        if self.failed {
            return Err(err(
                ErrorKind::Lifecycle,
                "Micro engine is stopped; discard the experiment.",
            ));
        }
        if self.completed >= self.input.config.cycles {
            return Err(err(
                ErrorKind::Lifecycle,
                "All Practice cycles are complete.",
            ));
        }
        let [mut a, mut b] = self
            .field
            .take()
            .ok_or_else(|| err(ErrorKind::Lifecycle, "Micro engine has no active field."))?;
        let k = self.completed + 1;
        let operation = (|| {
            let practice = self.run_match(
                &mut a,
                &mut b,
                &format!("practice-main/{k}/round/1/bucket/1-2/pair/0"),
                Stage::Practice,
                pulse,
                &mut observer,
            )?;
            let (winner, mut loser) = if practice.winner.index() == 0 {
                (a, b)
            } else {
                (b, a)
            };
            let key = format!(
                "{}|{MICRO_VERSION}|parents/{}-{}|practice-main/{k}/reproduction/pair/0/child/0",
                self.input.seed, winner.identity, loser.identity
            );
            let player = reproduce_player(
                &winner.player,
                &loser.player,
                self.input.config.shape,
                &ReproductionBirth::from(&self.input.birth),
                &key,
                Version::V2,
            )
            .map_err(|e| err(ErrorKind::Scientific, e))?;
            let mut child = Slot {
                identity: Identity::Child(k),
                player,
            };
            notify(
                &mut observer,
                Event::Reproduction {
                    key: &key,
                    winner: &winner,
                    loser: &loser,
                    child: &child,
                },
            );
            let q = self.run_match(
                &mut loser,
                &mut child,
                &format!("practice-qualifier/{k}/round/1/bucket/1-2/pair/0"),
                Stage::Practice,
                pulse,
                &mut observer,
            )?;
            Ok([winner, if q.winner.index() == 0 { loser } else { child }])
        })();
        match operation {
            Ok(field) => {
                self.completed = k;
                self.field = Some(field);
                if let Some(d) = &mut self.diagnostics {
                    d.cycle(k, self.totals.points, self.totals.shots);
                }
                let p = self.field.as_ref().unwrap();
                notify(
                    &mut observer,
                    Event::Cycle {
                        cycle: k,
                        players: [&p[0], &p[1]],
                    },
                );
                Ok(())
            }
            Err(e) => {
                self.failed = true;
                Err(e)
            }
        }
    }
    fn run_match(
        &mut self,
        a: &mut Slot,
        b: &mut Slot,
        id: &str,
        stage: Stage,
        pulse: &mut Pulse<'_>,
        observer: &mut Option<&mut Observer<'_>>,
    ) -> Result<MatchResult, MicroError> {
        notify(
            observer,
            Event::MatchBefore {
                id,
                stage,
                players: [a, b],
            },
        );
        let empty = || Racket {
            instructions: vec![],
            constants: vec![],
            variables: vec![],
        };
        // Move, never clone, the two actual Rackets into the verified pair API.
        let mut rackets = [
            std::mem::replace(&mut a.player.racket, empty()),
            std::mem::replace(&mut b.player.racket, empty()),
        ];
        let input = &self.input;
        let seed = &input.seed;
        let hopper = if stage == Stage::Practice {
            &input.practice
        } else {
            &input.championship
        };
        let toss = coin_toss(seed, id).map_err(|e| err(ErrorKind::Scientific, e))?;
        let baseline = self.totals;
        let completed = self.completed;
        let mut interruption = None;
        let mut scratch = FeltScratch::default();
        let play = match self.scientific_version {
            ScientificVersion::LegacyV7 => play_point_reusing,
            ScientificVersion::V8 => tournamentai_tennis_v9::play_point_reusing,
        };
        let mut point = |server, index| {
            if let Err(e) = pulse(Progress {
                completed,
                total: input.config.cycles,
                stage: if stage == Stage::Practice {
                    "Practice"
                } else {
                    "Championship"
                },
                match_point_index: index,
                totals: baseline,
            }) {
                interruption = Some(e);
                return Err(tournamentai_tennis_v8::TennisError(
                    "Micro interrupted.".into(),
                ));
            }
            let ball =
                select_point_ball(seed, id, index as f64, std::slice::from_ref(hopper), stage)?;
            play(
                &mut rackets,
                input.config.shape,
                &ball.values,
                server,
                &mut scratch,
            )
        };
        let mut set_coin = |set| tiebreak_deadlock_coin(seed, id, set);
        let mut game_coin = |set, game| game_deadlock_coin(seed, id, set, game);
        let mut observe = |g| {
            if let Some(d) = &mut self.diagnostics {
                d.observe(g);
            }
            Ok(())
        };
        let result = play_tennis(
            toss.first_server,
            &mut point,
            Some(&mut set_coin),
            Some(&mut game_coin),
            if stage == Stage::Practice {
                Some(&mut observe)
            } else {
                None
            },
        );
        let [ra, rb] = rackets;
        a.player.racket = ra;
        b.player.racket = rb;
        if tournamentai_execution_control::cancelled() {
            return Err(err(ErrorKind::Interrupted, "execution interrupted"));
        }
        if let Some(e) = interruption {
            return Err(e);
        }
        let result = result.map_err(|e| err(ErrorKind::Scientific, e))?;
        if stage == Stage::Practice {
            if let Some(d) = &mut self.diagnostics {
                d.matched(&result.set_scores);
            }
        }
        self.totals.matches += 1;
        self.totals.points += result.stats.total_points;
        self.totals.shots += u128::from(result.stats.total_shots);
        self.totals.runtime_errors += result.stats.runtime_errors.iter().sum::<u64>();
        notify(
            observer,
            Event::MatchAfter {
                id,
                stage,
                players: [a, b],
                result: &result,
            },
        );
        Ok(result)
    }
    pub fn finish(self, elapsed_ms: f64) -> Result<MicroResult, MicroError> {
        self.finish_observed(elapsed_ms, &mut |_| Ok(()), None)
    }
    /// Consumes the engine: exactly one Championship and an owned frozen winner.
    pub fn finish_observed(
        mut self,
        elapsed_ms: f64,
        pulse: &mut Pulse<'_>,
        mut observer: Option<&mut Observer<'_>>,
    ) -> Result<MicroResult, MicroError> {
        if self.failed {
            return Err(err(
                ErrorKind::Lifecycle,
                "Micro engine is stopped; discard the experiment.",
            ));
        }
        if self.completed != self.input.config.cycles {
            return Err(err(ErrorKind::Lifecycle, "Practice is incomplete."));
        }
        let [mut a, mut b] = self.field.take().unwrap();
        if let Some(d) = &mut self.diagnostics {
            d.begin_championship();
        }
        let championship = self.run_match(
            &mut a,
            &mut b,
            "championship/1/round/1/bucket/1-2/pair/0",
            Stage::Championship,
            pulse,
            &mut observer,
        )?;
        if let Some(d) = &mut self.diagnostics {
            d.end_championship();
        }
        let champion = if championship.winner.index() == 0 {
            a
        } else {
            b
        };
        let champion_fingerprint = sha256(&canonical_player(&champion.player));
        let provenance = json!({"version":MICRO_VERSION,"engine":self.scientific_version.engine(),"tennis":self.scientific_version.tennis(),"config":self.input.config_json,"birth":self.input.birth_json,"source":self.input.source,"championFingerprint":champion_fingerprint});
        let provenance_fingerprint = sha256(&canonical(&provenance));
        if let Some(d) = &mut self.diagnostics {
            d.finish();
        }
        let diagnostics = self.diagnostics.as_mut().map(Diagnostics::snapshot);
        Ok(MicroResult {
            scientific_version: self.scientific_version,
            champion: champion.player,
            champion_identity: champion.identity,
            champion_fingerprint,
            provenance_fingerprint,
            completed: self.completed,
            totals: self.totals,
            championship,
            elapsed_ms,
            config: self.input.config_json.clone(),
            source: self.input.source.clone(),
            diagnostics,
        })
    }
}
