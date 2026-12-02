mod common;
use common::*;
use serde_json::{json, Value};
use std::{
    cell::{Cell, RefCell},
    fs,
    io::Write,
    process::{Command, Stdio},
    sync::Arc,
};
use tournamentai_gen0_v2::sha256;
use tournamentai_micro_league_v2::*;
fn first_difference(a: &Value, b: &Value, path: &str) -> Option<String> {
    if a == b {
        return None;
    }
    match (a, b) {
        (Value::Object(a), Value::Object(b)) => {
            for k in a.keys().chain(b.keys()) {
                match (a.get(k), b.get(k)) {
                    (Some(a), Some(b)) => {
                        if let Some(d) = first_difference(a, b, &format!("{path}.{k}")) {
                            return Some(d);
                        }
                    }
                    _ => return Some(format!("{path}.{k}: field presence differs")),
                }
            }
            None
        }
        (Value::Array(a), Value::Array(b)) => {
            if a.len() != b.len() {
                return Some(format!("{path}: lengths {} vs {}", a.len(), b.len()));
            }
            a.iter()
                .zip(b)
                .enumerate()
                .find_map(|(i, (a, b))| first_difference(a, b, &format!("{path}[{i}]")))
        }
        _ => Some(format!("{path}: {a} vs {b}")),
    }
}
fn execute(r: &Value) -> Value {
    let events = RefCell::new(Vec::new());
    let original = r["input"].clone();
    let result: Result<Value, MicroError> = (|| {
        let input = Arc::new(MicroInput::from_value(original.clone())?);
        let shape = input.config().shape;
        let mut engine = if r["diagnostics"] == true {
            MicroEngine::with_diagnostics(
                Arc::clone(&input),
                DiagnosticClock::Counter { next: 0., step: 1. },
            )?
        } else {
            MicroEngine::new(Arc::clone(&input))?
        };
        assert!(Arc::ptr_eq(engine.input(), &input));
        let trace = r["trace"].as_bool().unwrap_or(true);
        if trace {
            events.borrow_mut().push(
                json!({"type":"initial","players":engine.players().unwrap().each_ref().map(saved)}),
            );
        }
        let mut observer = |e: Event<'_>| events.borrow_mut().push(event_value(e, shape));
        let calls = Cell::new(0);
        let mut pulse = |_| {
            let n = calls.get();
            calls.set(n + 1);
            if r["cancelAt"].as_u64() == Some(n) {
                Err(MicroError {
                    kind: ErrorKind::Interrupted,
                    message: "Micro interrupted.".into(),
                })
            } else {
                Ok(())
            }
        };
        let n = r["stopAfter"].as_u64().unwrap_or(input.config().cycles);
        for _ in 0..n {
            engine.cycle_observed(&mut pulse, if trace { Some(&mut observer) } else { None })?;
            let bs = engine.bounded_state();
            assert_eq!(bs["activePlayers"], 2);
            assert_eq!(bs["retainedMatches"], 0);
            assert_eq!(bs["retainedCycles"], 0);
        }
        if r["op"] == "earlyFinish" {
            return engine.finish(0.).map(|_| json!(null));
        }
        if r["op"] == "extraCycle" {
            engine.cycle()?;
        }
        if r["op"] == "partial" {
            return Ok(
                json!({"events":events.borrow().clone(),"boundedState":engine.bounded_state(),"completed":engine.completed(),"totals":engine.totals(),"players":engine.players().unwrap().each_ref().map(saved),"inputUnchanged":original==r["input"]}),
            );
        }
        let result = engine.finish_observed(
            0.,
            &mut pulse,
            if trace { Some(&mut observer) } else { None },
        )?;
        assert_eq!(result.totals.matches, 2 * input.config().cycles + 1);
        let v = result.to_value();
        Ok(
            json!({"events":events.borrow().clone(),"result":encode(v.clone()),"canonicalResult":canonical(&v),"diagnostics":result.diagnostics.map(encode),"inputUnchanged":original==r["input"]}),
        )
    })();
    match result {
        Ok(mut v) => {
            v["ok"] = json!(true);
            v
        }
        Err(e) => json!({"ok":false,"error":e.message,"events":events.into_inner()}),
    }
}
fn oracle(requests: &[Value]) -> Value {
    let mut child = Command::new("node")
        .arg(root().join("tests/parity/scripts/micro-oracle.mjs"))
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

#[test]
fn existing_frozen_micro_lifecycles_every_phase_player_and_fingerprint() {
    let manifest: Value = serde_json::from_slice(
        &fs::read(root().join("tests/reference-fixtures/manifest.json")).unwrap(),
    )
    .unwrap();
    let mut phases = 0;
    for name in [
        "micro-v2-1-cycle.json",
        "micro-v2-3-cycles.json",
        "micro-v2-diverse-3-cycles.json",
    ] {
        let text = fs::read_to_string(root().join("tests/reference-fixtures").join(name)).unwrap();
        let m = manifest["files"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["name"] == name)
            .unwrap();
        assert_eq!(sha256(&text), m["sha256"]);
        let f: Value = serde_json::from_str(&text).unwrap();
        let out = execute(&json!({"input":f["input"]}));
        assert_eq!(out["ok"], true, "{out}");
        assert_eq!(out["result"], encode(f["result"].clone()));
        assert_eq!(out["canonicalResult"], f["canonicalResult"]);
        let events = out["events"].as_array().unwrap();
        let initial = &events[0]["players"];
        for i in 0..2 {
            assert_eq!(
                initial[i]["player"],
                encode(f["initialPlayers"][i]["player"].clone())
            );
            assert_eq!(
                initial[i]["canonicalPlayer"],
                f["initialPlayers"][i]["canonicalPlayer"]
            );
        }
        let mut index = 1;
        for cycle in f["cycles"].as_array().unwrap() {
            for kind in ["practice", "qualifier"] {
                if kind == "qualifier" {
                    let event = &events[index];
                    let r = &cycle["reproduction"];
                    assert_eq!(event["type"], "reproduction");
                    assert_eq!(event["key"], r["key"]);
                    for (key, expected) in [
                        ("winner", &r["winnerParent"]),
                        ("loser", &r["loserParent"]),
                        ("inherited", &r["inherited"]),
                        ("child", &r["child"]),
                    ] {
                        assert_eq!(event[key]["player"], encode(expected["player"].clone()));
                        assert_eq!(event[key]["canonicalPlayer"], expected["canonicalPlayer"]);
                        assert_eq!(event[key]["fingerprint"], expected["fingerprint"]);
                    }
                    index += 1;
                }
                let m = &cycle[kind];
                let before = &events[index];
                let after = &events[index + 1];
                assert_eq!(before["id"], m["id"]);
                assert_eq!(after["result"], encode(m["outcome"].clone()));
                for i in 0..2 {
                    assert_eq!(
                        before["players"][i]["player"],
                        encode(m["entry"][i]["player"].clone())
                    );
                    assert_eq!(
                        after["players"][i]["player"],
                        encode(m["after"][i]["player"].clone())
                    );
                }
                index += 2;
                phases += 1;
            }
            let survivor = &events[index];
            assert_eq!(survivor["type"], "cycle");
            for i in 0..2 {
                assert_eq!(
                    survivor["players"][i]["identity"],
                    cycle["nextField"][i]["identity"]
                );
                assert_eq!(
                    survivor["players"][i]["player"],
                    encode(cycle["nextField"][i]["player"].clone())
                );
            }
            index += 1;
        }
        let m = &f["championship"];
        assert_eq!(events[index + 1]["result"], encode(m["outcome"].clone()));
        for i in 0..2 {
            assert_eq!(
                events[index]["players"][i]["player"],
                encode(m["entry"][i]["player"].clone())
            );
            assert_eq!(
                events[index + 1]["players"][i]["player"],
                encode(m["after"][i]["player"].clone())
            );
        }
        assert_eq!(events.len(), index + 2);
        phases += 1;
    }
    println!("Frozen complete Micro parity: 3 lifecycles, {phases} matches, 7 reproductions, all boundary Players and final fingerprints matched.");
}

#[test]
fn lifecycle_replay_stage_isolation_and_scalar_interruption() {
    let base = synthetic(5, "0123456789abcdef0123456789abcdef", 8, 4, 4, 7);
    let a = execute(&json!({"input":base}));
    assert_eq!(a, execute(&json!({"input":base})));
    let mut changed = base.clone();
    for b in changed["championship"]["balls"].as_array_mut().unwrap() {
        b["values"] = json!(vec![1e20; 100]);
    }
    changed["source"]["championshipSha256"] = json!(sha256("changed synthetic championship"));
    let p = execute(&json!({"input":base,"op":"partial"}));
    let q = execute(&json!({"input":changed,"op":"partial"}));
    assert_eq!(p, q);
    let mut observed = json!({"input":base,"diagnostics":true});
    let d = execute(&observed);
    assert_eq!(d["result"], a["result"]);
    assert_eq!(d["canonicalResult"], a["canonicalResult"]);
    observed["cancelAt"] = json!(2);
    let interrupted = execute(&observed);
    assert_eq!(interrupted["ok"], false);
    assert_eq!(interrupted["error"], "Micro interrupted.");
    assert!(interrupted.get("result").is_none());
    let input = Arc::new(MicroInput::from_value(base).unwrap());
    let mut engine = MicroEngine::new(input).unwrap();
    let mut pulse = |_| {
        Err(MicroError {
            kind: ErrorKind::Interrupted,
            message: "Micro interrupted.".into(),
        })
    };
    assert!(engine.cycle_observed(&mut pulse, None).is_err());
    assert!(engine.failed());
    assert_eq!(engine.completed(), 0);
    assert!(engine.players().is_none());
    assert!(engine.cycle().is_err());
    assert!(engine.finish(0.).is_err());
}

#[test]
fn deterministic_reference_differential_full_cycles_diagnostics_validation_and_boundaries() {
    let mut requests = Vec::new();
    for i in 0..96 {
        let cycles = if i < 3 {
            [1, 10, 100][i]
        } else {
            1 + (i % 7) as u64
        };
        let mut input = synthetic(
            cycles,
            &format!("{:032x}", i + 1),
            1 + i % 7,
            1 + i % 3,
            1 + i % 4,
            (i % 9) as u64,
        );
        for b in input["practice"]["balls"].as_array_mut().unwrap() {
            b["values"][0] = json!((i as f64 - 40.) / 8.);
        }
        let r = json!({"input":input,"diagnostics":i%2==0});
        requests.push(r.clone());
        if i < 8 {
            let mut repeat = r;
            repeat["diagnostics"] = json!(!(i % 2 == 0));
            requests.push(repeat);
        }
    }
    let base = synthetic(3, "0123456789abcdef0123456789abcdef", 8, 4, 4, 7);
    for cancel in [0, 1, 10, 100] {
        requests.push(json!({"input":base,"cancelAt":cancel}));
    }
    requests.push(json!({"input":base,"op":"earlyFinish","stopAfter":1}));
    requests.push(json!({"input":base,"op":"extraCycle"}));
    requests.push(json!({"input":base,"op":"partial","stopAfter":2}));
    for field in ["cycles", "diversityPasses"] {
        for value in [
            json!(-1),
            json!(0.5),
            json!(1000001),
            json!("1"),
            json!(null),
        ] {
            let mut input = base.clone();
            input["config"][field] = value;
            requests.push(json!({"input":input}));
        }
    }
    for (field, max) in [
        ("codeLines", 10000),
        ("constants", 1000),
        ("variables", 1000),
    ] {
        for value in [0, max + 1] {
            let mut input = base.clone();
            input["config"]["shape"][field] = json!(value);
            requests.push(json!({"input":input}));
        }
    }
    for (obj, key, value) in [
        ("config", "extra", json!(true)),
        ("config", "seed", json!("ABCDEF")),
        ("config", "hopperId", json!("bad")),
        ("source", "hopperId", json!("wrong")),
        ("practice", "id", json!("wrong")),
        ("championship", "id", json!("wrong")),
        ("birth", "diversityPasses", json!(0)),
    ] {
        let mut input = base.clone();
        input[obj][key] = value;
        requests.push(json!({"input":input}));
    }
    for stage in ["practice", "championship"] {
        for kind in ["empty", "stage", "length", "nonfinite"] {
            let mut input = base.clone();
            match kind {
                "empty" => input[stage]["balls"] = json!([]),
                "stage" => input[stage]["balls"][0]["stage"] = json!("exhibition"),
                "length" => input[stage]["balls"][0]["values"] = json!([0]),
                _ => input[stage]["balls"][0]["values"][0] = json!(null),
            }
            requests.push(json!({"input":input}));
        }
    }
    for kind in ["missing", "tampered", "sources"] {
        let mut input = base.clone();
        match kind {
            "missing" => input["birth"]["initialization"] = json!(null),
            "tampered" => input["birth"]["initialization"]["workingCeiling"] = json!(99),
            _ => input["birth"]["initialization"]["sources"][0]["hopperId"] = json!("other"),
        };
        requests.push(json!({"input":input}));
    }
    // Preserve the actual reference's opaque commitment boundary and raw metadata hashing.
    let mut input = base.clone();
    input["source"]["sourceSha256"] = json!("opaque-not-recomputed");
    input["source"]["extra"] = json!({"unicode":"\u{1f600}","number":1e21});
    input["birth"]["constantMin"] = json!(999);
    requests.push(json!({"input":input}));
    let mut digests = Vec::new();
    let mut successes = 0;
    let mut errors = 0;
    let mut cycles = 0;
    for (batch_index, batch) in requests.chunks(4).enumerate() {
        let want = oracle(batch);
        digests.push(want["resultSha256"].as_str().unwrap().to_owned());
        for (i, (r, w)) in batch
            .iter()
            .zip(want["results"].as_array().unwrap())
            .enumerate()
        {
            let got = execute(r);
            if let Some(diff) = first_difference(&got, w, "$") {
                panic!("Case {}: {diff}", batch_index * 4 + i);
            }
            if got["ok"] == true {
                successes += 1;
                if let Some(n) = r["input"]["config"]["cycles"].as_u64() {
                    cycles += n;
                }
            } else {
                errors += 1;
            }
        }
    }
    println!("Exact JS/Rust Micro parity: {} cases, {successes} successful experiments, {errors} matching errors, {cycles} configured cycles; transcript SHA-256 {}",requests.len(),sha256(&digests.join("\n")));
}
