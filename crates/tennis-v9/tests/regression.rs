use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{fs, time::Instant};
use tournamentai_gen0_v2::player_from_value;
use tournamentai_tennis_v9::*;
#[path = "../../micro-bench/src/allocation.rs"]
#[allow(dead_code)]
mod allocation;

fn ordinary() -> ([Racket; 2], Shape, Vec<Hopper>) {
    let f: Value = serde_json::from_str(include_str!(
        "../../../tests/reference-fixtures/micro-v2-1-cycle.json"
    ))
    .unwrap();
    let shape = Shape {
        code_lines: 8,
        constants: 4,
        variables: 4,
    };
    let rackets = [0, 1].map(|i| {
        player_from_value(&f["initialPlayers"][i]["player"], shape)
            .unwrap()
            .racket
    });
    let hoppers = vec![serde_json::from_value(f["input"]["practice"].clone()).unwrap()];
    (rackets, shape, hoppers)
}
fn intended() -> ([Racket; 2], Shape, Vec<Hopper>) {
    let (_, _, hoppers) = ordinary();
    let shape = Shape {
        code_lines: 1000,
        constants: 100,
        variables: 100,
    };
    let profile = tournamentai_initialization_v1::profile_from_sources(
        &[tournamentai_initialization_v1::InitializationSource {
            hopper_id: hoppers[0].id.clone(),
            value_p95_absolute: 10.,
        }],
        tournamentai_initialization_v1::Shape {
            constants: 100.,
            variables: 100.,
        },
    )
    .unwrap();
    let birth = tournamentai_gen0_v2::BirthSpec {
        constant_min: -profile.working_ceiling,
        constant_max: profile.working_ceiling,
        variable_min: -profile.working_ceiling,
        variable_max: profile.working_ceiling,
        diversity_passes: 7.,
        initialization: profile,
    };
    let rackets = [0, 1].map(|i| {
        tournamentai_gen0_v2::create_initial_player(
            shape,
            &birth,
            "0123456789abcdef0123456789abcdef",
            f64::from(i),
        )
        .unwrap()
        .racket
    });
    (rackets, shape, hoppers)
}
#[test]
fn ordinary_matches_and_committed_variables_equal_historical_v8() {
    for (initial, shape, h) in [ordinary(), intended()] {
        for seed in [
            "0123456789abcdef0123456789abcdef",
            "916943b52070ceba14f9f84fb4a821d7",
        ] {
            let mut old = initial.clone();
            let mut new = old.clone();
            for i in 0..12 {
                let id = format!("ordinary-{i}");
                let a = tournamentai_tennis_v8::play_match(
                    &mut old,
                    shape,
                    &h,
                    Stage::Practice,
                    seed,
                    &id,
                )
                .unwrap();
                let b = play_match(&mut new, shape, &h, Stage::Practice, seed, &id).unwrap();
                assert_eq!(a, b);
                assert_eq!(old, new);
            }
        }
    }
}
#[test]
fn natural_exact_hit_can_exceed_the_historical_cap() {
    let (mut r, shape, _) = ordinary();
    let mut values = vec![0.; 100];
    values[99] = 100001.;
    let mut n = 0;
    let result = play_point_with(&mut r, shape, &values, Side::Zero, &mut |_, _, _, _, v| {
        n += 1;
        Ok(Shot {
            shot: f64::from(n),
            variables: v.to_vec(),
        })
    })
    .unwrap();
    assert_eq!(result.shots, 100001);
    assert_eq!(result.reason, PointReason::Winner);
    assert_eq!(result.winner, Side::Zero);
}
#[test]
fn exact_hit_return_error_and_invalid_shot_commit_rules() {
    let (mut r, shape, _) = ordinary();
    let mut values = vec![0.; 100];
    values[99] = 80.;
    let mut calls = 0;
    let result = play_point_with(&mut r, shape, &values, Side::Zero, &mut |_, _, _, p, v| {
        calls += 1;
        assert_eq!(p, if calls == 1 { 0. } else { 50. });
        Ok(Shot {
            variables: vec![calls as f64; v.len()],
            shot: 50.,
        })
    })
    .unwrap();
    assert_eq!(result.reason, PointReason::ReturnError);
    assert_eq!(result.winner, Side::Zero);
    assert_eq!(r[1].variables, vec![2.; 4]);
    let before = r.clone();
    let result = play_point_with(&mut r, shape, &values, Side::One, &mut |_, _, _, _, v| {
        Ok(Shot {
            variables: vec![f64::NAN; v.len()],
            shot: 80.,
        })
    })
    .unwrap();
    assert_eq!(result.reason, PointReason::RuntimeError);
    assert_eq!(r, before);
    let result = play_point_with(&mut r, shape, &values, Side::Zero, &mut |_, _, _, _, v| {
        Ok(Shot {
            variables: v.to_vec(),
            shot: 80.,
        })
    })
    .unwrap();
    assert_eq!(result.reason, PointReason::Ace);
}

/// Private reconstructed research inputs stay outside Git. No League is started.
#[test]
#[ignore = "extended private rally: set TAI_RALLY_FIXTURE to failing-point-start.json"]
fn reconstructed_160751_shot_rally_and_bounded_memory() {
    let path = std::env::var("TAI_RALLY_FIXTURE")
        .expect("Set TAI_RALLY_FIXTURE to the reconstructed point JSON");
    let p: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    assert_eq!(p["match"], "practice-main/51548/round/1/bucket/1-2/pair/0");
    assert_eq!(p["pointIndex"], 125);
    let shape = Shape {
        code_lines: 1000,
        constants: 100,
        variables: 100,
    };
    let initial = [0, 1].map(|k| player_from_value(&p["players"][k], shape).unwrap().racket);
    let values: Vec<f64> = serde_json::from_value(p["selection"]["values"].clone()).unwrap();
    let mut old = initial.clone();
    assert_eq!(
        tournamentai_tennis_v8::play_point(&mut old, shape, &values, Side::Zero)
            .unwrap_err()
            .to_string(),
        "Rally correctness tripwire reached; tournament aborted."
    );
    let mut current = initial.clone();
    let mut scratch = FeltScratch::default();
    let mut n = 0u64;
    let mut hash = Sha256::new();
    let mut at_limit = [0u8; 32];
    let mut samples = [allocation::Snapshot::default(); 3];
    let result = play_point_with(
        &mut current,
        shape,
        &values,
        Side::Zero,
        &mut |r, s, b, p, v| {
            n += 1;
            if let Some(i) = [1000, 100000, 160751].iter().position(|x| *x == n) {
                samples[i] = allocation::snapshot();
            }
            let out = tournamentai_felt_v1::execute_felt_shot_reusing(r, s, b, p, v, &mut scratch)
                .unwrap();
            hash.update([((n - 1) % 2) as u8]);
            hash.update((p as f32).to_bits().to_le_bytes());
            hash.update((out.shot as f32).to_bits().to_le_bytes());
            for x in &out.variables {
                hash.update((*x as f32).to_bits().to_le_bytes());
            }
            if n == 100000 {
                assert_eq!(out.shot, 50.134727478027344);
                at_limit.copy_from_slice(&hash.clone().finalize());
            }
            Ok(out)
        },
    )
    .unwrap();
    assert_eq!(result.shots, 160751);
    assert_eq!(result.reason, PointReason::ReturnError);
    assert_eq!(result.winner, Side::One);
    assert_eq!(
        at_limit
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>(),
        "251a6864f6aeaa32f634bc0691202d9bccb9ae7bcaf1f384356576147323e6c9"
    );
    assert_eq!(
        format!("{:x}", hash.finalize()),
        "1bba069a192fa03b6b394038d1cd33ac015a51ef3070830f93a9cc296caa454d"
    );
    let mut plain = initial;
    assert_eq!(
        play_point(&mut plain, shape, &values, Side::Zero).unwrap(),
        result
    );
    assert_eq!(plain, current);
    if cfg!(feature = "alloc-count") {
        assert_eq!(samples[0].live, samples[1].live);
        assert_eq!(samples[1].live, samples[2].live);
        assert_eq!(samples[1].peak, samples[2].peak);
        println!(
            "live heap bytes at shots 1000/100000/160751: {:?}",
            samples.map(|s| s.live)
        );
        println!("peak heap bytes: {:?}", samples.map(|s| s.peak));
    }
}

#[test]
#[ignore = "release-only paired timing; no allocation instrumentation"]
#[allow(clippy::assertions_on_constants)]
fn ordinary_match_performance() {
    assert!(!cfg!(debug_assertions));
    assert!(!cfg!(feature = "alloc-count"));
    for (initial, shape, h) in [ordinary(), intended()] {
        let seed = "0123456789abcdef0123456789abcdef";
        let mut old_times = Vec::new();
        let mut new_times = Vec::new();
        for round in 0..16 {
            let new_first = round % 2 == 0;
            for new in [new_first, !new_first] {
                let start = Instant::now();
                let mut rackets = initial.clone();
                let mut shots = 0;
                for i in 0..if shape.code_lines == 8 { 400 } else { 100 } {
                    let id = format!("bench-{i}");
                    let result = if new {
                        play_match(&mut rackets, shape, &h, Stage::Practice, seed, &id)
                    } else {
                        tournamentai_tennis_v8::play_match(
                            &mut rackets,
                            shape,
                            &h,
                            Stage::Practice,
                            seed,
                            &id,
                        )
                    }
                    .unwrap();
                    shots += result.result.stats.total_shots;
                }
                std::hint::black_box((rackets, shots));
                if round >= 2 {
                    if new {
                        new_times.push(start.elapsed().as_secs_f64());
                    } else {
                        old_times.push(start.elapsed().as_secs_f64());
                    }
                }
            }
        }
        old_times.sort_by(f64::total_cmp);
        new_times.sort_by(f64::total_cmp);
        println!(
            "ordinary match timing ({} lines): v8={old_times:?} v9={new_times:?}; median ratio={}",
            shape.code_lines,
            new_times[new_times.len() / 2] / old_times[old_times.len() / 2]
        );
    }
}
