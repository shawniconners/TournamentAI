use serde_json::{json, Value};
use std::{
    fs,
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
};
use tournamentai_random_v1::{
    cyrb128, cyrb128_utf16, stream, stream_utf16, RandomError, Rng, RANDOM_VERSION, TWO32,
    ZERO_STATE_FALLBACK,
};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}
fn units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}
fn unit_array(value: &Value) -> Vec<u16> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item.as_u64().unwrap() as u16)
        .collect()
}
fn state(value: &Value) -> [u32; 4] {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item.as_u64().unwrap() as u32)
        .collect::<Vec<_>>()
        .try_into()
        .unwrap()
}
fn bits(value: f64) -> String {
    format!("{:016x}", value.to_bits())
}
fn bound(value: f64) -> Value {
    json!({"kind":"uniform","boundBits64":bits(value)})
}
fn actions() -> Vec<Value> {
    let mut actions = vec![json!({"kind":"next"}); 8];
    actions.extend(
        [
            1.0,
            2.0,
            3.0,
            7.0,
            65537.0,
            2147483649.0,
            4294967295.0,
            4294967296.0,
        ]
        .map(bound),
    );
    actions.extend(vec![json!({"kind":"unit53"}); 4]);
    actions.extend(vec![json!({"kind":"next"}); 8]);
    actions
}

fn draws_between(before: &Rng, after: &Rng) -> usize {
    let mut probe = before.clone();
    for draws in 0..4096 {
        if probe == *after {
            return draws;
        }
        probe.next_u32();
    }
    panic!("Test corpus consumed more than 4095 words in one action");
}

fn execute(request: &Value) -> Value {
    if request["kind"] == "hash" {
        return json!({"ok":true,"hash":cyrb128_utf16(&unit_array(&request["units"]))});
    }
    let rng = if request["kind"] == "state" {
        Ok(Rng::new(state(&request["state"])))
    } else {
        stream_utf16(&unit_array(&request["seed"]), &unit_array(&request["path"]))
    };
    let Ok(mut rng) = rng else {
        return json!({"ok":false});
    };
    let initial = rng.state();
    let mut results = Vec::new();
    for action in request["actions"].as_array().unwrap() {
        let before = rng.clone();
        let mut result = match action["kind"].as_str().unwrap() {
            "next" => json!({"ok":true,"value":rng.next_u32()}),
            "uniform" => {
                let value = f64::from_bits(
                    u64::from_str_radix(action["boundBits64"].as_str().unwrap(), 16).unwrap(),
                );
                match rng.uniform_int_number(value) {
                    Ok(value) => json!({"ok":true,"value":value}),
                    Err(_) => json!({"ok":false}),
                }
            }
            "unit53" => json!({"ok":true,"bits64":bits(rng.unit53())}),
            _ => panic!("Unknown test action"),
        };
        result["draws"] = json!(draws_between(&before, &rng));
        result["state"] = json!(rng.state());
        results.push(result);
    }
    json!({"ok":true,"initialState":initial,"results":results,"finalState":rng.state()})
}

fn oracle(requests: &[Value]) -> Value {
    let script = root().join("tests/parity/scripts/random-oracle.mjs");
    assert!(
        root().join("tests/parity/node_modules/typescript").is_dir(),
        "Run npm --prefix tests/parity ci --legacy-peer-deps first"
    );
    let mut child = Command::new("node")
        .arg(script)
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
        "JavaScript oracle failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn frozen_javascript_vectors_regenerate_and_match_rust() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/reference-vectors.json");
    let bytes = fs::read(&path).unwrap();
    let fixture: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(fixture["reference"]["version"], RANDOM_VERSION);
    assert!(fixture["reference"]["verifiedSourceCommit"].is_null());
    let output = Command::new("node")
        .arg(root().join("tests/parity/scripts/random-oracle.mjs"))
        .arg("--vectors")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(bytes, output.stdout, "Frozen randomness vectors no longer regenerate byte-for-byte; never rewrite them to hide a discrepancy");
    for (index, vector) in fixture["vectors"].as_array().unwrap().iter().enumerate() {
        assert_eq!(
            execute(&vector["request"]),
            vector["expected"],
            "Frozen vector {index}"
        );
    }
    println!("Frozen JS vectors: {} exact scenarios, including UTF-16 lone surrogates and all-zero fallback.", fixture["vectors"].as_array().unwrap().len());
}

#[test]
fn existing_numeric_fixture_preserves_mixed_consumption_order() {
    let fixture: Value = serde_json::from_slice(
        &fs::read(root().join("tests/reference-fixtures/numeric-v1.json")).unwrap(),
    )
    .unwrap();
    let expected = &fixture["random"];
    let mut rng = stream(
        expected["seed"].as_str().unwrap(),
        expected["path"].as_str().unwrap(),
    )
    .unwrap();
    for word in expected["words"].as_array().unwrap() {
        assert_eq!(rng.next_u32(), word.as_u64().unwrap() as u32);
    }
    for draw in expected["bounded"].as_array().unwrap() {
        assert_eq!(
            rng.uniform_int(draw["bound"].as_u64().unwrap()).unwrap(),
            draw["result"].as_u64().unwrap() as u32
        );
    }
    for value in expected["unit53"].as_array().unwrap() {
        assert_eq!(bits(rng.unit53()), value["bits64"].as_str().unwrap());
    }
}

#[test]
fn state_consumption_validation_and_string_contract() {
    assert_eq!(Rng::new([0; 4]).state(), ZERO_STATE_FALLBACK);
    let mut rng = Rng::new([1, 2, 3, 4]);
    let before = rng.clone();
    assert_eq!(rng.uniform_int(1), Ok(0));
    assert_eq!(rng, before);
    for n in [0, TWO32 + 1, u64::MAX] {
        assert_eq!(rng.uniform_int(n), Err(RandomError::InvalidBound));
        assert_eq!(rng, before);
    }
    for n in [
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        -0.0,
        -1.0,
        0.5,
        1.5,
        TWO32 as f64 + 1.0,
    ] {
        assert_eq!(rng.uniform_int_number(n), Err(RandomError::InvalidBound));
        assert_eq!(rng, before);
    }
    let mut probe = before.clone();
    let word = probe.next_u32();
    assert_eq!(rng.uniform_int(TWO32), Ok(word));
    assert_eq!(rng, probe);
    let mut after_two = rng.clone();
    after_two.next_u32();
    after_two.next_u32();
    let value = rng.unit53();
    assert!((0.0..1.0).contains(&value));
    assert_eq!(rng, after_two);
    assert_eq!(stream("", "path"), Err(RandomError::EmptySeed));
    assert!(stream(" ", "").is_ok()); // Source does not impose SEED_PATTERN here.
    for text in ["", "ascii", "é", "e\u{301}", "日本語", "🎾", "a\0b"] {
        assert_eq!(cyrb128(text), cyrb128_utf16(&units(text)));
    }
    assert_ne!(cyrb128("é"), cyrb128("e\u{301}"));
    assert_eq!(stream("a|b", "c"), stream("a", "b|c")); // Literal reference delimiter, no new escaping.
}

#[test]
fn independent_named_streams_never_share_draws() {
    let mut a = stream(
        "0123456789abcdef0123456789abcdef",
        "initial/player/0/instructions",
    )
    .unwrap();
    let mut b = stream(
        "0123456789abcdef0123456789abcdef",
        "initial/player/0/constants",
    )
    .unwrap();
    let mut fresh_b = b.clone();
    for _ in 0..4096 {
        a.next_u32();
    }
    for _ in 0..256 {
        assert_eq!(b.next_u32(), fresh_b.next_u32());
    }
}

// Invert the xoshiro output function to TEST a chosen first word. This is not
// a production seed transformation and does not alter the generator algorithm.
fn state_for_words(first: u32, second: u32) -> [u32; 4] {
    let inverse = |word: u32| {
        word.wrapping_mul(0x38e38e39)
            .rotate_right(7)
            .wrapping_mul(0xcccccccd)
    };
    let s1 = inverse(first);
    [0, s1, s1 ^ inverse(second), 1]
}

#[test]
fn forced_rejections_and_unit53_endpoints() {
    let initial = state_for_words(u32::MAX, 0);
    let mut probe = Rng::new(initial);
    assert_eq!(probe.next_u32(), u32::MAX);
    assert_eq!(probe.next_u32(), 0);
    let mut rng = Rng::new(initial);
    assert_eq!(rng.uniform_int(3), Ok(0));
    assert_eq!(rng, probe);
    let mut zero = Rng::new(state_for_words(0, 0));
    assert_eq!(zero.unit53().to_bits(), 0.0f64.to_bits());
    let mut maximum = Rng::new(state_for_words(u32::MAX, u32::MAX));
    assert_eq!(maximum.unit53().to_bits(), 0x3fefffffffffffff);
}

#[test]
fn thousands_of_seeds_streams_sequences_and_boundaries_match_live_javascript() {
    let mut requests = Vec::new();
    for index in 0..4096u64 {
        let a = (index + 1).wrapping_mul(0x9e3779b97f4a7c15);
        let b = index.rotate_left(17).wrapping_mul(0xbf58476d1ce4e5b9);
        let seed = format!("{a:016x}{b:016x}");
        let path = match index % 8 {
            0 => format!("initial/player/{}/instructions", index % 128),
            1 => format!("initial/player/{}/constants", index % 128),
            2 => format!("initial/player/{}/variables", index % 128),
            3 => format!("initial/player/{}/diversity/dna", index % 128),
            4 => format!("mutate/racketSwap/position/{}", index % 1200),
            5 => format!(
                "practice-main/{}/round/1/bucket/1-2/pair/0/point/{}/random-point-v1",
                index + 1,
                index % 1000
            ),
            6 => format!(
                "practice-main/{}/round/1/bucket/1-2/pair/0/set/1/game/1/game-deadlock-coin-v1",
                index + 1
            ),
            _ => format!(
                "championship/1/round/1/bucket/1-2/pair/0/set/{}/tiebreak-deadlock-coin-v1",
                index % 3 + 1
            ),
        };
        requests.push(json!({"kind":"hash","units":units(&seed)}));
        requests.push(
            json!({"kind":"stream","seed":units(&seed),"path":units(&path),"actions":actions()}),
        );
    }
    let unicode = vec![
        vec![],
        units(" "),
        units("a|b"),
        units("\0"),
        units("é"),
        units("e\u{301}"),
        units("日本語"),
        units("🎾"),
        vec![0xd800],
        vec![0xdc00],
        vec![0xd800, 0],
        vec![0xffff, 0xfffe],
        vec![0xdfff, 0xd800],
        vec![0xd83c, 0xdfbe],
        units("\r\n"),
        units("seed/path/⚡"),
    ];
    for seed in &unicode {
        requests.push(json!({"kind":"hash","units":seed}));
        for path in &unicode {
            requests.push(json!({"kind":"stream","seed":seed,"path":path,"actions":actions()}));
        }
    }
    for index in 0..1024u32 {
        let text: Vec<u16> = (0..(index % 33 + 1))
            .map(|offset| index.wrapping_mul(40503).wrapping_add(offset * 7919) as u16)
            .collect();
        requests.push(json!({"kind":"hash","units":text}));
    }
    requests.push(json!({"kind":"hash","units":vec![0xd800u16;16384]}));
    let mut states = vec![[0; 4], [u32::MAX; 4]];
    for bit in 0..128 {
        let mut state = [0; 4];
        state[bit / 32] = 1 << (bit % 32);
        states.push(state);
    }
    for index in 0..512u32 {
        states.push([
            index.wrapping_mul(2654435761),
            index.rotate_left(13),
            index.wrapping_mul(2246822519),
            !index,
        ]);
    }
    for state in states {
        requests.push(json!({"kind":"state","state":state,"actions":actions()}));
    }
    for n in [
        2u64, 3, 7, 65537, 2147483647, 2147483648, 2147483649, 4294967295, 4294967296,
    ] {
        let limit = TWO32 - TWO32 % n;
        for first in [0, 1, limit - 1, limit, u64::from(u32::MAX)] {
            if first >= TWO32 {
                continue;
            }
            requests.push(json!({"kind":"state","state":state_for_words(first as u32,0),"actions":[bound(n as f64),json!({"kind":"next"}),json!({"kind":"unit53"})]}));
        }
    }
    for first in [0, 1, 31, 32, 63, 64, 0x80000000, u32::MAX] {
        for second in [0, 1, 31, 32, 63, 64, 0x80000000, u32::MAX] {
            requests.push(json!({"kind":"state","state":state_for_words(first,second),"actions":[json!({"kind":"unit53"}),json!({"kind":"next"})]}));
        }
    }
    let invalid_bounds = [
        -1.0,
        -0.0,
        0.0,
        0.5,
        1.5,
        f64::from_bits(1.0f64.to_bits() + 1),
        TWO32 as f64 - 0.5,
        TWO32 as f64 + 0.5,
        TWO32 as f64 + 1.0,
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::MAX,
    ];
    let mut invalid_actions: Vec<_> = invalid_bounds.into_iter().map(bound).collect();
    invalid_actions.extend(actions());
    requests.push(json!({"kind":"state","state":[1,2,3,4],"actions":invalid_actions}));
    for path in ["long/sequence/a", "long/sequence/b"] {
        requests.push(json!({"kind":"stream","seed":units("0123456789abcdef0123456789abcdef"),"path":units(path),"actions":vec![json!({"kind":"next"});4096]}));
    }
    let expected: Vec<_> = requests.iter().map(execute).collect();
    let response = oracle(&requests);
    assert_eq!(response["reference"]["version"], RANDOM_VERSION);
    let actual = response["results"].as_array().unwrap();
    assert_eq!(actual.len(), expected.len());
    let mut action_count = 0usize;
    let mut rejection_draws = 0u64;
    for (index, (javascript, rust)) in actual.iter().zip(&expected).enumerate() {
        assert_eq!(
            rust, javascript,
            "Exact random-contract discrepancy at case {index}: {}",
            requests[index]
        );
        if let Some(results) = rust["results"].as_array() {
            action_count += results.len();
            for (action, result) in requests[index]["actions"]
                .as_array()
                .unwrap()
                .iter()
                .zip(results)
            {
                if action["kind"] == "uniform" && result["ok"] == true {
                    rejection_draws += result["draws"].as_u64().unwrap().saturating_sub(1);
                }
            }
        }
    }
    assert!(
        rejection_draws > 1000,
        "Corpus did not exercise enough actual rejection draws"
    );
    println!("Exact JS/Rust randomness parity: {} scenarios, {action_count} mixed actions, {rejection_draws} rejection draws; transcript SHA-256 {}",requests.len(),response["resultSha256"].as_str().unwrap());
}
