use crate::*;
use tournamentai_gen0_v2::BirthSpec;
use tournamentai_initialization_v1::assert_initialization_profile;
use tournamentai_tennis_v8::{validate_hoppers, Ball, Hopper, Shape, Stage};

#[derive(Debug, Clone, Copy)]
pub struct Config {
    pub cycles: u64,
    pub shape: Shape,
    pub diversity_passes: u64,
}
/// Own exactly one immutable copy of each snapshot. Raw provenance objects are
/// retained, but raw JSON Ball arrays are discarded after parsing.
#[derive(Debug)]
pub struct MicroInput {
    pub(crate) config: Config,
    pub(crate) config_json: Value,
    pub(crate) birth: BirthSpec,
    pub(crate) birth_json: Value,
    pub(crate) source: Value,
    pub(crate) seed: String,
    pub(crate) practice: Arc<Hopper>,
    pub(crate) championship: Arc<Hopper>,
}
fn config_error() -> MicroError {
    err(ErrorKind::Config, "Invalid Micro configuration.")
}
fn exact_keys(v: &Value, keys: &[&str]) -> bool {
    v.as_object()
        .is_some_and(|o| o.len() == keys.len() && keys.iter().all(|k| o.contains_key(*k)))
}
fn integer(v: &Value, min: f64, max: f64) -> Option<u64> {
    let n = v.as_f64()?;
    (n.is_finite() && n.fract() == 0. && (min..=max).contains(&n)).then_some(n as u64)
}
fn uuid(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, b)| {
            if [8, 13, 18, 23].contains(&i) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}
fn bucket(v: &Value, stage: Stage) -> Result<Hopper, MicroError> {
    let bad = || {
        err(
            ErrorKind::Stage,
            format!("Only nonempty, valid {stage} Balls are allowed."),
        )
    };
    let id = v["id"].as_str().ok_or_else(bad)?.to_owned();
    let array = v["balls"].as_array().ok_or_else(bad)?;
    let mut balls = Vec::with_capacity(array.len());
    for b in array {
        let correct = match stage {
            Stage::Practice => b["stage"] == "practice",
            Stage::Championship => b["stage"] == "championship",
        };
        if !correct {
            return Err(bad());
        }
        let id = b["id"].as_str().ok_or_else(bad)?.to_owned();
        let a = b["values"].as_array().ok_or_else(bad)?;
        let values = a
            .iter()
            .map(|x| x.as_f64().filter(|n| n.is_finite()).ok_or_else(bad))
            .collect::<Result<Vec<_>, _>>()?;
        balls.push(Ball { id, stage, values });
    }
    let h = Hopper { id, balls };
    validate_hoppers(std::slice::from_ref(&h), stage).map_err(|e| err(ErrorKind::Stage, e))?;
    Ok(h)
}
impl MicroInput {
    pub fn from_value(v: Value) -> Result<Self, MicroError> {
        let c = &v["config"];
        let s = &c["shape"];
        if !exact_keys(
            c,
            &["hopperId", "seed", "cycles", "shape", "diversityPasses"],
        ) || !exact_keys(s, &["codeLines", "constants", "variables"])
        {
            return Err(config_error());
        }
        let hopper = c["hopperId"]
            .as_str()
            .filter(|x| uuid(x))
            .ok_or_else(config_error)?;
        let seed = c["seed"]
            .as_str()
            .filter(|x| {
                x.len() == 32
                    && x.bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            })
            .ok_or_else(config_error)?
            .to_owned();
        let cycles = integer(&c["cycles"], 1., 1_000_000.).ok_or_else(config_error)?;
        let shape = Shape {
            code_lines: integer(&s["codeLines"], 1., 10000.).ok_or_else(config_error)? as usize,
            constants: integer(&s["constants"], 1., 1000.).ok_or_else(config_error)? as usize,
            variables: integer(&s["variables"], 1., 1000.).ok_or_else(config_error)? as usize,
        };
        let diversity_passes =
            integer(&c["diversityPasses"], 0., 100000.).ok_or_else(config_error)?;
        if v["version"] != MICRO_VERSION
            || v["source"]["hopperId"] != hopper
            || v["practice"]["id"] != hopper
            || v["championship"]["id"] != hopper
        {
            return Err(err(ErrorKind::Source, "Micro source mismatch."));
        }
        // Hash strings are opaque commitments here, exactly as in MicroEngine.
        for field in [
            "name",
            "sourceSha256",
            "practiceSha256",
            "championshipSha256",
        ] {
            if !v["source"][field].is_string() {
                return Err(err(
                    ErrorKind::Source,
                    "Invalid typed Micro source metadata.",
                ));
            }
        }
        let practice = bucket(&v["practice"], Stage::Practice)?;
        let championship = bucket(&v["championship"], Stage::Championship)?;
        let b = &v["birth"];
        let profile = assert_initialization_profile(
            &b["initialization"],
            tournamentai_initialization_v1::Shape {
                constants: shape.constants as f64,
                variables: shape.variables as f64,
            },
        )
        .map_err(|e| err(ErrorKind::Initialization, e))?;
        if profile.sources.len() != 1
            || profile.sources[0].hopper_id != hopper
            || b["diversityPasses"].as_f64() != Some(diversity_passes as f64)
        {
            return Err(err(
                ErrorKind::Initialization,
                "Micro initialization mismatch.",
            ));
        }
        let number = |key| b[key].as_f64().unwrap_or(f64::NAN);
        let birth = BirthSpec {
            constant_min: number("constantMin"),
            constant_max: number("constantMax"),
            variable_min: number("variableMin"),
            variable_max: number("variableMax"),
            diversity_passes: diversity_passes as f64,
            initialization: profile,
        };
        Ok(Self {
            config: Config {
                cycles,
                shape,
                diversity_passes,
            },
            config_json: c.clone(),
            birth,
            birth_json: b.clone(),
            source: v["source"].clone(),
            seed,
            practice: Arc::new(practice),
            championship: Arc::new(championship),
        })
    }
    pub fn config(&self) -> Config {
        self.config
    }
    /// Independent run metadata; the verified, immutable stage allocations are shared.
    /// No scientific defaults, seed expansion or initialization mathematics change.
    pub fn with_run(&self, seed: &str, cycles: u64) -> Result<Self, MicroError> {
        if seed.len() != 32
            || !seed
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            || !(1..=1_000_000).contains(&cycles)
        {
            return Err(config_error());
        }
        let mut config_json = self.config_json.clone();
        config_json["seed"] = json!(seed);
        config_json["cycles"] = json!(cycles);
        Ok(Self {
            config: Config {
                cycles,
                ..self.config
            },
            config_json,
            birth: self.birth.clone(),
            birth_json: self.birth_json.clone(),
            source: self.source.clone(),
            seed: seed.into(),
            practice: self.practice.clone(),
            championship: self.championship.clone(),
        })
    }
    pub fn configuration(&self) -> &Value {
        &self.config_json
    }
    /// Retain the complete scientific setup without retaining a second Ball array.
    pub fn run_metadata(&self) -> Value {
        json!({"version":MICRO_VERSION,"config":self.config_json,"birth":self.birth_json,"source":self.source})
    }
    pub fn shares_stages_with(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.practice, &other.practice)
            && Arc::ptr_eq(&self.championship, &other.championship)
    }
    pub fn practice(&self) -> &Hopper {
        &self.practice
    }
    pub fn championship(&self) -> &Hopper {
        &self.championship
    }
}
