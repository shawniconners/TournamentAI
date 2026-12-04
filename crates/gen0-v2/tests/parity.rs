use serde_json::{json, Value};
use std::{
    fs,
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
};
use tournamentai_gen0_v2::*;
use tournamentai_initialization_v1::{
    profile_from_sources, InitializationProfile, InitializationSource,
};
use tournamentai_random_v1::{stream, Rng};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}
fn bits(x: f64) -> String {
    if x.is_nan() {
        "NaN".into()
    } else {
        format!("{:016x}", x.to_bits())
    }
}
fn n(x: f64) -> Value {
    json!({"$f64":bits(x)})
}
fn read(v: &Value) -> f64 {
    if let Some(s) = v["$f64"].as_str() {
        if s == "NaN" {
            f64::NAN
        } else {
            f64::from_bits(u64::from_str_radix(s, 16).unwrap())
        }
    } else {
        v.as_f64().unwrap_or(f64::NAN)
    }
}
fn encode(v: Value) -> Value {
    match v {
        Value::Number(x) => n(x.as_f64().unwrap()),
        Value::Array(a) => Value::Array(a.into_iter().map(encode).collect()),
        Value::Object(o) => Value::Object(o.into_iter().map(|(k, v)| (k, encode(v))).collect()),
        x => x,
    }
}
fn decode_json(v: &Value) -> Value {
    if v.get("$f64").is_some() {
        return json!(read(v));
    }
    match v {
        Value::Array(a) => Value::Array(a.iter().map(decode_json).collect()),
        Value::Object(o) => {
            Value::Object(o.iter().map(|(k, v)| (k.clone(), decode_json(v))).collect())
        }
        x => x.clone(),
    }
}
fn shape(v: &Value) -> Shape {
    Shape {
        code_lines: v["codeLines"].as_u64().unwrap() as usize,
        constants: v["constants"].as_u64().unwrap() as usize,
        variables: v["variables"].as_u64().unwrap() as usize,
    }
}
fn birth(r: &Value, s: Shape) -> Result<BirthSpec, PlayerError> {
    let (p, b) = if let Some(b) = r.get("birth") {
        let init: InitializationProfile =
            serde_json::from_value(b["initialization"].clone()).unwrap();
        (init, b.clone())
    } else {
        let sources = r["sources"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| InitializationSource {
                hopper_id: x["hopperId"].as_str().unwrap().into(),
                value_p95_absolute: read(&x["valueP95Absolute"]),
            })
            .collect::<Vec<_>>();
        let p = profile_from_sources(
            &sources,
            tournamentai_initialization_v1::Shape {
                constants: s.constants as f64,
                variables: s.variables as f64,
            },
        )
        .map_err(|e| PlayerError(e.0))?;
        let c = p.working_ceiling;
        let mut b = json!({"constantMin":-c,"constantMax":c,"variableMin":-c,"variableMax":c,"diversityPasses":r["passes"]});
        if let Some(o) = r["envelope"].as_object() {
            for (k, v) in o {
                b[k] = v.clone();
            }
        }
        (p, b)
    };
    Ok(BirthSpec {
        constant_min: read(&b["constantMin"]),
        constant_max: read(&b["constantMax"]),
        variable_min: read(&b["variableMin"]),
        variable_max: read(&b["variableMax"]),
        diversity_passes: read(&b["diversityPasses"]),
        initialization: p,
    })
}
fn draws(before: [u32; 4], after: [u32; 4]) -> usize {
    let mut rng = Rng::new(before);
    for n in 0..=1_000_000 {
        if rng.state() == after {
            return n;
        }
        rng.next_u32();
    }
    panic!("Test draw observation limit")
}
fn trace(t: &StreamTrace) -> Value {
    json!({"path":t.path,"initialState":t.initial_state,"finalState":t.final_state,"draws":draws(t.initial_state,t.final_state)})
}
fn state(v: &Value) -> [u32; 4] {
    v.as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_u64().unwrap() as u32)
        .collect::<Vec<_>>()
        .try_into()
        .unwrap()
}
fn execute(r: &Value) -> Value {
    let result: Result<Value, PlayerError> = (|| {
        Ok(match r["op"].as_str().unwrap() {
            "create" => {
                let s = shape(&r["shape"]);
                let b = birth(r, s)?;
                let seed = r["seed"].as_str().unwrap();
                let index = read(&r["index"]);
                let c = create_initial_player_with_trace(s, &b, seed, index)?;
                let p = &c.player;
                let start = fingerprint_start(s, seed, 11.);
                json!({"player":encode(player_to_value(p)),"constantsBits32":p.racket.constants.iter().map(|x|format!("{:08x}",(*x as f32).to_bits())).collect::<Vec<_>>(),"variablesBits32":p.racket.variables.iter().map(|x|format!("{:08x}",(*x as f32).to_bits())).collect::<Vec<_>>(),"canonicalPlayer":canonical_player(p),"fingerprint":player_fingerprint(p),"fingerprintStart":start,"fingerprintStep":fingerprint_step(&start,index,p),"validation":validate_player(p,s),"streams":c.streams.iter().map(trace).collect::<Vec<_>>()})
            }
            "sequence" => {
                let s = shape(&r["shape"]);
                let b = birth(r, s)?;
                let seed = r["seed"].as_str().unwrap();
                let direct = create_initial_player(s, &b, seed, 10.)?;
                let start = fingerprint_start(s, seed, 11.);
                let mut chain = start.clone();
                let mut hashes = Vec::new();
                let mut last = None;
                for i in 0..=10 {
                    let p = create_initial_player(s, &b, seed, f64::from(i))?;
                    hashes.push(player_fingerprint(&p));
                    chain = fingerprint_step(&chain, f64::from(i), &p);
                    last = Some(p);
                }
                create_initial_player(s, &b, seed, 99.)?;
                let after = create_initial_player(s, &b, seed, 10.)?;
                assert_eq!(direct, last.unwrap());
                assert_eq!(direct, after);
                json!({"player10":encode(player_to_value(&direct)),"canonicalPlayer10":canonical_player(&direct),"fingerprints":hashes,"start":start,"chain":chain,"orderIndependent":true})
            }
            "uniform" | "instruction" => {
                let mut rng = Rng::new(state(&r["state"]));
                let initial = rng.state();
                let (value, extra) = if r["op"] == "uniform" {
                    let x = uniform_felt(read(&r["min"]), read(&r["max"]), &mut rng)?;
                    (n(x), Some(format!("{:08x}", (x as f32).to_bits())))
                } else {
                    let i = generate_instruction(shape(&r["shape"]), &mut rng)?;
                    (encode(json!({"op":i.op,"dst":i.dst,"a":i.a,"b":i.b})), None)
                };
                let mut result = json!({"value":value,"streams":[trace(&StreamTrace{path:"direct".into(),initial_state:initial,final_state:rng.state()})]});
                if let Some(bits) = extra {
                    result["bits32"] = json!(bits);
                }
                result
            }
            "path" => {
                json!({"value":initial_path(read(&r["index"]),r["purpose"].as_str().unwrap())})
            }
            "position" => {
                let s = shape(&r["shape"]);
                let p = position_kind(s, read(&r["offset"]));
                json!({"count":n(structural_count(s) as f64),"value":{"kind":p.kind,"offset":n(p.offset),"groupStart":n(p.group_start as f64),"groupSize":n(p.group_size as f64)}})
            }
            "validate" => {
                json!({"errors":validate_player_value(&decode_json(&r["player"]),shape(&r["shape"]))})
            }
            _ => panic!("Unknown action"),
        })
    })();
    match result {
        Ok(mut v) => {
            v["ok"] = json!(true);
            v["inputUnchanged"] = json!(true);
            v
        }
        Err(e) => json!({"ok":false,"error":e.0}),
    }
}
fn oracle(requests: &[Value]) -> Value {
    let mut child = Command::new("node")
        .arg(root().join("tests/parity/scripts/gen0-oracle.mjs"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let bytes = serde_json::to_vec(requests).unwrap();
    let writer = std::thread::spawn(move || input.write_all(&bytes).unwrap());
    let output = child.wait_with_output().unwrap();
    writer.join().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}
fn request(seed: &str, index: f64, l: usize, c: usize, v: usize, m: f64, passes: f64) -> Value {
    json!({"op":"create","seed":seed,"index":n(index),"shape":{"codeLines":l,"constants":c,"variables":v},"sources":[{"hopperId":"synthetic","valueP95Absolute":n(m)}],"passes":n(passes)})
}

#[test]
fn human_stop_interrupts_active_generation_zero_diversity() {
    use std::{
        sync::{
            atomic::{AtomicBool, Ordering},
            Arc,
        },
        time::{Duration, Instant},
    };
    let seed = "a".repeat(32);
    let q = request(&seed, 0., 1000, 1000, 1000, 10., 100000.);
    let s = shape(&q["shape"]);
    let b = birth(&q, s).unwrap();
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = cancel.clone();
    let timer = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(20));
        let now = Instant::now();
        flag.store(true, Ordering::Release);
        now
    });
    let result =
        tournamentai_execution_control::scoped(cancel, || create_initial_player(s, &b, &seed, 0.));
    let stopped = timer.join().unwrap();
    assert!(result.unwrap_err().0.contains("execution interrupted"));
    assert!(stopped.elapsed() < Duration::from_secs(5));
    println!(
        "active initialization cancellation confirmed in {:?}",
        stopped.elapsed()
    );
}

#[test]
fn frozen_new_vectors_match_unchanged_reference_byte_exactly() {
    let bytes = fs::read(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/reference-vectors.json"),
    )
    .unwrap();
    let output = Command::new("node")
        .arg(root().join("tests/parity/scripts/gen0-oracle.mjs"))
        .arg("--vectors")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(bytes, output.stdout);
    let fixture: Value = serde_json::from_slice(&bytes).unwrap();
    for (i, v) in fixture["vectors"].as_array().unwrap().iter().enumerate() {
        assert_eq!(
            execute(&v["request"]),
            v["expected"],
            "Frozen gen0 case {i}"
        );
    }
}

#[test]
fn original_frozen_scientific_generation_zero_players_and_hashes() {
    let manifest: Value = serde_json::from_slice(
        &fs::read(root().join("tests/reference-fixtures/manifest.json")).unwrap(),
    )
    .unwrap();
    let mut count = 0;
    for name in [
        "micro-v2-1-cycle.json",
        "micro-v2-3-cycles.json",
        "micro-v2-diverse-3-cycles.json",
    ] {
        let text = fs::read_to_string(root().join("tests/reference-fixtures").join(name)).unwrap();
        let hash = manifest["files"]
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["name"] == name)
            .unwrap()["sha256"]
            .as_str()
            .unwrap();
        assert_eq!(sha256(&text), hash);
        let fixture: Value = serde_json::from_str(&text).unwrap();
        let input = &fixture["input"];
        let s = shape(&input["config"]["shape"]);
        let r = json!({"birth":input["birth"]});
        let b = birth(&r, s).unwrap();
        let seed = input["config"]["seed"].as_str().unwrap();
        for (i, saved) in fixture["initialPlayers"]
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
        {
            let p = create_initial_player(s, &b, seed, i as f64).unwrap();
            assert_eq!(p, player_from_value(&saved["player"], s).unwrap());
            assert_eq!(
                canonical_player(&p),
                saved["canonicalPlayer"].as_str().unwrap()
            );
            assert_eq!(
                player_fingerprint(&p),
                saved["fingerprint"].as_str().unwrap()
            );
            assert_eq!(
                p.racket
                    .constants
                    .iter()
                    .map(|x| format!("{:08x}", (*x as f32).to_bits()))
                    .collect::<Vec<_>>(),
                saved["constantsBits32"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|x| x.as_str().unwrap())
                    .collect::<Vec<_>>()
            );
            assert_eq!(
                p.racket
                    .variables
                    .iter()
                    .map(|x| format!("{:08x}", (*x as f32).to_bits()))
                    .collect::<Vec<_>>(),
                saved["variablesBits32"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|x| x.as_str().unwrap())
                    .collect::<Vec<_>>()
            );
            count += 1;
        }
    }
    println!("Frozen scientific fixtures: {count} complete Generation 0 Players, canonical bytes, SHA-256 and exact float32 bits matched.");
}

#[test]
fn invariants_stream_independence_envelopes_validation_and_position_mapping() {
    let r = request("synthetic/invariants", 10., 8, 4, 4, 37., 0.);
    let s = shape(&r["shape"]);
    let b = birth(&r, s).unwrap();
    let p = create_initial_player(s, &b, "synthetic/invariants", 10.).unwrap();
    assert!(validate_player(&p, s).is_empty());
    assert_eq!(player_from_value(&player_to_value(&p), s).unwrap(), p);
    let mut changed = b.clone();
    changed.constant_min = f64::NAN;
    changed.constant_max = f64::NEG_INFINITY;
    changed.variable_min = f64::INFINITY;
    changed.variable_max = -1.;
    assert_eq!(
        create_initial_player(s, &changed, "synthetic/invariants", 10.).unwrap(),
        p
    );
    changed.diversity_passes = 7.;
    let diverse = create_initial_player(s, &changed, "synthetic/invariants", 10.).unwrap();
    assert_eq!(p.racket, diverse.racket);
    assert_ne!(p.dna, diverse.dna);
    let mass = structural_count(s) as f64;
    for xs in [
        &diverse.dna,
        &diverse.mutation.racket_swap,
        &diverse.mutation.racket_replace,
        &diverse.mutation.dna_redistribute,
    ] {
        assert_eq!(xs.len(), mass as usize);
        assert_eq!(xs.iter().sum::<f64>(), mass);
        assert!(xs.iter().all(|x| x.fract() == 0. && *x >= 0.));
    }
    assert_eq!(position_kind(s, 0.).kind, "instruction");
    assert_eq!(position_kind(s, 8.).kind, "constant");
    assert_eq!(position_kind(s, 12.).kind, "variable");
    assert_eq!(position_kind(s, 15.).offset, 3.);
    let mut invalid = p.clone();
    invalid.racket.constants[0] = -0.;
    invalid.racket.variables[0] = 0.1;
    invalid.racket.instructions[0].dst = s.variables;
    invalid.dna.fill(0.);
    invalid.mutation.racket_swap[0] = -1.;
    let errors = validate_player(&invalid, s);
    assert_eq!(errors.len(), 5);
    assert!(assert_player(&invalid, s).is_err());
    // Equal endpoints still consume a full unit53; reversed endpoints consume none.
    let mut rng = Rng::new([1, 2, 3, 4]);
    let mut expected = rng.clone();
    expected.unit53();
    assert_eq!(uniform_felt(0., 0., &mut rng).unwrap(), 0.);
    assert_eq!(rng, expected);
    assert!(uniform_felt(1., -1., &mut rng).is_err());
    assert_eq!(rng, expected);
    assert_eq!(
        initial_path(-0., "instructions"),
        "initial/player/0/instructions"
    );
    assert_eq!(
        initial_path(1e21, "instructions"),
        "initial/player/1e+21/instructions"
    );
}

#[test]
fn thousands_of_complete_players_canonical_bytes_fingerprints_and_stream_states() {
    let mut requests = Vec::new();
    let mut rng = stream("synthetic-gen0-v2", "corpus").unwrap();
    for i in 0..4096 {
        let seed = format!("{:032x}", i + 1);
        let l = rng.uniform_int(32).unwrap() as usize;
        let c = 1 + rng.uniform_int(24).unwrap() as usize;
        let v = 1 + rng.uniform_int(24).unwrap() as usize;
        let e = rng.uniform_int(77).unwrap() as i32 - 37;
        let m = (format!("1e{e}").parse::<f64>().unwrap() * (0.1 + 0.9 * rng.unit53()))
            .min(tournamentai_felt_v1::FLOAT32_MAX);
        let passes = f64::from(rng.uniform_int(11).unwrap());
        let index = if i % 4 == 0 {
            10.
        } else {
            f64::from(rng.uniform_int(100000).unwrap())
        };
        let mut r = request(&seed, index, l, c, v, m, passes);
        if i % 8 == 0 {
            r["sources"] = json!([{"hopperId":"\u{e000}","valueP95Absolute":n(m/2.)},{"hopperId":"\u{10000}","valueP95Absolute":n(m)}]);
        }
        if i % 16 == 0 {
            r["envelope"] = json!({"constantMin":n(f64::NAN),"constantMax":n(f64::NEG_INFINITY),"variableMin":n(f64::INFINITY),"variableMax":-1});
        }
        requests.push(r);
    }
    for e in -37..=39 {
        for (l, c, v) in [(1, 1, 1), (8, 4, 4), (13, 10, 7)] {
            for passes in [0., 1., 7.] {
                let m = tournamentai_initialization_v1::band_magnitude(f64::from(e));
                requests.push(request(
                    &format!("synthetic/scale/{e}"),
                    0.,
                    l,
                    c,
                    v,
                    m,
                    passes,
                ));
            }
        }
    }
    for (l, c, v) in [
        (4000, 4000, 4000),
        (4096, 1, 1),
        (1, 11998, 1),
        (1, 1, 11998),
        (3999, 4000, 4000),
    ] {
        for passes in [0., 3.] {
            requests.push(request("synthetic/large", 10., l, c, v, 5700000., passes));
        }
    }
    for passes in [f64::NAN, -1., -0., 0.5, 1.5, 100., 100000.] {
        requests.push(request("synthetic/passes", 0., 0, 1, 1, 1., passes));
    }
    for index in [
        -0.,
        0.,
        1.,
        10.,
        4294967295.,
        9007199254740991.,
        9007199254740992.,
        1e21,
        f64::MAX,
        -1.,
        0.5,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NAN,
    ] {
        requests.push(request("synthetic/indices", index, 1, 1, 1, 0., 3.));
        requests
            .push(json!({"op":"path","index":n(index),"purpose":"diversity/mutation/racketSwap"}));
    }
    requests.push(request("", 0., 1, 1, 1, 1., 0.));
    for i in 0..32 {
        let mut r = request(
            &format!("synthetic/order/{i}"),
            10.,
            8 + i % 5,
            4,
            4,
            37.,
            (i % 8) as f64,
        );
        r["op"] = json!("sequence");
        requests.push(r);
    }
    // Raw instructions and uniformFelt, preserving draw counts/states at edges.
    let special = [
        0.,
        -0.,
        0.1,
        -0.1,
        f64::from_bits(1),
        tournamentai_felt_v1::FLOAT32_MIN_NORMAL,
        tournamentai_felt_v1::FLOAT32_MAX,
        f64::MAX,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NAN,
    ];
    for (i, &lo) in special.iter().enumerate() {
        for (j, &hi) in special.iter().enumerate() {
            requests.push(json!({"op":"uniform","min":n(lo),"max":n(hi),"state":[i+1,j+1,3,4]}));
        }
    }
    for _ in 0..2048 {
        let raw = rng.next_u32();
        let lo = f64::from(f32::from_bits(raw));
        let hi = f64::from(f32::from_bits(rng.next_u32()));
        let state = [
            rng.next_u32(),
            rng.next_u32(),
            rng.next_u32(),
            rng.next_u32(),
        ];
        requests.push(json!({"op":"uniform","min":n(lo),"max":n(hi),"state":state}));
        requests.push(json!({"op":"instruction","shape":{"codeLines":8,"constants":1+rng.uniform_int(128).unwrap(),"variables":1+rng.uniform_int(128).unwrap()},"state":state}));
    }
    for variables in [0, 1, 2, 100, 12000] {
        requests.push(json!({"op":"instruction","shape":{"codeLines":1,"constants":1,"variables":variables},"state":[0,0,0,0]}));
    }
    // Corruption checks compare the entire ordered diagnostic list.
    let base = request("synthetic/validation", 0., 3, 2, 2, 37., 0.);
    let s = shape(&base["shape"]);
    let b = birth(&base, s).unwrap();
    let original =
        player_to_value(&create_initial_player(s, &b, "synthetic/validation", 0.).unwrap());
    for value in [json!(null), json!({}), json!(false), json!({"racket":null})] {
        requests.push(json!({"op":"validate","shape":base["shape"],"player":value}));
    }
    for field in ["instructions", "constants", "variables"] {
        for value in [json!(null), json!([]), json!([null])] {
            let mut p = original.clone();
            p["racket"][field] = value;
            requests.push(json!({"op":"validate","shape":base["shape"],"player":p}));
        }
    }
    for field in ["op", "dst", "a", "b"] {
        for value in [
            json!(-1),
            json!(0.5),
            json!(10000),
            json!("1"),
            json!(null),
            n(-0.),
            n(f64::NAN),
        ] {
            let mut p = original.clone();
            p["racket"]["instructions"][0][field] = value;
            requests.push(json!({"op":"validate","shape":base["shape"],"player":p}));
        }
    }
    for field in ["constants", "variables"] {
        for value in [
            n(-0.),
            json!(0.1),
            n(f64::NAN),
            n(f64::INFINITY),
            json!(1e-40),
            json!("0"),
            json!(false),
            json!(null),
            json!(0),
        ] {
            let mut p = original.clone();
            p["racket"][field][0] = value;
            requests.push(json!({"op":"validate","shape":base["shape"],"player":p}));
        }
    }
    for field in ["dna", "racketSwap", "racketReplace", "dnaRedistribute"] {
        for value in [
            json!(null),
            json!([]),
            json!([0, 0, 0, 0, 0, 0, 0]),
            json!([1, 1, 1, 1, 1, 1, 2]),
            json!([1, 1, 1, 1, 1, 1, -1]),
            json!([1, 1, 1, 1, 1, 1, 0.5]),
            json!([1, 1, 1, 1, 1, 1, "1"]),
        ] {
            let mut p = original.clone();
            if field == "dna" {
                p["dna"] = value;
            } else {
                p["mutation"][field] = value;
            }
            requests.push(json!({"op":"validate","shape":base["shape"],"player":p}));
        }
    }
    let mut multi = original.clone();
    multi["racket"]["instructions"] = json!([{"op":8}]);
    multi["racket"]["constants"] = json!([0.1]);
    multi["racket"]["variables"] = json!([n(-0.)]);
    multi["dna"] = json!(null);
    multi["mutation"] = json!(null);
    requests.push(json!({"op":"validate","shape":base["shape"],"player":multi}));
    for offset in [
        -1.,
        -0.,
        0.,
        2.,
        3.,
        4.,
        5.,
        6.,
        7.,
        0.5,
        f64::NAN,
        f64::INFINITY,
    ] {
        requests.push(json!({"op":"position","shape":base["shape"],"offset":n(offset)}));
    }
    let mut digest_parts = Vec::new();
    let mut errors = 0;
    let mut players = 0;
    let mut streams = 0;
    let mut words = 0u64;
    for (batch_index, batch) in requests.chunks(128).enumerate() {
        let expected = oracle(batch);
        digest_parts.push(expected["resultSha256"].as_str().unwrap().to_owned());
        for (i, (r, want)) in batch
            .iter()
            .zip(expected["results"].as_array().unwrap())
            .enumerate()
        {
            let got = execute(r);
            assert_eq!(&got, want, "Case {}: {}", batch_index * 128 + i, r);
            if got["ok"] == false {
                errors += 1;
            }
            if r["op"] == "create" && got["ok"] == true {
                players += 1;
            }
            if let Some(ts) = got["streams"].as_array() {
                streams += ts.len();
                for t in ts {
                    words += t["draws"].as_u64().unwrap();
                }
            }
        }
    }
    println!("Exact JS/Rust gen0 parity: {} cases, {players} complete Players, {errors} matching errors, {streams} streams, {words} words; transcript SHA-256 {}",requests.len(),sha256(&digest_parts.join("\n")));
}
