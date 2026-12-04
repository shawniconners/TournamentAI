use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    cell::RefCell,
    fs,
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
};
use tournamentai_felt_v1::{Instruction, Racket};
use tournamentai_gen0_v2::{
    assert_player, canonical_player, player_fingerprint, player_to_value, validate_player,
    BirthSpec, Mutation,
};
use tournamentai_initialization_v1::{profile_from_sources, InitializationSource};
use tournamentai_random_v1::{stream, Rng};
use tournamentai_reproduction_v2::*;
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
fn shape(v: &Value) -> Shape {
    Shape {
        code_lines: v["codeLines"].as_u64().unwrap() as usize,
        constants: v["constants"].as_u64().unwrap() as usize,
        variables: v["variables"].as_u64().unwrap() as usize,
    }
}
fn floats(v: &Value) -> Vec<f64> {
    v.as_array().unwrap().iter().map(read).collect()
}
fn unchecked(v: &Value) -> Player {
    Player {
        racket: Racket {
            instructions: v["racket"]["instructions"]
                .as_array()
                .unwrap()
                .iter()
                .map(|i| Instruction {
                    op: read(&i["op"]) as u8,
                    dst: read(&i["dst"]) as usize,
                    a: read(&i["a"]) as usize,
                    b: read(&i["b"]) as usize,
                })
                .collect(),
            constants: floats(&v["racket"]["constants"]),
            variables: floats(&v["racket"]["variables"]),
        },
        dna: floats(&v["dna"]),
        mutation: Mutation {
            racket_swap: floats(&v["mutation"]["racketSwap"]),
            racket_replace: floats(&v["mutation"]["racketReplace"]),
            dna_redistribute: floats(&v["mutation"]["dnaRedistribute"]),
        },
    }
}
fn encoded_player(p: &Player) -> Value {
    let mut v = encode(player_to_value(p));
    v["racket"]["constants"] = json!(p
        .racket
        .constants
        .iter()
        .copied()
        .map(n)
        .collect::<Vec<_>>());
    v["racket"]["variables"] = json!(p
        .racket
        .variables
        .iter()
        .copied()
        .map(n)
        .collect::<Vec<_>>());
    v["dna"] = json!(p.dna.iter().copied().map(n).collect::<Vec<_>>());
    for (name, w) in [
        ("racketSwap", &p.mutation.racket_swap),
        ("racketReplace", &p.mutation.racket_replace),
        ("dnaRedistribute", &p.mutation.dna_redistribute),
    ] {
        v["mutation"][name] = json!(w.iter().copied().map(n).collect::<Vec<_>>());
    }
    v
}
fn birth(v: &Value) -> ReproductionBirth {
    ReproductionBirth {
        initialization: v
            .get("initialization")
            .filter(|x| !x.is_null())
            .map(|x| serde_json::from_value(x.clone()).unwrap()),
    }
}
fn event(records: &RefCell<Vec<Value>>, e: StreamEvent) {
    match e {
        StreamEvent::Created { id, path, state } => {
            let mut records = records.borrow_mut();
            assert_eq!(id, records.len());
            records.push(json!({"path":path,"initialState":state,"finalState":state,"draws":0,"wordSha256":format!("{:x}",Sha256::new().finalize())}));
        }
        StreamEvent::Finished { id, state } => {
            let mut records = records.borrow_mut();
            let r = &mut records[id];
            let before: [u32; 4] = serde_json::from_value(r["initialState"].clone()).unwrap();
            let mut rng = Rng::new(before);
            let mut digest = Sha256::new();
            for draws in 0..=1_000_000 {
                if rng.state() == state {
                    r["finalState"] = json!(state);
                    r["draws"] = json!(draws);
                    r["wordSha256"] = json!(format!("{:x}", digest.finalize()));
                    return;
                }
                digest.update(rng.next_u32().to_be_bytes());
            }
            panic!("Test word replay limit");
        }
    }
}
fn execute(r: &Value) -> Value {
    let s = shape(&r["shape"]);
    let mut a = unchecked(&r["a"]);
    let mut b = r.get("b").map(unchecked).unwrap_or_else(|| a.clone());
    let mut post = None;
    if let Some(t) = r.get("postTennis") {
        let hs: Vec<tournamentai_tennis_v8::Hopper> =
            serde_json::from_value(t["hoppers"].clone()).unwrap();
        let mut rs = [a.racket.clone(), b.racket.clone()];
        let result = tournamentai_tennis_v8::play_match(
            &mut rs,
            s,
            &hs,
            tournamentai_tennis_v8::Stage::Practice,
            t["seed"].as_str().unwrap(),
            t["id"].as_str().unwrap(),
        )
        .unwrap();
        let [ra, rb] = rs;
        a.racket = ra;
        b.racket = rb;
        post = Some(
            json!({"result":encode(serde_json::to_value(result).unwrap()),"parents":[encoded_player(&a),encoded_player(&b)]}),
        );
    }
    let child = r.get("child").map(unchecked).unwrap_or_else(|| a.clone());
    let before = json!([
        encoded_player(&a),
        encoded_player(&b),
        encoded_player(&child)
    ]);
    let records = RefCell::new(Vec::new());
    let mut observer = |e| event(&records, e);
    let key = r["key"].as_str().unwrap();
    let v = birth(&r["birth"]);
    let result = match r["op"].as_str().unwrap() {
        "inherit" => inherit_observed(&a, &b, s, key, Version::V2, &mut observer),
        "mutate" => mutate_observed(&child, s, &v, key, Version::V2, &mut observer),
        "full" => reproduce_player_observed(&a, &b, s, &v, key, Version::V2, &mut observer),
        _ => panic!("Unknown operation"),
    };
    let unchanged = before
        == json!([
            encoded_player(&a),
            encoded_player(&b),
            encoded_player(&child)
        ]);
    assert!(unchanged);
    let mut out = match result {
        Ok(p) => {
            // Observing cannot alter the ordinary production path.
            let ordinary = match r["op"].as_str().unwrap() {
                "inherit" => inherit(&a, &b, s, key, Version::V2),
                "mutate" => mutate(&child, s, &v, key, Version::V2),
                _ => reproduce_player(&a, &b, s, &v, key, Version::V2),
            }
            .unwrap();
            assert_eq!(encoded_player(&p), encoded_player(&ordinary));
            json!({"ok":true,"player":encoded_player(&p),"constantsBits32":p.racket.constants.iter().map(|x|format!("{:08x}",(*x as f32).to_bits())).collect::<Vec<_>>(),"variablesBits32":p.racket.variables.iter().map(|x|format!("{:08x}",(*x as f32).to_bits())).collect::<Vec<_>>(),"canonicalPlayer":canonical_player(&p),"fingerprint":player_fingerprint(&p),"validation":validate_player(&p,s),"inputsUnchanged":unchanged,"streams":records.into_inner()})
        }
        Err(e) => {
            json!({"ok":false,"error":e.0,"inputsUnchanged":unchanged,"streams":records.into_inner()})
        }
    };
    if let Some(p) = post {
        out["postTennis"] = p;
    }
    out
}
fn oracle(requests: &[Value]) -> Value {
    let mut child = Command::new("node")
        .arg(root().join("tests/parity/scripts/reproduction-oracle.mjs"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let bytes = serde_json::to_vec(requests).unwrap();
    let writer = std::thread::spawn(move || input.write_all(&bytes).unwrap());
    let out = child.wait_with_output().unwrap();
    writer.join().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}
fn setup(s: Shape, m: f64, passes: f64, seed: &str) -> (Player, Player, BirthSpec) {
    let mut init = profile_from_sources(
        &[InitializationSource {
            hopper_id: "synthetic".into(),
            value_p95_absolute: m,
        }],
        tournamentai_initialization_v1::Shape {
            constants: s.constants.max(1) as f64,
            variables: s.variables.max(1) as f64,
        },
    )
    .unwrap();
    if s.constants == 0 {
        init.constants.clear();
    }
    if s.variables == 0 {
        init.variables.clear();
    }
    let b = BirthSpec {
        constant_min: -1.,
        constant_max: 1.,
        variable_min: -1.,
        variable_max: 1.,
        diversity_passes: passes,
        initialization: init,
    };
    let a = tournamentai_gen0_v2::create_initial_player(s, &b, seed, 0.).unwrap();
    let p = tournamentai_gen0_v2::create_initial_player(s, &b, seed, 1.).unwrap();
    (a, p, b)
}
fn request(op: &str, a: &Player, b: &Player, s: Shape, birth: &BirthSpec, key: &str) -> Value {
    json!({"op":op,"a":player_to_value(a),"b":player_to_value(b),"shape":{"codeLines":s.code_lines,"constants":s.constants,"variables":s.variables},"birth":{"constantMin":birth.constant_min,"constantMax":birth.constant_max,"variableMin":birth.variable_min,"variableMax":birth.variable_max,"diversityPasses":birth.diversity_passes,"initialization":birth.initialization},"key":key})
}
fn only(n: usize, i: usize) -> Vec<f64> {
    let mut w = vec![0.; n];
    w[i] = n as f64;
    w
}

#[test]
fn human_stop_interrupts_inheritance_and_mutation_without_changing_parents() {
    use std::{
        sync::{
            atomic::{AtomicBool, Ordering},
            Arc,
        },
        time::{Duration, Instant},
    };
    let s = Shape {
        code_lines: 1000,
        constants: 1000,
        variables: 1000,
    };
    let key = "a".repeat(32);
    let (a, b, birth) = setup(s, 10., 0., &key);
    let before = (canonical_player(&a), canonical_player(&b));
    for mutation in [false, true] {
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let mut observed = false;
        let mut observer = |_: StreamEvent| {
            observed = true;
            flag.store(true, Ordering::Release);
        };
        let now = Instant::now();
        let result = tournamentai_execution_control::scoped(cancel, || {
            if mutation {
                mutate_observed(
                    &a,
                    s,
                    &ReproductionBirth::from(&birth),
                    &key,
                    Version::V2,
                    &mut observer,
                )
            } else {
                inherit_observed(&a, &b, s, &key, Version::V2, &mut observer)
            }
        });
        assert!(observed);
        assert!(result.unwrap_err().0.contains("execution interrupted"));
        assert!(now.elapsed() < Duration::from_secs(5));
        assert_eq!((canonical_player(&a), canonical_player(&b)), before);
        println!(
            "active {} cancellation confirmed in {:?}",
            if mutation { "mutation" } else { "inheritance" },
            now.elapsed()
        );
    }
}

#[test]
fn frozen_javascript_vectors_regenerate_byte_exactly_and_match_rust() {
    let bytes = fs::read(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/reference-vectors.json"),
    )
    .unwrap();
    let out = Command::new("node")
        .arg(root().join("tests/parity/scripts/reproduction-oracle.mjs"))
        .arg("--vectors")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(bytes, out.stdout);
    let f: Value = serde_json::from_slice(&bytes).unwrap();
    for (i, v) in f["vectors"].as_array().unwrap().iter().enumerate() {
        assert_eq!(execute(&v["request"]), v["expected"], "Frozen case {i}");
    }
}

#[test]
fn existing_frozen_post_practice_inherited_children_and_fingerprints() {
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
        let fhash = manifest["files"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["name"] == name)
            .unwrap();
        assert_eq!(tournamentai_gen0_v2::sha256(&text), fhash["sha256"]);
        let f: Value = serde_json::from_str(&text).unwrap();
        let s = shape(&f["input"]["config"]["shape"]);
        let birth = birth(&f["input"]["birth"]);
        for c in f["cycles"].as_array().unwrap() {
            let r = &c["reproduction"];
            let a = unchecked(&r["winnerParent"]["player"]);
            let b = unchecked(&r["loserParent"]["player"]);
            let before = (a.clone(), b.clone());
            let key = r["key"].as_str().unwrap();
            let inherited = inherit(&a, &b, s, key, Version::V2).unwrap();
            let child = mutate(&inherited, s, &birth, key, Version::V2).unwrap();
            let combined = reproduce_player(&a, &b, s, &birth, key, Version::V2).unwrap();
            assert_eq!((a, b), before);
            for (p, saved) in [
                (&inherited, &r["inherited"]),
                (&child, &r["child"]),
                (&combined, &r["child"]),
            ] {
                assert_eq!(
                    encoded_player(p),
                    encoded_player(&unchecked(&saved["player"]))
                );
                assert_eq!(
                    canonical_player(p),
                    saved["canonicalPlayer"].as_str().unwrap()
                );
                assert_eq!(
                    player_fingerprint(p),
                    saved["fingerprint"].as_str().unwrap()
                );
                for (values, field) in [
                    (&p.racket.constants, "constantsBits32"),
                    (&p.racket.variables, "variablesBits32"),
                ] {
                    assert_eq!(
                        values
                            .iter()
                            .map(|v| format!("{:08x}", (*v as f32).to_bits()))
                            .collect::<Vec<_>>(),
                        saved[field]
                            .as_array()
                            .unwrap()
                            .iter()
                            .map(|v| v.as_str().unwrap())
                            .collect::<Vec<_>>()
                    );
                }
            }
            count += 1;
        }
    }
    println!("Frozen reproduction parity: {count} post-Practice parent pairs, inherited and final children, canonical bytes, SHA-256 and float32 bits matched.");
}

#[test]
fn inheritance_snapshot_group_destination_band_and_mass_invariants() {
    let s = Shape {
        code_lines: 4,
        constants: 2,
        variables: 2,
    };
    let n = 8;
    let (mut a, mut b, birth) = setup(s, 37., 0., "synthetic/invariants");
    let rb = ReproductionBirth::from(&birth);
    a.dna = only(n, 0);
    b.dna = only(n, 7);
    a.mutation.racket_swap = only(n, 1);
    b.mutation.racket_swap = only(n, 6);
    let inherited = inherit(&a, &b, s, "synthetic/ties", Version::V2).unwrap();
    assert_eq!(inherited.dna, vec![4., 0., 0., 0., 0., 0., 0., 4.]);
    assert_eq!(inherited.racket.instructions[0], a.racket.instructions[0]);
    assert_eq!(inherited.racket.variables[1], b.racket.variables[1]);
    assert_eq!(
        inherited.mutation.racket_swap,
        vec![0., 4., 0., 0., 0., 0., 4., 0.]
    );
    // Saturated triggers: SWAP constants only, REPLACE instruction, DNA pair.
    a.mutation = Mutation {
        racket_swap: only(n, 4),
        racket_replace: only(n, 0),
        dna_redistribute: only(n, 7),
    };
    let before = a.clone();
    for i in 0..64 {
        let p = mutate(&a, s, &rb, &format!("synthetic/snapshot/{i}"), Version::V2).unwrap();
        assert_eq!(
            p.racket.constants,
            a.racket.constants.iter().copied().rev().collect::<Vec<_>>()
        );
        assert_eq!(p.racket.variables, a.racket.variables);
        assert_player(&p, s).unwrap();
        for w in [
            &p.dna,
            &p.mutation.racket_swap,
            &p.mutation.racket_replace,
            &p.mutation.dna_redistribute,
        ] {
            assert_eq!(w.iter().sum::<f64>(), n as f64);
            assert!(w.iter().all(|x| x.fract() == 0. && *x >= 0.));
        }
        for w in [
            &p.mutation.racket_swap,
            &p.mutation.racket_replace,
            &p.mutation.dna_redistribute,
        ] {
            assert!(w.iter().filter(|&&x| x > 0.).count() <= 2);
        }
    }
    assert_eq!(a, before);
    for target in [
        s.code_lines,
        s.code_lines + s.constants - 1,
        s.code_lines + s.constants,
        n - 1,
    ] {
        let mut p = a.clone();
        p.mutation.racket_replace = only(n, target);
        p.mutation.racket_swap = only(n, target);
        p.racket
            .constants
            .fill(tournamentai_felt_v1::felt_num(1e30));
        p.racket
            .variables
            .fill(tournamentai_felt_v1::felt_num(1e30));
        let out = mutate(&p, s, &rb, "synthetic/destination", Version::V2).unwrap();
        let constant = target < s.code_lines + s.constants;
        let offset = if constant {
            target - s.code_lines
        } else {
            target - s.code_lines - s.constants
        };
        let bands = if constant {
            &birth.initialization.constants
        } else {
            &birth.initialization.variables
        };
        let band = tournamentai_initialization_v1::band_at(bands, offset as f64).unwrap();
        let [lo, hi] = tournamentai_initialization_v1::felt_bounds(band);
        let xs = if constant {
            &out.racket.constants
        } else {
            &out.racket.variables
        };
        assert!(xs[offset] >= lo && xs[offset] <= hi);
        assert!(xs
            .iter()
            .enumerate()
            .all(|(j, x)| j == offset || *x == tournamentai_felt_v1::felt_num(1e30)));
    }
    // A child may legitimately equal its parents (N=1, zero-width band).
    let one = Shape {
        code_lines: 0,
        constants: 0,
        variables: 1,
    };
    let (mut p, _, mut b) = setup(one, 0., 0., "synthetic/same");
    p.racket.variables[0] = 0.;
    b.initialization.variables[0].min = 0.;
    b.initialization.variables[0].max = 0.;
    assert_eq!(
        reproduce_player(
            &p,
            &p,
            one,
            &ReproductionBirth::from(&b),
            "synthetic/unchanged",
            Version::V2
        )
        .unwrap(),
        p
    );
}

#[test]
fn thousands_of_exact_children_phases_rng_words_errors_and_post_tennis_parents() {
    let mut requests = Vec::new();
    let mut rng = stream("synthetic-reproduction-v2", "corpus").unwrap();
    for i in 0..4096 {
        let seed = format!("{:032x}", i + 1);
        let s = Shape {
            code_lines: 1 + rng.uniform_int(12).unwrap() as usize,
            constants: 1 + rng.uniform_int(7).unwrap() as usize,
            variables: 1 + rng.uniform_int(7).unwrap() as usize,
        };
        let e = rng.uniform_int(77).unwrap() as i32 - 37;
        let m = tournamentai_initialization_v1::band_magnitude(f64::from(e));
        let (a, b, birth) = setup(s, m, f64::from(rng.uniform_int(9).unwrap()), &seed);
        let key=format!("{seed}|micro-league-v2|parents/original/0-original/1|practice-main/{i}/reproduction/pair/0/child/0");
        let mut r = request("full", &a, &b, s, &birth, &key);
        if i % 16 == 0 {
            r["postTennis"] = json!({"seed":seed,"id":format!("synthetic/practice/{i}"),"hoppers":[{"id":"synthetic","balls":[{"id":"a","stage":"practice","values":vec![0.25;100]},{"id":"b","stage":"practice","values":vec![-0.75;100]}]}]});
        }
        if i < 128 {
            let mut inherit = r.clone();
            inherit["op"] = json!("inherit");
            requests.push(inherit);
            let mut mutate = r.clone();
            mutate["op"] = json!("mutate");
            requests.push(mutate);
        }
        requests.push(r);
    }
    // Force every structural boundary, independent array, group size and snapshot pattern.
    for s in [
        Shape {
            code_lines: 0,
            constants: 0,
            variables: 1,
        },
        Shape {
            code_lines: 0,
            constants: 1,
            variables: 1,
        },
        Shape {
            code_lines: 1,
            constants: 1,
            variables: 1,
        },
        Shape {
            code_lines: 3,
            constants: 2,
            variables: 2,
        },
        Shape {
            code_lines: 9,
            constants: 1,
            variables: 3,
        },
    ] {
        let (mut a, mut b, birth) = setup(s, 5700000., 0., "synthetic/boundaries");
        let n = tournamentai_gen0_v2::structural_count(s);
        a.dna = only(n, 0);
        b.dna = only(n, n - 1);
        for target in 0..n {
            for i in 0..8 {
                a.mutation = Mutation {
                    racket_swap: only(n, target),
                    racket_replace: only(n, target),
                    dna_redistribute: only(n, target),
                };
                b.mutation = Mutation {
                    racket_swap: only(n, (target + 1) % n),
                    racket_replace: only(n, (target + 2) % n),
                    dna_redistribute: only(n, (target + 3) % n),
                };
                for op in ["inherit", "mutate", "full"] {
                    requests.push(request(
                        op,
                        &a,
                        &b,
                        s,
                        &birth,
                        &format!("synthetic/forced/{n}/{target}/{i}"),
                    ));
                }
            }
        }
    }
    // N=0 helper behavior and a no-change child are legitimate lower-level edges.
    let zero = Shape {
        code_lines: 0,
        constants: 0,
        variables: 0,
    };
    let (a, b, birth) = setup(zero, 0., 0., "synthetic/zero");
    for op in ["inherit", "mutate", "full"] {
        requests.push(request(op, &a, &b, zero, &birth, "synthetic/zero"));
    }
    let one = Shape {
        code_lines: 0,
        constants: 0,
        variables: 1,
    };
    let (mut a, _, mut birth) = setup(one, 0., 0., "synthetic/same");
    a.racket.variables[0] = 0.;
    birth.initialization.variables[0].min = 0.;
    birth.initialization.variables[0].max = 0.;
    requests.push(request("full", &a, &a, one, &birth, "synthetic/same"));
    // Large shape: saturated arrays avoid a huge test-only tie trace.
    let s = Shape {
        code_lines: 4000,
        constants: 4000,
        variables: 4000,
    };
    let (mut a, b, birth) = setup(s, 37., 0., "synthetic/large");
    a.mutation = Mutation {
        racket_swap: only(12000, 3999),
        racket_replace: only(12000, 8000),
        dna_redistribute: only(12000, 11999),
    };
    requests.push(request("mutate", &a, &b, s, &birth, "synthetic/large"));
    let s = Shape {
        code_lines: 8,
        constants: 4,
        variables: 4,
    };
    let (a, b, birth) = setup(s, 37., 3., "synthetic/invalid");
    for key in ["", " ", "é", "e\u{301}", "\u{1f600}|/key"] {
        requests.push(request("full", &a, &b, s, &birth, key));
    }
    for op in ["inherit", "mutate", "full"] {
        for field in ["dna", "racketSwap", "racketReplace", "dnaRedistribute"] {
            for value in [
                json!(vec![0; 16]),
                json!(vec![1; 15]),
                json!([]),
                json!(vec![n(f64::NAN); 16]),
                json!(vec![n(f64::INFINITY); 16]),
                json!(vec![n(-1.); 16]),
                json!(vec![n(0.5); 16]),
            ] {
                let mut r = request(op, &a, &b, s, &birth, "synthetic/corruption");
                if field == "dna" {
                    r["a"]["dna"] = value;
                } else {
                    r["a"]["mutation"][field] = value;
                }
                requests.push(r);
            }
        }
        let mut r = request(op, &a, &b, s, &birth, "synthetic/profile-missing");
        r["birth"]["initialization"] = json!(null);
        requests.push(r);
        for field in ["constants", "variables"] {
            for v in [n(-0.), n(0.1), n(f64::NAN), n(f64::INFINITY)] {
                let mut r = request(op, &a, &b, s, &birth, "synthetic/non-felt");
                r["a"]["racket"][field][0] = v;
                requests.push(r);
            }
        }
        let mut r = request(op, &a, &b, s, &birth, "synthetic/missing-structure");
        r["a"]["racket"]["constants"] = json!([]);
        requests.push(r);
    }
    for target in [0, 7, 8, 11, 12, 15] {
        let mut p = a.clone();
        p.mutation = Mutation {
            racket_swap: only(16, target),
            racket_replace: only(16, target),
            dna_redistribute: only(16, target),
        };
        for kind in ["missing", "reversed", "envelopes"] {
            let mut r = request(
                "mutate",
                &p,
                &b,
                s,
                &birth,
                &format!("synthetic/band/{target}/{kind}"),
            );
            if kind == "missing" {
                r["birth"]["initialization"]["constants"] = json!([]);
                r["birth"]["initialization"]["variables"] = json!([]);
            } else if kind == "reversed" {
                for field in ["constants", "variables"] {
                    for band in r["birth"]["initialization"][field].as_array_mut().unwrap() {
                        band["min"] = json!(1);
                        band["max"] = json!(-1);
                    }
                }
            } else {
                r["birth"]["constantMin"] = n(f64::NAN);
                r["birth"]["constantMax"] = n(f64::NEG_INFINITY);
                r["birth"]["variableMin"] = n(f64::INFINITY);
                r["birth"]["variableMax"] = n(-1.);
            }
            requests.push(r);
        }
    }
    let mut digests = Vec::new();
    let mut errors = 0;
    let mut children = 0;
    let mut post_count = 0;
    let mut streams = 0usize;
    let mut words = 0u64;
    for (batch_index, batch) in requests.chunks(64).enumerate() {
        let expected = oracle(batch);
        digests.push(expected["resultSha256"].as_str().unwrap().to_owned());
        for (i, (r, want)) in batch
            .iter()
            .zip(expected["results"].as_array().unwrap())
            .enumerate()
        {
            let got = execute(r);
            assert_eq!(&got, want, "Live case {}: {r}", batch_index * 64 + i);
            if got["ok"] == true {
                children += 1;
            } else {
                errors += 1;
            }
            if got.get("postTennis").is_some() {
                post_count += 1;
            }
            let ts = got["streams"].as_array().unwrap();
            streams += ts.len();
            words += ts.iter().map(|t| t["draws"].as_u64().unwrap()).sum::<u64>();
        }
    }
    println!("Exact JS/Rust reproduction parity: {} cases, {children} complete outputs, {errors} matching errors, {post_count} post-tennis cases, {streams} streams, {words} words; transcript SHA-256 {}",requests.len(),tournamentai_gen0_v2::sha256(&digests.join("\n")));
}
