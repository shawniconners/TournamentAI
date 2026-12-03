#![cfg(windows)]
use serde_json::{json, Value};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tournamentai_micro_league_v2::{canonical, MicroEngine, MicroInput};
use tournamentai_science_desktop_client::{experiments::Submission, Client, Identity};
use tournamentai_science_host::{nonce, package};
fn rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}
fn exe() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/native/release/tournamentai-science-host.exe")
}

fn input() -> Value {
    serde_json::from_str::<Value>(include_str!(
        "../../../tests/reference-fixtures/micro-v2-1-cycle.json"
    ))
    .unwrap()["input"]
        .clone()
}
#[test]
fn native_256_league_inventory_and_last_result_are_accessible() {
    rt().block_on(async {
        let namespace = format!("desktop-test-{}", &nonce().unwrap()[..24]);
        let c = Client::new(&namespace).unwrap();
        let batch = c
            .submit_experiment(
                &exe(),
                "release",
                Submission {
                    request_id: nonce().unwrap()[..32].into(),
                    seeds: (0..256).map(|i| format!("{i:032x}")).collect(),
                    cycles: 1,
                    workers: 1,
                },
                package::encode(input()),
            )
            .await
            .unwrap();
        let start = Instant::now();
        let inventory = loop {
            let s = c.experiments().await.unwrap().unwrap();
            assert_eq!(s["jobs"].as_array().unwrap().len(), 256);
            if s["jobs"]
                .as_array()
                .unwrap()
                .iter()
                .all(|j| j["state"] == "completed")
            {
                break s;
            }
            assert!(start.elapsed() < Duration::from_secs(60));
            tokio::time::sleep(Duration::from_millis(10)).await;
        };
        let instance = inventory["instance"].as_str().unwrap().to_string();
        let result = c
            .experiment_result(Identity {
                instance: instance.clone(),
                job: format!("{batch}-255"),
            })
            .await
            .unwrap();
        assert_eq!(result["config"]["seed"], format!("{:032x}", 255));
        assert_eq!(result["completed"], 1);
        for j in inventory["jobs"].as_array().unwrap() {
            c.experiment_action(
                instance.clone(),
                Some(j["job"].as_str().unwrap().into()),
                None,
                true,
            )
            .await
            .unwrap();
        }
        assert!(c.experiments().await.unwrap().unwrap()["jobs"]
            .as_array()
            .unwrap()
            .is_empty());
        let endpoint =
            tournamentai_science_host::windows::Endpoint::test_instance(&namespace).unwrap();
        tournamentai_science_host::transport::request(
            &endpoint,
            &tournamentai_science_host::protocol::Request::Shutdown,
        )
        .await
        .unwrap();
    });
}

#[test]
fn native_batches_verify_full_results_retries_release_and_seed_validation() {
    rt().block_on(async {
        let c = Client::new(&format!("desktop-test-{}", &nonce().unwrap()[..24])).unwrap();
        assert!(c.experiments().await.unwrap().is_none());
        let id = nonce().unwrap()[..32].to_string();
        let seeds = vec!["0".repeat(32), format!("{:032x}", 1)];
        let submit = || Submission {
            request_id: id.clone(),
            seeds: seeds.clone(),
            cycles: 2,
            workers: 1,
        };
        let batch = c
            .submit_experiment(&exe(), "release", submit(), package::encode(input()))
            .await
            .unwrap();
        c.submit_experiment(&exe(), "release", submit(), package::encode(input()))
            .await
            .unwrap();
        let start = Instant::now();
        let s = loop {
            let s = c.experiments().await.unwrap().unwrap();
            if s["jobs"]
                .as_array()
                .unwrap()
                .iter()
                .all(|j| j["state"] == "completed")
            {
                break s;
            }
            assert!(start.elapsed() < Duration::from_secs(15));
            tokio::time::sleep(Duration::from_millis(10)).await;
        };
        assert_eq!(s["jobs"].as_array().unwrap().len(), 2);
        assert_eq!(s["batches"][0]["batch"], batch);
        assert!(s["batches"][0]["elapsedMs"].as_u64().unwrap() > 0);
        for (i, j) in s["jobs"].as_array().unwrap().iter().enumerate() {
            let identity = Identity {
                instance: s["instance"].as_str().unwrap().into(),
                job: j["job"].as_str().unwrap().into(),
            };
            let result = c.experiment_result(identity.clone()).await.unwrap();
            let mut raw = input();
            raw["config"]["seed"] = json!(seeds[i]);
            raw["config"]["cycles"] = json!(2);
            let mut engine = MicroEngine::new_versioned(
                Arc::new(MicroInput::from_value(raw).unwrap()),
                tournamentai_micro_league_v2::ScientificVersion::V8,
            )
            .unwrap();
            for _ in 0..2 {
                engine.cycle().unwrap();
            }
            let expected = engine.finish(0.).unwrap().to_value();
            assert_eq!(
                canonical(&result["champion"]),
                canonical(&expected["champion"])
            );
            assert_eq!(
                result["championFingerprint"],
                expected["championFingerprint"]
            );
            assert_eq!(
                result["provenanceFingerprint"],
                expected["provenanceFingerprint"]
            );
            assert_eq!(
                result["canonicalSha256"],
                tournamentai_science_host::digest(canonical(&expected).as_bytes())
            );
            c.experiment_action(identity.instance, Some(identity.job), None, true)
                .await
                .unwrap();
        }
        assert_eq!(c.experiments().await.unwrap().unwrap()["jobs"], json!([]));
        let bad = Submission {
            request_id: "a".repeat(32),
            seeds: vec!["0".repeat(32); 2],
            cycles: 1,
            workers: 1,
        };
        assert!(c
            .submit_experiment(&exe(), "release", bad, package::encode(input()))
            .await
            .is_err());
        let state = c.status().await.unwrap().unwrap();
        c.restart_idle(state.identity, false).await.unwrap();
    });
}

#[test]
fn exact_local_snapshot_identity_survives_reconnect_and_setup_retrieval() {
    rt().block_on(async {
        let vectors: Vec<Value> = serde_json::from_slice(
            &std::fs::read(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../science-host/target/step28-vectors.json"
            ))
            .unwrap(),
        )
        .unwrap();
        let v = &vectors[0];
        let body = tournamentai_science_host::local_input::encode(
            v["snapshotId"].as_str().unwrap(),
            &v["config"],
            v["manifest"].as_str().unwrap().as_bytes(),
            v["practice"].as_str().unwrap().as_bytes(),
            v["championship"].as_str().unwrap().as_bytes(),
        )
        .unwrap();
        let namespace = format!("desktop-test-{}", &nonce().unwrap()[..24]);
        let c = Client::new(&namespace).unwrap();
        c.submit_experiment(
            &exe(),
            "release",
            Submission {
                request_id: nonce().unwrap()[..32].into(),
                seeds: vec!["1".repeat(32)],
                cycles: 1,
                workers: 1,
            },
            body,
        )
        .await
        .unwrap();
        let reconnected = Client::new(&namespace).unwrap();
        let s = reconnected.experiments().await.unwrap().unwrap();
        let job = s["jobs"][0]["job"].as_str().unwrap();
        let setup = reconnected
            .experiment_setup(Identity {
                instance: s["instance"].as_str().unwrap().into(),
                job: job.into(),
            })
            .await
            .unwrap();
        assert_eq!(setup["snapshotId"], v["snapshotId"]);
        assert_eq!(setup["config"]["seed"], "1".repeat(32));
        let end = Instant::now();
        while c.experiments_busy().await.unwrap() {
            assert!(end.elapsed() < Duration::from_secs(20));
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        c.experiment_action(
            s["instance"].as_str().unwrap().into(),
            Some(job.into()),
            None,
            true,
        )
        .await
        .unwrap();
        let state = c.status().await.unwrap().unwrap();
        c.restart_idle(state.identity, false).await.unwrap();
    });
}
