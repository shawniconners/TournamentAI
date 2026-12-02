use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    cell::{Cell, RefCell},
    fs,
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
};
use tournamentai_gen0_v2::{player_from_value, sha256};
use tournamentai_random_v1::{stream, Rng};
use tournamentai_tennis_v8::*;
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
fn side(v: &Value) -> Side {
    if v.as_u64().unwrap() == 0 {
        Side::Zero
    } else {
        Side::One
    }
}
fn floats(v: &Value) -> Vec<f64> {
    v.as_array().unwrap().iter().map(read).collect()
}
fn racket(v: &Value) -> Racket {
    Racket {
        instructions: v["instructions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| Instruction {
                op: i["op"].as_u64().unwrap() as u8,
                dst: i["dst"].as_u64().unwrap() as usize,
                a: i["a"].as_u64().unwrap() as usize,
                b: i["b"].as_u64().unwrap() as usize,
            })
            .collect(),
        constants: floats(&v["constants"]),
        variables: floats(&v["variables"]),
    }
}
fn racket_json(r: &Racket) -> Value {
    json!({"instructions":r.instructions.iter().map(|i|json!({"op":n(f64::from(i.op)),"dst":n(i.dst as f64),"a":n(i.a as f64),"b":n(i.b as f64)})).collect::<Vec<_>>(),"constants":r.constants.iter().copied().map(n).collect::<Vec<_>>(),"variables":r.variables.iter().copied().map(n).collect::<Vec<_>>()})
}
fn final_state(rs: &[Racket; 2]) -> Value {
    json!({"rackets":rs.iter().map(racket_json).collect::<Vec<_>>(),"variablesBits32":rs.iter().map(|r|r.variables.iter().map(|v|format!("{:08x}",(*v as f32).to_bits())).collect::<Vec<_>>()).collect::<Vec<_>>()})
}
fn hoppers(v: &Value) -> Vec<Hopper> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|h| Hopper {
            id: h["id"].as_str().unwrap().into(),
            balls: h["balls"]
                .as_array()
                .unwrap()
                .iter()
                .map(|b| Ball {
                    id: b["id"].as_str().unwrap().into(),
                    stage: if b["stage"] == "practice" {
                        Stage::Practice
                    } else {
                        Stage::Championship
                    },
                    values: floats(&b["values"]),
                })
                .collect(),
        })
        .collect()
}
fn stage(r: &Value) -> Stage {
    if r["stage"] == "championship" {
        Stage::Championship
    } else {
        Stage::Practice
    }
}
fn trace(path: &str, before: [u32; 4], after: [u32; 4]) -> Value {
    let mut probe = Rng::new(before);
    for count in 0..100 {
        if probe.state() == after {
            return json!({"path":path,"initialState":before,"finalState":after,"draws":count});
        }
        probe.next_u32();
    }
    panic!("Test RNG observation limit")
}
fn coin_trace(seed: &str, path: &str) -> Value {
    let mut rng = stream(seed, path).unwrap();
    let before = rng.state();
    rng.uniform_int(2).unwrap();
    trace(path, before, rng.state())
}
fn selection_trace(id: &str, index: f64, t: &SelectionTrace) -> Value {
    trace(
        &format!(
            "{id}/point/{}/random-point-v1",
            ryu_js::Buffer::new().format(index)
        ),
        t.initial_state,
        t.final_state,
    )
}
fn scripted(mode: &str, server: Side, index: u64, coined: bool) -> Side {
    match mode {
        "one" => Side::One,
        "server" => server,
        "alternating" => {
            if index.is_multiple_of(2) {
                Side::Zero
            } else {
                Side::One
            }
        }
        "firstGame" => {
            if coined || index.is_multiple_of(2) {
                Side::Zero
            } else {
                Side::One
            }
        }
        "firstSet" => {
            if index < 114 {
                server
            } else {
                Side::One
            }
        }
        "normalTB" => {
            if index < 48 && (index / 4) % 2 == 1 {
                Side::One
            } else {
                Side::Zero
            }
        }
        "threeSets" => {
            if (24..48).contains(&index) {
                Side::One
            } else {
                Side::Zero
            }
        }
        _ => Side::Zero,
    }
}
fn execute(r: &Value) -> Value {
    let rs = r
        .get("rackets")
        .map(|a| RefCell::new([racket(&a[0]), racket(&a[1])]));
    let streams = RefCell::new(Vec::<Value>::new());
    let mut calls = 0u64;
    let mut digest = Sha256::new();
    let seed = r["seed"].as_str().unwrap_or("");
    let id = r["id"].as_str().unwrap_or("");
    let result: Result<Value, TennisError> = (|| {
        Ok(match r["op"].as_str().unwrap() {
            "point" => {
                let server = side(&r["server"]);
                let s = shape(&r["shape"]);
                let limit = r["limit"].as_u64().unwrap_or(MAX_RALLY_SHOTS);
                let mut runner = |rk: &Racket, s: Shape, b: &[f64], prev: f64, vars: &[f64]| {
                    let k = if calls.is_multiple_of(2) {
                        server
                    } else {
                        server.other()
                    };
                    calls += 1;
                    digest.update(format!(
                        "{}|{}|{}\n",
                        k.index(),
                        bits(prev),
                        vars.iter().copied().map(bits).collect::<Vec<_>>().join(",")
                    ));
                    if r["script"].is_null() {
                        return tournamentai_felt_v1::execute_felt_shot(rk, s, b, prev, vars)
                            .map_err(|e| TennisError(e.to_string()));
                    }
                    let sc = &r["script"];
                    if sc["failAfter"].as_u64() == Some(calls) {
                        return Err(TennisError("Synthetic runtime failure".into()));
                    }
                    let variables = vars.iter().map(|x| x + 1.).collect::<Vec<_>>();
                    let shot = match sc["mode"].as_str() {
                        Some("half") => {
                            if prev == 0. {
                                1.
                            } else {
                                prev / 2.
                            }
                        }
                        Some("descending") => (limit + 1 - calls) as f64,
                        _ => sc.get("shot").map(read).unwrap_or(0.),
                    };
                    Ok(match sc["invalid"].as_str() {
                        Some("shot") => Shot {
                            shot: f64::NAN,
                            variables,
                        },
                        Some("variables") => Shot {
                            shot,
                            variables: vec![f64::NAN],
                        },
                        Some("length") => Shot {
                            shot,
                            variables: vec![],
                        },
                        _ => Shot { shot, variables },
                    })
                };
                let p = play_point_with(
                    &mut rs.as_ref().unwrap().borrow_mut(),
                    s,
                    &floats(&r["values"]),
                    server,
                    PointOptions {
                        limit,
                        persist: r["persist"].as_bool().unwrap_or(true),
                    },
                    &mut runner,
                )?;
                json!({"value":encode(serde_json::to_value(p).unwrap())})
            }
            "match" => {
                let hs = hoppers(&r["hoppers"]);
                validate_hoppers(&hs, stage(r))?;
                let s = shape(&r["shape"]);
                let initial = rs.as_ref().unwrap().borrow().clone();
                let toss = coin_toss(seed, id)?;
                streams
                    .borrow_mut()
                    .push(coin_trace(seed, &format!("{id}/coin")));
                let mut points = Vec::new();
                let mut point = |server, index| {
                    let t = select_point_ball_with_trace(seed, id, index as f64, &hs, stage(r))?;
                    streams
                        .borrow_mut()
                        .push(selection_trace(id, index as f64, &t));
                    let p = play_point(
                        &mut rs.as_ref().unwrap().borrow_mut(),
                        s,
                        &t.selection.values,
                        server,
                    )?;
                    points.push(json!([
                        server,
                        index,
                        t.selection.hopper_index,
                        t.selection.ball_index,
                        p.winner,
                        p.reason,
                        p.shots
                    ]));
                    Ok(p)
                };
                let mut set_coin = |set| {
                    let c = tiebreak_deadlock_coin(seed, id, set)?;
                    streams.borrow_mut().push(coin_trace(
                        seed,
                        &format!("{id}/set/{set}/tiebreak-deadlock-coin-v1"),
                    ));
                    Ok(c)
                };
                let mut game_coin = |set, game| {
                    let c = game_deadlock_coin(seed, id, set, game)?;
                    streams.borrow_mut().push(coin_trace(
                        seed,
                        &format!("{id}/set/{set}/game/{game}/game-deadlock-coin-v1"),
                    ));
                    Ok(c)
                };
                let result = play_tennis(
                    toss.first_server,
                    &mut point,
                    Some(&mut set_coin),
                    Some(&mut game_coin),
                    None,
                )?;
                assert!(result.set_scores.len() <= 3);
                assert!(result
                    .set_scores
                    .iter()
                    .all(|s| s.game_deadlocks.len() <= 12));
                let got = CompetitiveMatch {
                    toss: toss.toss,
                    first_server: toss.first_server,
                    result,
                };
                // Independently exercise the production wrapper, too.
                let mut copy = initial;
                assert_eq!(play_match(&mut copy, s, &hs, stage(r), seed, id)?, got);
                assert_eq!(copy, *rs.as_ref().unwrap().borrow());
                json!({"value":encode(serde_json::to_value(got).unwrap()),"points":points})
            }
            "score" => {
                let points = RefCell::new(Vec::new());
                let coins = RefCell::new(Vec::new());
                let coined = Cell::new(false);
                let mut observations = Vec::new();
                let mut point = |server: Side, index: u64| {
                    if r["persistCounter"] == true {
                        play_point(
                            &mut rs.as_ref().unwrap().borrow_mut(),
                            shape(&r["shape"]),
                            &[0.; 100],
                            server,
                        )?;
                    }
                    let winner = if r["mode"] == "pattern" {
                        let p = r["pattern"].as_array().unwrap();
                        side(&p[index as usize % p.len()])
                    } else {
                        scripted(r["mode"].as_str().unwrap(), server, index, coined.get())
                    };
                    let p = PointResult {
                        winner,
                        reason: if r["mixed"] == true {
                            [
                                PointReason::Ace,
                                PointReason::Winner,
                                PointReason::ReturnError,
                                PointReason::RuntimeError,
                            ][index as usize % 4]
                        } else {
                            PointReason::Ace
                        },
                        shots: if r["mixed"] == true {
                            1 + index % 19
                        } else {
                            1
                        },
                    };
                    if r["noCoins"] != true {
                        points
                            .borrow_mut()
                            .push(json!([server, index, p.winner, p.reason, p.shots]));
                    }
                    Ok(p)
                };
                let state = || {
                    rs.as_ref()
                        .map(|a| final_state(&a.borrow()))
                        .unwrap_or_else(|| json!({}))
                };
                let mut set_coin = |set| {
                    let before = state();
                    let mut c = tiebreak_deadlock_coin(seed, id, set)?;
                    streams.borrow_mut().push(coin_trace(
                        seed,
                        &format!("{id}/set/{set}/tiebreak-deadlock-coin-v1"),
                    ));
                    if let Some(force) = r.get("forceSet") {
                        c.winner = side(force);
                        c.ending.coin = if c.winner == Side::Zero {
                            Coin::Heads
                        } else {
                            Coin::Tails
                        };
                    }
                    coins.borrow_mut().push(json!({"kind":"set","set":set,"afterPoints":points.borrow().len(),"before":before,"after":state()}));
                    Ok(c)
                };
                let mut game_coin = |set, game| {
                    let before = state();
                    let c = game_deadlock_coin(seed, id, set, game)?;
                    streams.borrow_mut().push(coin_trace(
                        seed,
                        &format!("{id}/set/{set}/game/{game}/game-deadlock-coin-v1"),
                    ));
                    coined.set(true);
                    coins.borrow_mut().push(json!({"kind":"game","set":set,"game":game,"afterPoints":points.borrow().len(),"before":before,"after":state()}));
                    Ok(c)
                };
                let mut observer = |o| {
                    observations.push(serde_json::to_value(o).unwrap());
                    if r["observerFails"] == true {
                        Err(TennisError("Synthetic observer failure".into()))
                    } else {
                        Ok(())
                    }
                };
                let result = play_tennis(
                    side(&r["server"]),
                    &mut point,
                    if r["noCoins"] == true {
                        None
                    } else {
                        Some(&mut set_coin)
                    },
                    if r["noCoins"] == true {
                        None
                    } else {
                        Some(&mut game_coin)
                    },
                    Some(&mut observer),
                )?;
                json!({"value":encode(serde_json::to_value(result).unwrap()),"points":points.into_inner(),"coins":coins.into_inner(),"observations":observations})
            }
            "select" => {
                let t = select_point_ball_with_trace(
                    seed,
                    id,
                    read(&r["index"]),
                    &hoppers(&r["hoppers"]),
                    stage(r),
                )?;
                streams
                    .borrow_mut()
                    .push(selection_trace(id, read(&r["index"]), &t));
                json!({"value":encode(serde_json::to_value(t.selection).unwrap())})
            }
            "validateHoppers" => {
                validate_hoppers(&hoppers(&r["hoppers"]), stage(r))?;
                json!({"value":null})
            }
            "coins" => {
                let set = r["set"].as_u64().unwrap();
                let game = r["game"].as_u64().unwrap();
                let opening = coin_toss(seed, id)?;
                let g = game_deadlock_coin(seed, id, set, game)?;
                let s = tiebreak_deadlock_coin(seed, id, set)?;
                for path in [
                    format!("{id}/coin"),
                    format!("{id}/set/{set}/game/{game}/game-deadlock-coin-v1"),
                    format!("{id}/set/{set}/tiebreak-deadlock-coin-v1"),
                ] {
                    streams.borrow_mut().push(coin_trace(seed, &path));
                }
                json!({"value":encode(json!({"opening":opening,"game":g,"set":s}))})
            }
            "helpers" => {
                let p: Pair = serde_json::from_value(r["pair"].clone()).unwrap();
                json!({"value":encode(json!({"deuce":is_deuce(p),"game":game_winner(p),"set":set_winner(p),"tiebreak":tiebreak_winner(p),"score":game_score(p),"server":tiebreak_server(r["index"].as_u64().unwrap(),side(&r["server"]))}))})
            }
            _ => panic!("Unknown operation"),
        })
    })();
    let mut v = match result {
        Ok(mut v) => {
            v["ok"] = json!(true);
            v["streams"] = json!(streams.into_inner());
            v
        }
        Err(e) => json!({"ok":false,"error":e.0,"streams":[]}),
    };
    if let Some(rs) = rs {
        for (k, val) in final_state(&rs.into_inner()).as_object().unwrap() {
            v[k] = val.clone();
        }
    }
    if r["op"] == "point" {
        v["calls"] = json!(calls);
        v["callDigest"] = json!(format!("{:x}", digest.finalize()));
    }
    v
}
fn oracle(requests: &[Value]) -> Value {
    let mut child = Command::new("node")
        .arg(root().join("tests/parity/scripts/tennis-oracle.mjs"))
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
fn counter() -> Value {
    json!({"instructions":[{"op":0,"dst":0,"a":100,"b":99},{"op":1,"dst":1,"a":101,"b":99}],"constants":[1],"variables":[0,0]})
}
fn counter_shape() -> Value {
    json!({"codeLines":2,"constants":1,"variables":2})
}
fn hs(lengths: &[usize], target: f64) -> Value {
    json!(lengths.iter().enumerate().map(|(i,&count)|json!({"id":format!("synthetic-{i}"),"balls":(0..count).map(|j|{let mut values=vec![j as f64;100];values[99]=target;json!({"id":format!("ball-{j}"),"stage":"practice","values":values})}).collect::<Vec<_>>()})).collect::<Vec<_>>())
}
fn score_request(mode: &str, seed: &str) -> Value {
    json!({"op":"score","mode":mode,"server":0,"seed":seed,"id":"synthetic/score","persistCounter":true,"shape":counter_shape(),"rackets":[counter(),counter()]})
}

#[test]
fn frozen_vectors_regenerate_byte_exactly_and_match_rust() {
    let bytes = fs::read(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/reference-vectors.json"),
    )
    .unwrap();
    let out = Command::new("node")
        .arg(root().join("tests/parity/scripts/tennis-oracle.mjs"))
        .arg("--vectors")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(bytes, out.stdout);
    let fixture: Value = serde_json::from_slice(&bytes).unwrap();
    for (i, v) in fixture["vectors"].as_array().unwrap().iter().enumerate() {
        assert_eq!(execute(&v["request"]), v["expected"], "Frozen case {i}");
    }
}

#[test]
fn true_deuce_70_tiebreak_66_set_only_coins_and_immediate_real_felt_commits() {
    let r = execute(&score_request("firstGame", "synthetic/caps"));
    assert_eq!(r["ok"], true);
    let coins = r["coins"].as_array().unwrap();
    assert_eq!(coins.len(), 1);
    let c = &coins[0];
    assert_eq!(c["afterPoints"], 70);
    assert_eq!(c["before"], c["after"]);
    assert_eq!(c["before"]["rackets"][0]["variables"][0], n(70.));
    assert_eq!(c["before"]["rackets"][0]["variables"][1], n(-70.));
    assert_eq!(r["points"][70][0], 1);
    assert_eq!(
        r["value"]["setScores"][0]["gameDeadlocks"][0]["deuceCount"],
        n(33.)
    );
    assert_eq!(r["value"]["sets"], json!([n(2.), n(0.)]));
    let r = execute(&score_request("server", "synthetic/caps"));
    assert_eq!(r["ok"], true);
    let coins = r["coins"].as_array().unwrap();
    assert!((2..=3).contains(&coins.len()));
    for (i, c) in coins.iter().enumerate() {
        assert_eq!(c["kind"], "set");
        assert_eq!(c["afterPoints"], (i + 1) * 114);
        assert_eq!(c["before"], c["after"]);
        assert_eq!(
            c["before"]["rackets"][0]["variables"][0],
            n(((i + 1) * 57) as f64)
        );
        assert_eq!(
            c["before"]["rackets"][1]["variables"][0],
            n(((i + 1) * 57) as f64)
        );
        assert_eq!(
            r["value"]["setScores"][i]["tiebreak"],
            json!([n(33.), n(33.)])
        );
    }
    assert_eq!(r["points"][114][0], 1);
    let mut req = score_request("firstSet", "synthetic/set-only");
    req["forceSet"] = json!(0);
    let r = execute(&req);
    assert_eq!(r["value"]["sets"], json!([n(1.), n(2.)]));
    assert_eq!(r["value"]["winner"], n(1.));
    assert_eq!(r["coins"].as_array().unwrap().len(), 1);
    // Persistent state continues across completed matches on the same Rackets.
    let mut rs = [racket(&counter()), racket(&counter())];
    let s = shape(&counter_shape());
    let hs = hoppers(&hs(&[1], 0.));
    let first = play_match(&mut rs, s, &hs, Stage::Practice, "synthetic", "one").unwrap();
    let before = rs.clone();
    let second = play_match(&mut rs, s, &hs, Stage::Practice, "synthetic", "two").unwrap();
    let played = first.result.stats.total_points + second.result.stats.total_points;
    assert!(rs[0].variables[0] > before[0].variables[0]);
    assert_eq!(rs[0].variables[0] + rs[1].variables[0], played as f64);
    assert_eq!(rs[0].constants, vec![1.]);
    assert_eq!(rs[1].constants, vec![1.]);
}

#[test]
fn failures_return_errors_previous_shot_and_correctness_tripwires() {
    let point = |script: Value, limit: u64| json!({"op":"point","rackets":[counter(),counter()],"shape":counter_shape(),"values":vec![0.;100],"server":0,"script":script,"limit":limit});
    let r = execute(&point(json!({"shot":1,"failAfter":2}), 100));
    assert_eq!(r["value"]["reason"], "runtime-error");
    assert_eq!(r["value"]["winner"], n(0.));
    assert_eq!(r["rackets"][0]["variables"][0], n(1.));
    assert_eq!(r["rackets"][1]["variables"][0], n(0.));
    let r = execute(&point(json!({"shot":1}), 100));
    assert_eq!(r["value"]["reason"], "return-error");
    assert_eq!(r["rackets"][1]["variables"][0], n(1.));
    let r = execute(&point(json!({"mode":"half"}), 256));
    assert_eq!(r["value"]["shots"], n(128.));
    assert_eq!(r["value"]["reason"], "winner");
    for invalid in ["shot", "variables", "length"] {
        let r = execute(&point(json!({"invalid":invalid}), 100));
        assert_eq!(r["value"]["reason"], "runtime-error");
        assert_eq!(r["rackets"][0]["variables"][0], n(0.));
    }
    let req = point(json!({"mode":"descending"}), MAX_RALLY_SHOTS);
    let r = execute(&req);
    assert_eq!(r["ok"], false);
    assert_eq!(r["calls"], MAX_RALLY_SHOTS);
    assert_eq!(r["rackets"][0]["variables"][0], n(50000.));
    assert!(r["error"]
        .as_str()
        .unwrap()
        .contains("Rally correctness tripwire"));
    let rally = r;
    let guard = json!({"op":"score","server":0,"seed":"synthetic","id":"guard","mode":"alternating","noCoins":true});
    let r = execute(&guard);
    assert_eq!(r["ok"], false);
    assert!(r["error"]
        .as_str()
        .unwrap()
        .contains("Match scoring correctness tripwire"));
    let expected = oracle(&[req, guard]);
    assert_eq!(rally, expected["results"][0]);
    assert_eq!(r, expected["results"][1]);
}

#[test]
fn frozen_micro_matches_points_states_and_engine_v7_golden_contract() {
    let manifest: Value = serde_json::from_slice(
        &fs::read(root().join("tests/reference-fixtures/manifest.json")).unwrap(),
    )
    .unwrap();
    let mut matches = 0;
    let mut points = 0;
    for name in [
        "micro-v2-1-cycle.json",
        "micro-v2-3-cycles.json",
        "micro-v2-diverse-3-cycles.json",
    ] {
        let text = fs::read_to_string(root().join("tests/reference-fixtures").join(name)).unwrap();
        let file = manifest["files"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["name"] == name)
            .unwrap();
        assert_eq!(sha256(&text), file["sha256"]);
        let f: Value = serde_json::from_str(&text).unwrap();
        let s = shape(&f["input"]["config"]["shape"]);
        let seed = f["input"]["config"]["seed"].as_str().unwrap();
        let records = f["cycles"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|c| [&c["practice"], &c["qualifier"]])
            .chain(std::iter::once(&f["championship"]));
        for m in records {
            let st = if m["stage"] == "practice" {
                Stage::Practice
            } else {
                Stage::Championship
            };
            let key = if st == Stage::Practice {
                "practice"
            } else {
                "championship"
            };
            let hs = hoppers(&json!([f["input"][key]]));
            let id = m["id"].as_str().unwrap();
            let players: [Racket; 2] = std::array::from_fn(|i| {
                player_from_value(&m["entry"][i]["player"], s)
                    .unwrap()
                    .racket
            });
            let mut rs = players.clone();
            let out = play_match(&mut rs, s, &hs, st, seed, id).unwrap();
            assert_eq!(
                serde_json::to_value(&out.result).unwrap(),
                m["outcome"],
                "{name} {id}"
            );
            for (i, r) in rs.iter().enumerate() {
                let want = player_from_value(&m["after"][i]["player"], s)
                    .unwrap()
                    .racket;
                assert_eq!(r, &want);
                assert_eq!(
                    r.variables
                        .iter()
                        .map(|x| (*x as f32).to_bits())
                        .collect::<Vec<_>>(),
                    want.variables
                        .iter()
                        .map(|x| (*x as f32).to_bits())
                        .collect::<Vec<_>>()
                );
            }
            matches += 1;
            let mut rs = players;
            for p in m["sampledPoints"].as_array().unwrap() {
                let index = p["pointIndex"].as_u64().unwrap();
                let ball = select_point_ball(seed, id, index as f64, &hs, st).unwrap();
                let result = play_point(&mut rs, s, &ball.values, side(&p["server"])).unwrap();
                assert_eq!(serde_json::to_value(result).unwrap(), p["result"]);
                for sh in p["shots"].as_array().unwrap() {
                    let k = sh["side"].as_u64().unwrap() as usize;
                    let final_for_side = p["shots"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .rev()
                        .find(|v| v["side"] == k)
                        .unwrap();
                    assert_eq!(
                        rs[k]
                            .variables
                            .iter()
                            .map(|x| format!("{:08x}", (*x as f32).to_bits()))
                            .collect::<Vec<_>>(),
                        final_for_side["variablesAfterBits32"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .map(|v| v.as_str().unwrap())
                            .collect::<Vec<_>>()
                    );
                }
                points += 1;
            }
        }
    }
    let text = fs::read_to_string(
        root().join("reference/lovable-v7/src/test/fixtures/runner-v7-golden.json"),
    )
    .unwrap();
    let imports: Value = serde_json::from_slice(
        &fs::read(root().join("reference/lovable-v7-import-manifest.json")).unwrap(),
    )
    .unwrap();
    let expected = imports["included"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["path"] == "src/test/fixtures/runner-v7-golden.json")
        .unwrap();
    assert_eq!(sha256(&text), expected["sha256"]);
    let g: Value = serde_json::from_str(&text).unwrap();
    let seed = g["selector"]["seed"].as_str().unwrap();
    let hs = hoppers(
        &json!([{"id":"small","balls":[{"id":"s0","stage":"practice","values":vec![0.1;100]}]},{"id":"large","balls":(0..5).map(|i|json!({"id":format!("l{i}"),"stage":"practice","values":vec![f64::from(i+1);100]})).collect::<Vec<_>>()}]),
    );
    let mut draws = 0;
    let mut coins = 0;
    for v in g["selector"]["vectors"].as_array().unwrap() {
        for d in v["draws"].as_array().unwrap() {
            let sel = select_point_ball(
                seed,
                v["matchId"].as_str().unwrap(),
                d["pointIndex"].as_f64().unwrap(),
                &hs,
                Stage::Practice,
            )
            .unwrap();
            assert_eq!(
                json!({"pointIndex":d["pointIndex"],"hopperIndex":sel.hopper_index,"ballIndex":sel.ball_index,"hopperId":sel.hopper_id,"ballId":sel.ball_id}),
                *d
            );
            draws += 1;
        }
    }
    for v in g["tiebreakDeadlock"]["vectors"].as_array().unwrap() {
        for c in v["sets"].as_array().unwrap() {
            let got = tiebreak_deadlock_coin(
                seed,
                v["matchId"].as_str().unwrap(),
                c["setNumber"].as_u64().unwrap(),
            )
            .unwrap();
            assert_eq!(
                json!({"setNumber":c["setNumber"],"winner":got.winner,"ending":got.ending}),
                *c
            );
            coins += 1;
        }
    }
    let expected = &g["tiebreakDeadlock"]["match"];
    let id = expected["matchId"].as_str().unwrap();
    let count = Cell::new(0);
    let after = RefCell::new(Vec::new());
    let mut pt = |server, index| {
        select_point_ball(seed, id, index as f64, &hs, Stage::Practice)?;
        count.set(count.get() + 1);
        Ok(PointResult {
            winner: server,
            reason: PointReason::Ace,
            shots: 1,
        })
    };
    let mut coin = |set| {
        after.borrow_mut().push(count.get());
        tiebreak_deadlock_coin(seed, id, set)
    };
    let out = play_tennis(Side::Zero, &mut pt, Some(&mut coin), None, None).unwrap();
    assert_eq!(
        json!({"matchId":id,"sets":out.sets,"setScores":out.set_scores,"totalPoints":out.stats.total_points,"coinAfterPoints":after.borrow().clone(),"lastPointIndices":after.borrow().iter().map(|n|n-1).collect::<Vec<_>>()}),
        *expected
    );
    println!("Frozen tennis parity: {matches} complete Micro matches, {points} points, {draws} v7 selector draws, {coins} v7 set coins and v7 deadlock match matched.");
}

#[test]
fn deterministic_live_point_match_selection_and_scoring_corpus() {
    use tournamentai_gen0_v2::{create_initial_player, player_to_value, BirthSpec};
    use tournamentai_initialization_v1::{profile_from_sources, InitializationSource};
    let mut requests = Vec::new();
    let mut rng = stream("synthetic-tennis-v8", "corpus").unwrap();
    for i in 0..512 {
        let seed = format!("{:032x}", i + 1);
        let s = Shape {
            code_lines: 1 + rng.uniform_int(12).unwrap() as usize,
            constants: 1 + rng.uniform_int(4).unwrap() as usize,
            variables: 1 + rng.uniform_int(4).unwrap() as usize,
        };
        let m = 10f64.powi((i % 12) - 5);
        let init = profile_from_sources(
            &[InitializationSource {
                hopper_id: "synthetic".into(),
                value_p95_absolute: m,
            }],
            tournamentai_initialization_v1::Shape {
                constants: s.constants as f64,
                variables: s.variables as f64,
            },
        )
        .unwrap();
        let birth = BirthSpec {
            constant_min: -m,
            constant_max: m,
            variable_min: -m,
            variable_max: m,
            diversity_passes: 3.,
            initialization: init,
        };
        let p0 = create_initial_player(s, &birth, &seed, 0.).unwrap();
        let p1 = create_initial_player(s, &birth, &seed, 1.).unwrap();
        let rackets = json!([
            player_to_value(&p0)["racket"],
            player_to_value(&p1)["racket"]
        ]);
        let mut h = hs(
            if i % 2 == 0 { &[1, 5] } else { &[2, 1, 3] },
            f64::from((i % 9) - 4) / 4.,
        );
        for hopper in h.as_array_mut().unwrap() {
            for ball in hopper["balls"].as_array_mut().unwrap() {
                for j in 0..99 {
                    ball["values"][j] = json!(f64::from(rng.uniform_int(100).unwrap()) / 8. - 6.);
                }
            }
        }
        let shape =
            json!({"codeLines":s.code_lines,"constants":s.constants,"variables":s.variables});
        requests.push(json!({"op":"match","seed":seed,"id":format!("synthetic/match/{i}"),"shape":shape,"rackets":rackets,"hoppers":h}));
        requests.push(json!({"op":"point","shape":shape,"rackets":rackets,"values":h[0]["balls"][0]["values"],"server":i%2}));
    }
    for i in 0..16 {
        for mode in [
            "zero",
            "one",
            "server",
            "alternating",
            "firstGame",
            "firstSet",
            "normalTB",
            "threeSets",
        ] {
            let mut r = score_request(mode, &format!("synthetic/score/{i}"));
            r["server"] = json!(i % 2);
            r["mixed"] = json!(i % 3 == 0);
            r["observerFails"] = json!(i % 5 == 0);
            if mode == "firstSet" {
                r["forceSet"] = json!(0);
            }
            requests.push(r);
        }
    }
    for i in 0..1024 {
        let lens: Vec<usize> = match i % 4 {
            0 => vec![1],
            1 => vec![5],
            2 => vec![1, 5],
            _ => vec![2, 7, 1],
        };
        requests.push(json!({"op":"select","seed":format!("synthetic/select/{i}"),"id":"ordered","index":i,"hoppers":hs(&lens,0.)}));
    }
    for i in 0..256 {
        requests.push(json!({"op":"coins","seed":format!("synthetic/coin/{i}"),"id":format!("m/{i}"),"set":1+i%3,"game":1+i%12}));
    }
    for a in 0..=40 {
        for b in 0..=40 {
            requests.push(json!({"op":"helpers","pair":[a,b],"index":a+b,"server":a%2}));
        }
    }
    for script in [
        json!(null),
        json!({"mode":"half"}),
        json!({"shot":1}),
        json!({"shot":1,"failAfter":2}),
        json!({"invalid":"shot"}),
        json!({"invalid":"variables"}),
        json!({"invalid":"length"}),
    ] {
        for server in [0, 1] {
            for persist in [false, true] {
                requests.push(json!({"op":"point","rackets":[counter(),counter()],"shape":counter_shape(),"values":vec![0.;100],"server":server,"script":script,"persist":persist,"limit":256}));
            }
        }
    }
    for x in [
        0.,
        -0.,
        f64::from_bits(1),
        tournamentai_felt_v1::FLOAT32_MIN_NORMAL,
        tournamentai_felt_v1::FLOAT32_MAX,
        f64::MAX,
        f64::NAN,
        f64::INFINITY,
    ] {
        let mut values = vec![n(x); 100];
        values[99] = n(-x);
        requests.push(json!({"op":"point","rackets":[counter(),counter()],"shape":counter_shape(),"values":values,"server":0}));
    }
    // Actual Felt errors, including a failure after the other Player commits.
    for server in [0, 1] {
        let mut invalid = counter();
        invalid["instructions"][1]["dst"] = json!(999);
        let mut values = vec![0.; 100];
        values[99] = 1.;
        requests.push(json!({"op":"point","rackets":[invalid,counter()],"shape":counter_shape(),"values":values,"server":server}));
    }
    for length in [0, 99, 101] {
        requests.push(json!({"op":"point","rackets":[counter(),counter()],"shape":counter_shape(),"values":vec![0.;length],"server":0}));
    }
    for index in [
        n(-1.),
        n(0.5),
        n(f64::NAN),
        n(f64::INFINITY),
        n(9007199254740991.),
        n(9007199254740992.),
        n(-0.),
    ] {
        requests.push(json!({"op":"select","seed":"synthetic","id":"invalid","index":index,"hoppers":hs(&[1],0.)}));
    }
    for h in [
        hs(&[], 0.),
        hs(&[0], 0.),
        json!([{"id":"s","balls":[{"id":"b","stage":"championship","values":vec![0.;100]}]}]),
        json!([{"id":"s","balls":[{"id":"b","stage":"practice","values":[1]}]}]),
        json!([{"id":"s","balls":[{"id":"b","stage":"practice","values":vec![n(f64::NAN);100]}]}]),
    ] {
        for op in ["select", "validateHoppers"] {
            requests.push(json!({"op":op,"seed":"synthetic","id":"invalid","index":0,"hoppers":h}));
        }
    }
    let mut digests = Vec::new();
    let mut errors = 0;
    let mut matches = 0;
    let mut points = 0;
    let mut streams = 0;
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
            if got["ok"] == false {
                errors += 1;
            }
            if got["ok"] == true && (r["op"] == "match" || r["op"] == "score") {
                matches += 1;
                points += got["points"].as_array().unwrap().len();
            }
            streams += got["streams"].as_array().unwrap().len();
            for t in got["streams"].as_array().unwrap() {
                words += t["draws"].as_u64().unwrap();
            }
        }
    }
    println!("Exact JS/Rust tennis parity: {} cases, {matches} complete matches, {points} scored points, {errors} matching errors, {streams} streams, {words} words; transcript SHA-256 {}",requests.len(),sha256(&digests.join("\n")));
}
