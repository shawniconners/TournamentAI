use serde_json::{json, Value};
use std::{
    fs,
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
};
use tournamentai_random_v1::{stream, Rng};
use tournamentai_weights_v1::*;
fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}
fn bits(value: f64) -> String {
    if value.is_nan() {
        "NaN".into()
    } else {
        format!("{:016x}", value.to_bits())
    }
}
fn decode(value: &Value) -> f64 {
    let text = value.as_str().unwrap();
    if text == "NaN" {
        f64::NAN
    } else {
        f64::from_bits(u64::from_str_radix(text, 16).unwrap())
    }
}
fn values(value: &Value) -> Vec<f64> {
    value.as_array().unwrap().iter().map(decode).collect()
}
fn encoded(array: &[f64]) -> Value {
    json!(array.iter().copied().map(bits).collect::<Vec<_>>())
}
fn state(value: &Value) -> [u32; 4] {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_u64().unwrap() as u32)
        .collect::<Vec<_>>()
        .try_into()
        .unwrap()
}
fn consumed(before: &Rng, after: &Rng) -> usize {
    let mut probe = before.clone();
    for draws in 0..1000000 {
        if probe == *after {
            return draws;
        }
        probe.next_u32();
    }
    panic!("Test action exceeded draw-observation limit")
}
fn execute(request: &Value) -> Value {
    let mut rng = Rng::new(state(&request["state"]));
    let initial = rng.state();
    let mut current = values(&request["initial"]);
    let mut results = Vec::new();
    for action in request["actions"].as_array().unwrap() {
        let before = rng.clone();
        let input = action
            .get("values")
            .filter(|v| v.is_array())
            .map(|v| {
                v.as_array()
                    .unwrap()
                    .iter()
                    .map(|x| if x.is_string() { decode(x) } else { f64::NAN })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_else(|| current.clone());
        let outcome: Result<Value, WeightsError> = (|| {
            let output = match action["op"].as_str().unwrap() {
                "neutral" => {
                    let v = neutral_weights(decode(&action["n"]))?;
                    current = v.clone();
                    Some(v)
                }
                "redistribute" => {
                    let v =
                        redistribute_pair(decode(&action["a"]), decode(&action["b"]), &mut rng)?
                            .to_vec();
                    current = v.clone();
                    Some(v)
                }
                "shuffle" => Some(
                    fisher_yates(decode(&action["n"]), &mut rng)?
                        .into_iter()
                        .map(|i| i as f64)
                        .collect(),
                ),
                "diversity" => {
                    let v = apply_diversity_passes(&input, decode(&action["passes"]), &mut rng)?;
                    current = v.clone();
                    Some(v)
                }
                "normalize" => {
                    let v = normalize_integer_weights(&input, action.get("target").map(decode))?;
                    current = v.clone();
                    Some(v)
                }
                "triggers" => Some(
                    triggers(&input, &mut rng)?
                        .into_iter()
                        .map(|i| i as f64)
                        .collect(),
                ),
                "validate" => {
                    let raw = action.get("values");
                    let elements = match raw {
                        Some(v) if v.is_array() => Some(
                            v.as_array()
                                .unwrap()
                                .iter()
                                .map(|x| {
                                    if x.is_string() {
                                        WeightValue::Number(decode(x))
                                    } else {
                                        WeightValue::Other
                                    }
                                })
                                .collect::<Vec<_>>(),
                        ),
                        Some(_) => None,
                        None => Some(current.iter().copied().map(WeightValue::Number).collect()),
                    };
                    return Ok(
                        json!({"ok":true,"validation":validate_weights(elements.as_deref(),decode(&action["n"]),action["label"].as_str().unwrap()),"inputUnchanged":true}),
                    );
                }
                _ => panic!("Unknown operation"),
            };
            Ok(json!({"ok":true,"array":encoded(&output.unwrap()),"inputUnchanged":true}))
        })();
        let mut result = match outcome {
            Ok(v) => v,
            Err(error) => json!({"ok":false,"error":error.to_string()}),
        };
        result["draws"] = json!(consumed(&before, &rng));
        result["state"] = json!(rng.state());
        results.push(result);
    }
    json!({"initialState":initial,"results":results,"finalState":rng.state()})
}
fn oracle(requests: &[Value]) -> Value {
    let mut child = Command::new("node")
        .arg(root().join("tests/parity/scripts/weights-oracle.mjs"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(&serde_json::to_vec(requests).unwrap())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}
fn request(index: u64, initial: &[f64], actions: Vec<Value>) -> Value {
    let rng = stream(
        "0123456789abcdef0123456789abcdef",
        &format!("weights/test-case/{index}"),
    )
    .unwrap();
    json!({"state":rng.state(),"initial":encoded(initial),"actions":actions})
}

#[test]
fn frozen_vectors_regenerate_without_overwriting_and_match_rust() {
    let file = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/reference-vectors.json");
    let bytes = fs::read(file).unwrap();
    let fixture: Value = serde_json::from_slice(&bytes).unwrap();
    let output = Command::new("node")
        .arg(root().join("tests/parity/scripts/weights-oracle.mjs"))
        .arg("--vectors")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        bytes, output.stdout,
        "Frozen JS weights vectors changed; do not rewrite expectations"
    );
    for (index, case) in fixture["vectors"].as_array().unwrap().iter().enumerate() {
        assert_eq!(
            execute(&case["request"]),
            case["expected"],
            "Frozen scenario {index}"
        );
    }
}

#[test]
fn mass_ties_odd_sit_out_and_no_corruption_repair() {
    assert_eq!(
        normalize_integer_weights(&[1.0, 1.0, 1.0], Some(4.0)).unwrap(),
        vec![2.0, 1.0, 1.0]
    );
    assert_eq!(
        normalize_integer_weights(&[2.0, 2.0, 2.0, 0.0], None).unwrap(),
        vec![2.0, 1.0, 1.0, 0.0]
    );
    assert_eq!(
        normalize_integer_weights(&[1.0, 1.0, 1.0], Some(2.0)).unwrap(),
        vec![1.0, 1.0, 0.0]
    );
    for target in [None, Some(0.0), Some(2.0)] {
        assert_eq!(
            normalize_integer_weights(&[0.0, 0.0], target)
                .unwrap_err()
                .kind,
            ErrorKind::ZeroTotal
        );
    }
    assert_eq!(
        normalize_integer_weights(&[], None).unwrap(),
        Vec::<f64>::new()
    );
    assert!(normalize_integer_weights(&[], Some(1.0)).is_err());
    for n in [3, 5, 7, 9, 16, 33, 1200] {
        let mut rng = stream("mass", "weights").unwrap();
        let initial = neutral_weights(n as f64).unwrap();
        let before = initial.clone();
        let mut clone = rng.clone();
        let order = fisher_yates(n as f64, &mut clone).unwrap();
        let once = apply_diversity_passes(&initial, 1.0, &mut rng).unwrap();
        if n % 2 == 1 {
            assert_eq!(once[order[n - 1]], 1.0);
        }
        let result = apply_diversity_passes(&initial, 12.0, &mut rng).unwrap();
        assert_eq!(result.iter().sum::<f64>(), n as f64);
        assert!(result.iter().all(|x| x.fract() == 0.0 && *x >= 0.0));
        assert_eq!(validate_numeric_weights(&result, n as f64, "DNA"), None);
        assert_eq!(initial, before);
    }
    let mut rng = Rng::new([1, 2, 3, 4]);
    let before = rng.clone();
    assert_eq!(redistribute_pair(0.0, 0.0, &mut rng).unwrap(), [0.0, 0.0]);
    assert_eq!(rng, before);
    let zeros = apply_diversity_passes(&[0.0, 0.0, 0.0], 3.0, &mut rng).unwrap();
    assert_eq!(zeros, vec![0.0; 3]);
    assert!(normalize_integer_weights(&zeros, None).is_err());
}

#[test]
fn trigger_and_invalid_input_consumption_matches_reference_boundaries() {
    let mut rng = Rng::new([1, 2, 3, 4]);
    let mut expected = rng.clone();
    for _ in 0..4 {
        expected.uniform_int(4).unwrap();
    }
    assert_eq!(triggers(&[0.0, 4.0, 0.0, 0.0], &mut rng).unwrap(), vec![1]);
    assert_eq!(rng, expected);
    let before = rng.clone();
    assert!(triggers(&[], &mut rng).unwrap().is_empty());
    assert!(triggers(&[0.0], &mut rng).unwrap().is_empty());
    assert_eq!(triggers(&[1.0], &mut rng).unwrap(), vec![0]);
    assert_eq!(rng, before);
    assert!(neutral_weights(f64::NAN).is_err());
    assert!(fisher_yates(f64::NAN, &mut rng).unwrap().is_empty());
    assert_eq!(rng, before);
    assert!(fisher_yates(1.5, &mut rng).is_err());
    assert_eq!(rng, before);
    let corrupt = [f64::NAN, -1.0];
    let copy = apply_diversity_passes(&corrupt, 0.0, &mut rng).unwrap();
    assert!(copy[0].is_nan());
    assert_eq!(copy[1], -1.0);
    assert!(normalize_integer_weights(&corrupt, None).is_err());
    assert!(validate_numeric_weights(&corrupt, 2.0, "DNA").is_some());
}

#[test]
fn thousands_of_deterministic_full_arrays_messages_and_rng_states_match_javascript() {
    let mut requests = Vec::new();
    let mut data = stream("weights-corpus-v1", "synthetic-input-only").unwrap();
    for index in 0..2048u64 {
        let n = (index % 33) as usize;
        let initial: Vec<_> = (0..n)
            .map(|i| f64::from(data.uniform_int(31).unwrap()) + if i == 0 { 1.0 } else { 0.0 })
            .collect();
        requests.push(request(
            index,
            &initial,
            vec![
                json!({"op":"normalize"}),
                json!({"op":"validate","n":bits(n as f64),"label":"DNA"}),
                json!({"op":"triggers"}),
                json!({"op":"diversity","passes":bits((index%6)as f64)}),
                json!({"op":"validate","n":bits(n as f64),"label":"DNA"}),
                json!({"op":"triggers"}),
                json!({"op":"shuffle","n":bits(n as f64)}),
                json!({"op":"normalize","target":bits(n as f64)}),
            ],
        ));
    }
    for index in 0..2048u64 {
        let n = (index % 20 + 1) as usize;
        let initial: Vec<_> = (0..n)
            .map(|i| f64::from(data.uniform_int(1000).unwrap()) + if i == 0 { 1.0 } else { 0.0 })
            .collect();
        let target = data.uniform_int(10000).unwrap() as f64;
        let normalized = normalize_integer_weights(&initial, Some(target)).unwrap();
        assert_eq!(normalized.iter().sum::<f64>(), target);
        assert!(normalized
            .iter()
            .all(|x| x.is_finite() && x.fract() == 0.0 && *x >= 0.0));
        requests.push(request(
            10000 + index,
            &initial,
            vec![
                json!({"op":"normalize","target":bits(target)}),
                json!({"op":"validate","n":bits(n as f64),"label":"Mutation.racketReplace"}),
            ],
        ));
    }
    for a in 0..21 {
        for b in 0..21 {
            requests.push(request(
                20000 + (a * 21 + b) as u64,
                &[],
                vec![
                    json!({"op":"redistribute","a":bits(a as f64),"b":bits(b as f64)}),
                    json!({"op":"triggers"}),
                    json!({"op":"validate","n":bits(2.0),"label":"pair"}),
                ],
            ));
        }
    }
    let arrays = vec![
        vec![],
        vec![0.0],
        vec![0.0, 0.0],
        vec![1.0, -1.0],
        vec![1.0, 0.5],
        vec![1.0, f64::NAN],
        vec![1.0, f64::INFINITY],
        vec![-0.0, 1.0],
        vec![1.0, 1.0, 1.0],
        vec![5.0, 0.0, 3.0, 9.0, 1.0],
        vec![4294967295.0, 1.0],
        vec![9007199254740991.0, 1.0],
        vec![f64::MAX, f64::MAX],
        vec![f64::MAX, 1.0],
    ];
    let targets = [
        -1.0,
        -0.0,
        0.0,
        1.0,
        2.0,
        3.0,
        4.0,
        1.5,
        f64::NAN,
        f64::INFINITY,
        1e-7,
        1e21,
    ];
    for weights in &arrays {
        for target in targets {
            requests.push(request(
                requests.len() as u64,
                weights,
                vec![
                    json!({"op":"normalize","target":bits(target)}),
                    json!({"op":"validate","n":bits(target),"label":"DNA"}),
                ],
            ));
        }
    }
    for n in [
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        -2.5,
        -1.0,
        -0.0,
        0.0,
        0.5,
        1.0,
        1.5,
        2.0,
        3.5,
        4294967296.0,
        1e21,
    ] {
        requests.push(request(
            requests.len() as u64,
            &[],
            vec![
                json!({"op":"neutral","n":bits(n)}),
                json!({"op":"shuffle","n":bits(n)}),
            ],
        ));
    }
    for weights in &arrays[..10] {
        for passes in [
            f64::NAN,
            f64::NEG_INFINITY,
            -1.0,
            -0.0,
            0.0,
            0.5,
            1.0,
            1.5,
            3.0,
        ] {
            requests.push(request(
                requests.len() as u64,
                weights,
                vec![
                    json!({"op":"diversity","passes":bits(passes)}),
                    json!({"op":"triggers"}),
                ],
            ));
        }
    }
    for input in [
        Value::Null,
        json!({"not":"array"}),
        json!([{ "other":"1" },bits(1.0)]),
        json!([{ "other":null },bits(1.0)]),
        json!([{ "other":true },bits(1.0)]),
    ] {
        for n in [2.0, 1.5, -0.0, f64::NAN, f64::INFINITY, 1e21, 1e-7] {
            requests.push(request(
                requests.len() as u64,
                &[],
                vec![json!({"op":"validate","values":input,"n":bits(n),"label":"Mutation/🎾"})],
            ));
        }
    }
    for (a, b) in [
        (-1.0, 2.0),
        (0.5, 0.5),
        (-1.0, 0.0),
        (0.25, 0.0),
        (f64::NAN, 1.0),
        (f64::MAX, f64::MAX),
        (4294967295.0, 0.0),
        (4294967296.0, 0.0),
    ] {
        requests.push(request(
            requests.len() as u64,
            &[],
            vec![json!({"op":"redistribute","a":bits(a),"b":bits(b)})],
        ));
    }
    for n in [0, 1, 2, 3, 7, 31, 32, 1199, 1200, 1201, 11999, 12000] {
        let weights = vec![1.0; n];
        requests.push(request(
            requests.len() as u64,
            &weights,
            vec![
                json!({"op":"normalize"}),
                json!({"op":"diversity","passes":bits(2.0)}),
                json!({"op":"triggers"}),
                json!({"op":"validate","n":bits(n as f64),"label":"DNA"}),
            ],
        ));
    }
    requests.push(request(
        requests.len() as u64,
        &[1.0],
        vec![json!({"op":"diversity","passes":bits(100000.0)})],
    ));
    let expected: Vec<_> = requests.iter().map(execute).collect();
    let response = oracle(&requests);
    let actual = response["results"].as_array().unwrap();
    assert_eq!(actual.len(), expected.len());
    let mut actions = 0;
    let mut words = 0u64;
    let mut errors = 0;
    for (index, (javascript, rust)) in actual.iter().zip(&expected).enumerate() {
        assert_eq!(
            rust, javascript,
            "Exact weights discrepancy at scenario {index}: {}",
            requests[index]
        );
        for result in rust["results"].as_array().unwrap() {
            actions += 1;
            words += result["draws"].as_u64().unwrap();
            if result["ok"] == false {
                errors += 1;
            }
        }
    }
    println!("Exact JS/Rust weights parity: {} scenarios, {actions} actions, {words} words, {errors} matching errors; transcript SHA-256 {}",requests.len(),response["resultSha256"].as_str().unwrap());
}
