use serde_json::{json, Value};
use std::{
    fs,
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
};
use tournamentai_initialization_v1::*;
use tournamentai_random_v1::stream;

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
fn read(x: &Value) -> f64 {
    if let Some(s) = x["$f64"].as_str() {
        if s == "NaN" {
            f64::NAN
        } else {
            f64::from_bits(u64::from_str_radix(s, 16).unwrap())
        }
    } else {
        x.as_f64().unwrap_or(f64::NAN)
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
fn floats(xs: impl IntoIterator<Item = f64>) -> Value {
    Value::Array(xs.into_iter().map(n).collect())
}
fn shape(v: &Value) -> Shape {
    Shape {
        constants: read(&v["constants"]),
        variables: read(&v["variables"]),
    }
}
fn sources(v: &Value) -> Result<Vec<InitializationSource>, InitializationError> {
    let mut result = Vec::new();
    let mut ids = std::collections::HashSet::new();
    for s in v.as_array().unwrap() {
        let id = s["hopperId"]
            .as_str()
            .ok_or_else(|| InitializationError("Each BallHopper may be chosen once.".into()))?;
        if id.is_empty() || !ids.insert(id) {
            return Err(InitializationError(
                "Each BallHopper may be chosen once.".into(),
            ));
        }
        let m = read(&s["valueP95Absolute"]);
        if !m.is_finite() || !(0. ..=FLOAT32_MAX).contains(&m) {
            return Err(InitializationError(
                "Practice profile scale is invalid.".into(),
            ));
        }
        result.push(InitializationSource {
            hopper_id: id.into(),
            value_p95_absolute: m,
        });
    }
    Ok(result)
}
fn band(v: &Value) -> InitializationBand {
    InitializationBand {
        start: read(&v["start"]),
        end: read(&v["end"]),
        count: read(&v["count"]),
        exponent: read(&v["exponent"]),
        min: read(&v["min"]),
        max: read(&v["max"]),
    }
}
fn encoded_band(b: &InitializationBand) -> Value {
    json!({"start":n(b.start),"end":n(b.end),"count":n(b.count),"exponent":n(b.exponent),"min":n(b.min),"max":n(b.max)})
}
fn bounds(b: &InitializationBand) -> Value {
    let xs = felt_bounds(b);
    json!({"f64":floats(xs),"f32":xs.map(|x|format!("{:08x}",(x as f32).to_bits()))})
}
fn inspect(p: InitializationProfile, s: Shape) -> Result<Value, InitializationError> {
    fn detail(bs: &[InitializationBand], count: f64) -> Result<Value, InitializationError> {
        let idx = band_index(bs, count)?
            .into_iter()
            .map(|b| bs.iter().position(|x| std::ptr::eq(x, b)).unwrap() as f64)
            .collect::<Vec<_>>();
        let mut positions = Vec::new();
        for b in bs {
            for offset in [b.start, (b.start + b.end) / 2., b.end - 1.] {
                positions
                    .push(json!({"offset":n(offset),"band":encoded_band(band_at(bs,offset)?)}));
            }
        }
        Ok(
            json!({"bounds":bs.iter().map(bounds).collect::<Vec<_>>(),"index":floats(idx),"positions":positions}),
        )
    }
    Ok(
        json!({"profile":encode(serde_json::to_value(&p).unwrap()),"constants":detail(&p.constants,s.constants)?,"variables":detail(&p.variables,s.variables)?}),
    )
}
fn execute(r: &Value) -> Value {
    let result: Result<Value, InitializationError> = (|| {
        Ok(match r["op"].as_str().unwrap() {
            "ceiling" => n(ceiling_exponent(read(&r["m"]))?),
            "magnitude" => n(band_magnitude(read(&r["e"]))),
            "allocate" => floats(allocate(
                read(&r["count"]),
                &r["weights"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(read)
                    .collect::<Vec<_>>(),
            )?),
            "sources" => inspect(
                profile_from_sources(&sources(&r["sources"])?, shape(&r["shape"]))?,
                shape(&r["shape"]),
            )?,
            "build" => {
                let hs = r["hoppers"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|h| {
                        let p = &h["practiceProfile"];
                        PracticeHopper {
                            id: h["id"].as_str().unwrap().into(),
                            name: h["name"].as_str().map(str::to_owned),
                            practice_profile: if p.is_null() {
                                None
                            } else {
                                Some(StoredPracticeProfile {
                                    profile_version: read(&p["profileVersion"]),
                                    scope: p["scope"].as_str().unwrap_or("").into(),
                                    value_p95_absolute: read(&p["scale"]["valueP95Absolute"]),
                                })
                            },
                        }
                    })
                    .collect::<Vec<_>>();
                inspect(
                    build_initialization_profile(&hs, shape(&r["shape"]))?,
                    shape(&r["shape"]),
                )?
            }
            "assert" => encode(
                serde_json::to_value(assert_initialization_profile(
                    &r["profile"],
                    shape(&r["shape"]),
                )?)
                .unwrap(),
            ),
            "tamper" => {
                let mut s = shape(&r["shape"]);
                let mut p =
                    serde_json::to_value(profile_from_sources(&sources(&r["sources"])?, s)?)
                        .unwrap();
                match r["change"].as_str().unwrap() {
                    "extra" => p["extra"] = json!(true),
                    "bound" => p["variables"][0]["max"] = json!(99),
                    "sourceOrder" => p["sources"].as_array_mut().unwrap().reverse(),
                    "version" => p["version"] = json!("multi-scale-v0"),
                    "basis" => p["basis"] = json!("championship"),
                    "allocation" => p["allocation"] = json!("other"),
                    "gap" => {
                        let x = p["constants"][0]["end"].as_f64().unwrap() + 1.;
                        p["constants"][0]["end"] = json!(x);
                    }
                    "shape" => s.constants += 1.,
                    _ => {}
                }
                encode(serde_json::to_value(assert_initialization_profile(&p, s)?).unwrap())
            }
            "index" => Value::Array(
                band_index(
                    &r["bands"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(band)
                        .collect::<Vec<_>>(),
                    read(&r["count"]),
                )?
                .into_iter()
                .map(encoded_band)
                .collect(),
            ),
            "at" => encoded_band(band_at(
                &r["bands"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(band)
                    .collect::<Vec<_>>(),
                read(&r["offset"]),
            )?),
            "bounds" => bounds(&band(&r["band"])),
            _ => panic!("Unknown action"),
        })
    })();
    match result {
        Ok(value) => json!({"ok":true,"value":value,"inputUnchanged":true}),
        Err(e) => {
            json!({"ok":false,"error":if e.0=="Allocation remainder index is undefined." {"<JavaScript runtime error>"}else{&e.0}})
        }
    }
}
fn oracle(requests: &[Value]) -> Value {
    let mut child = Command::new("node")
        .arg(root().join("tests/parity/scripts/initialization-oracle.mjs"))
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

#[test]
fn frozen_vectors_match_original_source_and_regenerate_byte_exactly() {
    let bytes = fs::read(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/reference-vectors.json"),
    )
    .unwrap();
    let output = Command::new("node")
        .arg(root().join("tests/parity/scripts/initialization-oracle.mjs"))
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
        assert_eq!(execute(&v["request"]), v["expected"], "Frozen case {i}");
    }
}

#[test]
fn exact_default_profile_mass_coverage_minimum_one_and_small_subsets() {
    let p = profile_from_sources(
        &[InitializationSource {
            hopper_id: "synthetic".into(),
            value_p95_absolute: 5_700_000.,
        }],
        Shape {
            constants: 100.,
            variables: 100.,
        },
    )
    .unwrap();
    assert_eq!(p.ceiling_exponent, 7.);
    assert_eq!(p.working_ceiling, 10_000_000.);
    assert_eq!(
        p.constants.iter().map(|b| b.count).collect::<Vec<_>>(),
        CONSTANT_WEIGHTS
    );
    assert_eq!(
        p.variables.iter().map(|b| b.count).collect::<Vec<_>>(),
        VARIABLE_WEIGHTS
    );
    assert_eq!(
        allocate(3., &VARIABLE_WEIGHTS).unwrap(),
        vec![1., 0., 0., 1., 0., 0., 1.]
    );
    assert_eq!(
        allocate(1., &VARIABLE_WEIGHTS).unwrap(),
        vec![0., 0., 0., 0., 0., 0., 1.]
    );
    assert_eq!(
        allocate(5., &[99., 1., 0., 0.]).unwrap(),
        vec![2., 1., 1., 1.]
    );
    assert_eq!(
        allocate(6., &[1., 1., 1., 1.]).unwrap(),
        vec![2., 2., 1., 1.]
    );
    for weights in [&CONSTANT_WEIGHTS[..], &VARIABLE_WEIGHTS[..]] {
        for count in 1..=12000 {
            let xs = allocate(f64::from(count), weights).unwrap();
            assert_eq!(xs.iter().sum::<f64>(), f64::from(count));
            assert!(xs.iter().all(|&x| x >= 0. && x.fract() == 0.));
            if count as usize >= weights.len() {
                assert!(xs.iter().all(|&x| x >= 1.));
            } else {
                assert_eq!(xs.iter().filter(|&&x| x == 1.).count(), count as usize);
            }
        }
    }
    for m in [0., f64::from_bits(1), 1e-38, 1e-37, 37., FLOAT32_MAX] {
        for count in [1., 2., 3., 7., 10., 99., 100., 11999., 12000.] {
            let p = profile_from_sources(
                &[InitializationSource {
                    hopper_id: "synthetic".into(),
                    value_p95_absolute: m,
                }],
                Shape {
                    constants: count,
                    variables: count,
                },
            )
            .unwrap();
            for bs in [&p.constants, &p.variables] {
                let mut at = 0.;
                for b in bs {
                    assert_eq!(b.start, at);
                    assert_eq!(b.end - b.start, b.count);
                    assert!(b.exponent >= -37. && b.exponent <= 39.);
                    let [lo, hi] = felt_bounds(b);
                    assert!(lo.is_finite() && hi.is_finite() && lo < 0. && hi > 0.);
                    at = b.end;
                }
                assert_eq!(at, count);
                assert_eq!(band_index(bs, count).unwrap().len(), count as usize);
                assert!(band_at(bs, count).is_err());
            }
        }
    }
}

#[test]
fn practice_only_selection_order_and_stored_validation() {
    let shape = Shape {
        constants: 10.,
        variables: 7.,
    };
    let h = PracticeHopper {
        id: "synthetic".into(),
        name: Some("Synthetic".into()),
        practice_profile: Some(StoredPracticeProfile {
            profile_version: 1.,
            scope: "practice".into(),
            value_p95_absolute: 37.,
        }),
    };
    let p = build_initialization_profile(std::slice::from_ref(&h), shape).unwrap();
    let stored = serde_json::to_value(&p).unwrap();
    assert_eq!(assert_initialization_profile(&stored, shape).unwrap(), p);
    let mut extra = stored.clone();
    extra["championship"] = json!(0);
    assert!(assert_initialization_profile(&extra, shape).is_err());
    let mut bad = h.clone();
    bad.practice_profile.as_mut().unwrap().scope = "championship".into();
    assert!(build_initialization_profile(&[bad], shape).is_err());
    let mut bad = h.clone();
    bad.practice_profile.as_mut().unwrap().scope = "exhibition".into();
    assert!(build_initialization_profile(&[bad], shape).is_err());
    let mut bad = h.clone();
    bad.practice_profile = None;
    assert!(build_initialization_profile(&[bad], shape).is_err());
    let ss = vec![
        InitializationSource {
            hopper_id: "\u{e000}".into(),
            value_p95_absolute: 37.,
        },
        InitializationSource {
            hopper_id: "\u{10000}".into(),
            value_p95_absolute: -0.,
        },
    ];
    let mut reverse = ss.clone();
    reverse.reverse();
    assert_eq!(
        profile_from_sources(&ss, shape).unwrap(),
        profile_from_sources(&reverse, shape).unwrap()
    );
    assert_eq!(
        profile_from_sources(&ss, shape).unwrap().sources[0].hopper_id,
        "\u{10000}"
    );
}

#[test]
fn thousands_of_exact_javascript_profiles_boundaries_allocations_and_errors() {
    let mut requests = Vec::new();
    let mut rng = stream("synthetic-initialization-v1", "differential-corpus").unwrap();
    for exponent in -324..=309 {
        let p = format!("1e{exponent}").parse::<f64>().unwrap();
        let near = if p.is_finite() && p > 0. {
            vec![
                f64::from_bits(p.to_bits() - 1),
                p,
                f64::from_bits(p.to_bits() + 1),
            ]
        } else {
            vec![p]
        };
        for m in near {
            requests.push(json!({"op":"ceiling","m":n(m)}));
        }
        requests.push(json!({"op":"magnitude","e":exponent}));
    }
    for i in 0..2048 {
        let exponent = rng.uniform_int(350).unwrap() as i32 - 311;
        let decimal = format!("1e{exponent}").parse::<f64>().unwrap();
        let m = (decimal * (1. + rng.unit53() * 8.)).min(FLOAT32_MAX);
        let c = 1 + rng.uniform_int(180).unwrap();
        let v = 1 + rng.uniform_int(180).unwrap();
        let sources = json!([{ "hopperId":format!("synthetic-{i}"),"valueP95Absolute":n(m)},{"hopperId":"\u{e000}","valueP95Absolute":n(m/2.)},{"hopperId":"\u{10000}","valueP95Absolute":n(0.)}]);
        requests
            .push(json!({"op":"sources","sources":sources,"shape":{"constants":c,"variables":v}}));
        if i < 128 {
            for change in [
                "none",
                "extra",
                "bound",
                "sourceOrder",
                "version",
                "basis",
                "allocation",
                "gap",
                "shape",
                "numericSpelling",
            ] {
                requests.push(json!({"op":"tamper","sources":sources,"shape":{"constants":c,"variables":v},"change":change}));
            }
        }
        let count = 1 + rng.uniform_int(12000).unwrap();
        let k = 1 + rng.uniform_int(18).unwrap();
        let mut weights = (0..k)
            .map(|_| rng.uniform_int(100).unwrap())
            .collect::<Vec<_>>();
        weights[0] += 1;
        requests.push(json!({"op":"allocate","count":count,"weights":weights}));
    }
    for e in -37..=39 {
        for count in [1, 2, 3, 6, 7, 9, 10, 11, 100, 12000] {
            requests.push(json!({"op":"sources","sources":[{"hopperId":"synthetic-boundary","valueP95Absolute":n(band_magnitude(f64::from(e)))}],"shape":{"constants":count,"variables":count}}));
        }
    }
    // Raw binary float32 edge values, decimal boundary neighborhoods and nonfinite bounds.
    let special = [
        0.,
        -0.,
        f64::from_bits(1),
        f64::MIN_POSITIVE,
        FLOAT32_MIN_NORMAL,
        FLOAT32_MAX,
        f64::MAX,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NAN,
        -1.,
    ];
    for x in special {
        requests.push(json!({"op":"ceiling","m":n(x)}));
        requests.push(json!({"op":"magnitude","e":n(x)}));
        requests.push(json!({"op":"sources","sources":[{"hopperId":"synthetic","valueP95Absolute":n(x)}],"shape":{"constants":10,"variables":7}}));
        requests.push(json!({"op":"bounds","band":{"start":0,"end":1,"count":1,"exponent":0,"min":n(-x),"max":n(x)}}));
    }
    for _ in 0..2048 {
        let raw = rng.next_u32();
        let f = f32::from_bits(raw);
        let x = f64::from(f);
        for m in [
            x,
            f64::from_bits(x.to_bits().wrapping_sub(1)),
            f64::from_bits(x.to_bits().wrapping_add(1)),
        ] {
            requests.push(json!({"op":"bounds","band":{"start":0,"end":1,"count":1,"exponent":0,"min":n(-m),"max":n(m)}}));
        }
    }
    // Exact f32 midpoints and adjacent f64 values exercise ties-to-even,
    // normal/subnormal transitions, and overflow before Felt saturation.
    let mut centers = vec![
        (f64::from(f32::MIN_POSITIVE) + f64::from(f32::from_bits(0x007fffff))) / 2.,
        FLOAT32_MAX + 2f64.powi(103),
    ];
    for _ in 0..256 {
        let word = 0x00800000 + rng.uniform_int(0x7e7ffffe).unwrap();
        centers.push((f64::from(f32::from_bits(word)) + f64::from(f32::from_bits(word + 1))) / 2.);
    }
    for x in centers {
        for m in [
            f64::from_bits(x.to_bits() - 1),
            x,
            f64::from_bits(x.to_bits() + 1),
        ] {
            requests.push(json!({"op":"bounds","band":{"start":0,"end":1,"count":1,"exponent":0,"min":n(-m),"max":n(m)}}));
        }
    }
    for e in [-37.5, -1.5, 0.5, 1.5, 38.9, 39.1] {
        requests.push(json!({"op":"magnitude","e":n(e)}));
    }
    for e in -45..=38 {
        let x = format!("1e{e}").parse::<f64>().unwrap();
        for m in [
            f64::from_bits(x.to_bits() - 1),
            x,
            f64::from_bits(x.to_bits() + 1),
        ] {
            requests.push(json!({"op":"sources","sources":[{"hopperId":"synthetic-adjacent-decimal","valueP95Absolute":n(m)}],"shape":{"constants":10,"variables":7}}));
        }
    }
    let ss = json!([{"hopperId":"synthetic","valueP95Absolute":37}]);
    for count in [
        0.,
        -0.,
        -1.,
        0.5,
        1.5,
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
    ] {
        requests.push(json!({"op":"allocate","count":n(count),"weights":[1,2,3]}));
        for field in ["constants", "variables"] {
            let mut s = json!({"constants":10,"variables":7});
            s[field] = n(count);
            requests.push(json!({"op":"sources","sources":ss,"shape":s}));
        }
    }
    for count in [1, 2, 3, 7, 10, 100] {
        for weights in [
            json!([]),
            json!([0, 0, 0]),
            json!([-1, 2, 3]),
            json!([0.5, 0.5, 1]),
            json!([n(f64::NAN), 1]),
            json!([n(f64::INFINITY), 1]),
            json!([1e308, 1e308]),
        ] {
            requests.push(json!({"op":"allocate","count":count,"weights":weights}));
        }
    }
    for sources in [
        json!([]),
        json!([{"hopperId":"","valueP95Absolute":1}]),
        json!([{"hopperId":12,"valueP95Absolute":1}]),
        json!([{"hopperId":"x","valueP95Absolute":"1"}]),
        json!([{"hopperId":"x","valueP95Absolute":1},{"hopperId":"x","valueP95Absolute":2}]),
    ] {
        requests
            .push(json!({"op":"sources","sources":sources,"shape":{"constants":2,"variables":2}}));
    }
    for profile in [
        json!(null),
        json!(false),
        json!([]),
        json!({}),
        json!({"version":"multi-scale-v1","sources":null}),
        json!({"version":"multi-scale-v1","sources":[]}),
        json!({"version":"multi-scale-v1","sources":[{"hopperId":1,"valueP95Absolute":1}]}),
    ] {
        requests
            .push(json!({"op":"assert","profile":profile,"shape":{"constants":2,"variables":2}}));
    }
    for sources in [
        json!([{"hopperId":"x"}]),
        json!([{"hopperId":"x","valueP95Absolute":null}]),
        json!([{"hopperId":"x","valueP95Absolute":"1"}]),
        json!([{"hopperId":"x","valueP95Absolute":-1}]),
        json!([{"hopperId":"x","valueP95Absolute":1e39}]),
        json!([{"hopperId":"","valueP95Absolute":1},{"hopperId":1,"valueP95Absolute":1}]),
        json!([{"hopperId":"x","valueP95Absolute":1},{"hopperId":"x","valueP95Absolute":1},{"hopperId":1,"valueP95Absolute":1}]),
    ] {
        requests.push(json!({"op":"assert","profile":{"version":"multi-scale-v1","sources":sources},"shape":{"constants":2,"variables":2}}));
    }
    // Mutate every non-input statistic and non-Practice region. Results must not move.
    for i in 0..256 {
        let mut hopper = json!({"id":"synthetic-practice","practiceProfile":{"profileVersion":1,"scope":"practice","scale":{"valueP95Absolute":37}}});
        let original =
            json!({"op":"build","hoppers":[hopper.clone()],"shape":{"constants":10,"variables":7}});
        hopper["championship"] = json!({"valueP95Absolute":i*999999,"values":[1e38,-1e38]});
        hopper["exhibition"] = json!({"scale":{"valueP95Absolute":1e38},"values":[i]});
        hopper["practiceProfile"]["value"] = json!({"p95Absolute":1e30,"max":i});
        hopper["practiceProfile"]["scale"]["suggestedSeedUpper"] = json!(i * 9000);
        hopper["practiceProfile"]["scale"]["changeP95Absolute"] = json!(1e38);
        hopper["practiceProfile"]["scale"]["magnitudeExponent"] = json!(39);
        hopper["practiceProfile"]["groups"] = json!([{"scale":{"valueP95Absolute":1e38}}]);
        let mutated =
            json!({"op":"build","hoppers":[hopper],"shape":{"constants":10,"variables":7}});
        assert_eq!(execute(&original), execute(&mutated));
        requests.push(original);
        requests.push(mutated);
    }
    for scope in [
        json!("championship"),
        json!("exhibition"),
        json!(null),
        json!("practice"),
    ] {
        for version in [json!(0), json!(1), json!(2), json!("1")] {
            requests.push(json!({"op":"build","hoppers":[{"id":"synthetic","practiceProfile":{"profileVersion":version,"scope":scope,"scale":{"valueP95Absolute":37}}}],"shape":{"constants":10,"variables":7}}));
        }
    }
    for hoppers in [
        json!([]),
        json!([{"id":"old","name":"","practiceProfile":null}]),
        json!([{"id":"a"},{"id":"b","name":"B","practiceProfile":null}]),
    ] {
        requests
            .push(json!({"op":"build","hoppers":hoppers,"shape":{"constants":2,"variables":2}}));
    }
    let bs = json!([{"start":0,"end":2,"count":2,"exponent":0,"min":-1,"max":1},{"start":2,"end":4,"count":2,"exponent":1,"min":-10,"max":10}]);
    for x in [
        -1.,
        -0.,
        0.,
        0.5,
        1.,
        2.,
        3.999999999,
        4.,
        f64::NAN,
        f64::INFINITY,
    ] {
        requests.push(json!({"op":"at","bands":bs,"offset":n(x)}));
    }
    for count in [0., 3., 4., 4.5, f64::NAN] {
        requests.push(json!({"op":"index","bands":bs,"count":n(count)}));
    }
    requests.push(json!({"op":"index","bands":[{"start":0.5,"end":2,"count":1.5,"exponent":0,"min":-1,"max":1}],"count":2}));
    requests.push(json!({"op":"index","bands":[],"count":0}));
    let reference = oracle(&requests);
    let expected = reference["results"].as_array().unwrap();
    assert_eq!(requests.len(), expected.len());
    let mut errors = 0;
    for (i, (request, want)) in requests.iter().zip(expected).enumerate() {
        let got = execute(request);
        assert_eq!(&got, want, "Live case {i}: {request}");
        if got["ok"] == false {
            errors += 1;
        }
    }
    println!(
        "Exact JS/Rust initialization parity: {} cases, {} matching errors; transcript SHA-256 {}",
        requests.len(),
        errors,
        reference["resultSha256"].as_str().unwrap()
    );
}
