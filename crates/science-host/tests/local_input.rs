use serde_json::{json, Value};
use tournamentai_micro_league_v2::{canonical, MicroEngine};
use tournamentai_science_host::{core::Host, digest, local_input};
fn vectors() -> Vec<Value> {
    serde_json::from_slice(
        &std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/target/step28-vectors.json"
        ))
        .expect("First run node tests/parity/scripts/local-input-oracle.mjs"),
    )
    .unwrap()
}
fn package(v: &Value) -> Vec<u8> {
    local_input::encode(
        v["snapshotId"].as_str().unwrap(),
        &v["config"],
        v["manifest"].as_str().unwrap().as_bytes(),
        v["practice"].as_str().unwrap().as_bytes(),
        v["championship"].as_str().unwrap().as_bytes(),
    )
    .unwrap()
}
#[test]
fn pinned_javascript_preparation_and_complete_results_match() {
    for v in vectors() {
        let bytes = package(&v);
        let prepared = local_input::admit(&bytes).unwrap();
        let d = prepared.details.as_ref().unwrap();
        let mut template = v["expectedInput"].clone();
        template.as_object_mut().unwrap().remove("practice");
        template.as_object_mut().unwrap().remove("championship");
        assert_eq!(
            d["templateSha256"],
            digest(canonical(&template).as_bytes()),
            "Exact config, birth, profile and source"
        );
        for (stage, hopper) in [
            ("practice", prepared.input.practice()),
            ("championship", prepared.input.championship()),
        ] {
            let a = v["expectedInput"][stage]["balls"].as_array().unwrap();
            assert_eq!(hopper.balls.len(), a.len());
            for (b, expected) in hopper.balls.iter().zip(a) {
                assert_eq!(b.id, expected["id"]);
                for (f, n) in b.values.iter().zip(expected["values"].as_array().unwrap()) {
                    assert_eq!(f.to_bits(), n.as_f64().unwrap().to_bits());
                }
            }
        }
        let cycles = prepared.input.config().cycles;
        let mut e = MicroEngine::new(prepared.input).unwrap();
        for _ in 0..cycles {
            e.cycle().unwrap();
        }
        let result = e.finish(0.).unwrap().to_value();
        assert_eq!(canonical(&result), canonical(&v["expectedResult"]));
        println!(
            "JS local input/result parity: cycles={cycles} Champion={} provenance={}",
            result["championFingerprint"], result["provenanceFingerprint"]
        );
    }
}
#[test]
fn corruption_invalid_config_limits_and_stage_identity_are_refused() {
    let original = vectors().remove(0);
    let mut numeric = original.clone();
    numeric["config"]["cycles"] = json!(1.0);
    numeric["config"]["diversityPasses"] = json!(-0.0);
    numeric["config"]["shape"]["constants"] = json!(2.0);
    assert!(
        local_input::admit(&package(&numeric)).is_ok(),
        "JS integer Number encodings and negative zero"
    );
    for mode in 0..16 {
        let mut v = original.clone();
        match mode {
            0 => v["config"]["seed"] = json!("A".repeat(32)),
            1 => v["config"]["cycles"] = json!(0),
            2 => v["config"]["shape"]["variables"] = json!(0),
            3 => v["config"]["diversityPasses"] = json!(-1),
            4 => v["snapshotId"] = json!("0".repeat(64)),
            5 => v["practice"] = json!("[]"),
            6 => v["championship"] = v["practice"].clone(),
            _ => {
                let mut m: Value = serde_json::from_str(v["manifest"].as_str().unwrap()).unwrap();
                match mode {
                    7 => m["practiceProfile"]["scope"] = json!("championship"),
                    8 => m["practiceProfile"]["scale"]["valueP95Absolute"] = json!(-1),
                    9 => m["practice"]["count"] = json!(999),
                    10 => m["sourceSha256"] = json!("bad"),
                    11 => m["totalBalls"] = json!(999),
                    _ => {
                        let mut balls: Value =
                            serde_json::from_str(v["practice"].as_str().unwrap()).unwrap();
                        match mode {
                            12 => balls[0]["stage"] = json!("exhibition"),
                            13 => balls[0]["id"] = json!(12),
                            14 => {
                                balls[0]["values"].as_array_mut().unwrap().pop();
                            }
                            _ => balls[0]["values"][0] = Value::Null,
                        }
                        let raw = serde_json::to_string(&balls).unwrap();
                        m["practice"]["sha256"] = digest(raw.as_bytes()).into();
                        m["practice"]["bytes"] = json!(raw.len());
                        v["practice"] = raw.into();
                    }
                }
                let raw = serde_json::to_string(&m).unwrap();
                v["snapshotId"] = digest(raw.as_bytes()).into();
                v["manifest"] = raw.into();
            }
        }
        let encoded = local_input::encode(
            v["snapshotId"].as_str().unwrap(),
            &v["config"],
            v["manifest"].as_str().unwrap().as_bytes(),
            v["practice"].as_str().unwrap().as_bytes(),
            v["championship"].as_str().unwrap().as_bytes(),
        );
        assert!(
            encoded.is_err() || local_input::admit(&encoded.unwrap()).is_err(),
            "mode {mode}"
        );
    }
    let bytes = package(&original);
    for length in [0, 8, 71, 72, 80, bytes.len() - 1] {
        assert!(local_input::admit(&bytes[..length]).is_err());
    }
    let mut trailing = bytes;
    trailing.push(0);
    assert!(local_input::admit(&trailing).is_err());
    assert!(local_input::encode(
        original["snapshotId"].as_str().unwrap(),
        &original["config"],
        b"{}",
        &vec![0; local_input::MAX_STAGES],
        b"x"
    )
    .is_err());
}
#[test]
fn host_runs_local_input_and_retains_one_frozen_champion() {
    let v = vectors().remove(0);
    let b = package(&v);
    let h = Host::new().unwrap();
    h.reserve("local-test", b.len(), &digest(&b)).unwrap();
    h.prepared_job(local_input::admit(&b));
    h.start("local-test").unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while h.active() {
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    h.join();
    assert_eq!(h.snapshot()["state"], "completed");
    assert_eq!(h.snapshot()["retainedHistory"], 0);
    assert!(serde_json::to_vec(&h.snapshot()).unwrap().len() < 4096);
    let s = h.state.lock().unwrap();
    let mut r: Value = serde_json::from_slice(s.result.as_ref().unwrap()).unwrap();
    assert_eq!(r["engineVersion"], "tai-engine-v8");
    assert_eq!(r["tennisVersion"], "tai-tennis-v9");
    r.as_object_mut().unwrap().remove("engineVersion");
    r.as_object_mut().unwrap().remove("tennisVersion");
    r["provenanceFingerprint"] = v["expectedResult"]["provenanceFingerprint"].clone();
    assert_eq!(canonical(&r), canonical(&v["expectedResult"]));
    drop(s);
    h.state.lock().unwrap().terminal =
        Some(std::time::Instant::now() - std::time::Duration::from_secs(3600));
    assert!(!h.expired());
}
