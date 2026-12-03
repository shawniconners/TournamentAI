#![cfg(windows)]
// Legacy synthetic bulk-admission fixtures. The normal v2 product workflow is
// verified by tools/phase8b/workflow.mjs without a local-import endpoint.
#![cfg(feature="verification-fixtures")]
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
    time::{Duration, Instant},
};
use tournamentai_application_api::{
    runtime::{development_host, Mode},
    Application, Identity, Submission,
};
use tournamentai_science_desktop_client::{Preset, Start};
use tournamentai_science_host::{
    digest, nonce, package, protocol::Request, transport, windows::Endpoint,
};

struct Fixture {
    namespace: String,
    app: Application,
}
impl Fixture {
    fn new() -> Self {
        let namespace = format!("desktop-test-phase2-{}", &nonce().unwrap()[..24]);
        Self {
            app: Application::new(&namespace).unwrap(),
            namespace,
        }
    }
    async fn raw(&self, request: Request) -> Value {
        transport::request(&Endpoint::test_instance(&self.namespace).unwrap(), &request)
            .await
            .unwrap()
    }
    fn cli(&self, args: &[&str]) -> std::process::Output {
        Command::new(env!("CARGO_BIN_EXE_tournamentai-science-cli"))
            .args(args)
            .args(["--instance", &self.namespace])
            .output()
            .unwrap()
    }
    fn json_cli(&self, args: &[&str]) -> Value {
        let out = self.cli(args);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(out.stderr.is_empty(), "CLI diagnostics on successful read");
        serde_json::from_slice(&out.stdout).unwrap()
    }
    async fn terminal(&self) -> Value {
        let started = Instant::now();
        loop {
            let v = self.app.experiments().await.unwrap().unwrap();
            consistent(&v);
            if v["jobs"].as_array().unwrap().iter().all(|j| {
                matches!(
                    j["state"].as_str(),
                    Some("completed" | "stopped" | "failed")
                )
            }) {
                return v;
            }
            assert!(started.elapsed() < Duration::from_secs(60));
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let namespace = self.namespace.clone();
        std::thread::spawn(move || {
            rt().block_on(async {
                let _ = transport::request(
                    &Endpoint::test_instance(&namespace).unwrap(),
                    &Request::Shutdown,
                )
                .await;
            })
        })
        .join()
        .unwrap();
    }
}
fn rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}
fn submission(id: &str, cycles: u64, workers: usize) -> Submission {
    Submission {
        request_id: id.into(),
        seeds: vec!["0".repeat(32), "1".repeat(32)],
        cycles,
        workers,
    }
}
fn consistent(v: &Value) {
    assert_eq!(v["consistent"], true);
    let jobs = v["jobs"].as_array().unwrap();
    assert_eq!(
        v["manager"]["jobs"],
        json!(jobs.iter().map(|j| &j["job"]).collect::<Vec<_>>())
    );
    assert_eq!(
        v["manager"]["queued"],
        jobs.iter().filter(|j| j["state"] == "queued").count()
    );
    assert_eq!(
        v["manager"]["active"],
        jobs.iter()
            .filter(|j| matches!(j["state"].as_str(), Some("running" | "stop_requested")))
            .count()
    );
    for batch in v["batches"].as_array().unwrap() {
        assert_eq!(
            batch["retainedJobs"],
            jobs.iter().filter(|j| j["batch"] == batch["batch"]).count()
        );
    }
}
fn request_file(value: &Value) -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/phase2-native");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{}.json", &nonce().unwrap()[..20]));
    std::fs::write(&path, serde_json::to_vec(value).unwrap()).unwrap();
    path
}

#[test]
fn simultaneous_clients_exact_parity_duplicate_conflict_and_release_tombstones() {
    rt().block_on(async {
        let f=Fixture::new();let exe=development_host(Mode::Release).unwrap();
        assert!(f.app.status().await.unwrap().is_none());
        f.app.launch(&exe,"release").await.unwrap();
        assert_eq!(f.app.capabilities().await.unwrap().unwrap()["applicationApi"],3);
        let other=Application::new(&f.namespace).unwrap();let id=nonce().unwrap()[..32].to_string();
        let bytes=package::encode(Preset::FrozenThree.input());
        let (one,two)=tokio::join!(f.app.submit_experiment(&exe,"release",submission(&id,3,1),bytes.clone()),
            other.submit_experiment(&exe,"release",submission(&id,3,1),bytes.clone()));
        let batch=one.unwrap();assert_eq!(batch,two.unwrap());
        let inventory=f.terminal().await;assert_eq!(inventory["jobs"].as_array().unwrap().len(),2);
        let instance=inventory["instance"].as_str().unwrap();
        for j in inventory["jobs"].as_array().unwrap() {
            let result=f.app.experiment_result(Identity{instance:instance.into(),job:j["job"].as_str().unwrap().into()}).await.unwrap();
            let mut input=Preset::FrozenThree.input();input["config"]["seed"]=j["config"]["seed"].clone();
            let mut engine=tournamentai_micro_league_v2::MicroEngine::new_versioned(
                Arc::new(tournamentai_micro_league_v2::MicroInput::from_value(input).unwrap()),
                tournamentai_micro_league_v2::ScientificVersion::V8).unwrap();
            for _ in 0..3 {engine.cycle().unwrap();}
            let expected=engine.finish(0.).unwrap().to_value();
            assert_eq!(result["canonicalSha256"],digest(tournamentai_micro_league_v2::canonical(&expected).as_bytes()));
        }
        assert!(other.submit_experiment(&exe,"release",submission(&id,4,1),bytes.clone()).await.unwrap_err().ends_with("request_conflict"));
        let cli=f.json_cli(&["inventory"]);consistent(&cli["inventory"]);
        assert_eq!(cli["inventory"]["jobs"],inventory["jobs"]);
        assert_eq!(cli["inventory"]["manager"],inventory["manager"]);
        for j in inventory["jobs"].as_array().unwrap() {
            f.app.experiment_action(instance.into(),Some(j["job"].as_str().unwrap().into()),None,true).await.unwrap();
        }
        assert_eq!(other.submit_experiment(&exe,"release",submission(&id,3,1),bytes).await.unwrap(),batch);
        assert!(f.app.experiments().await.unwrap().unwrap()["jobs"].as_array().unwrap().is_empty());
        println!("PHASE2 exact canonical parity; identical concurrent requests accepted once; conflicts rejected; tombstones prevent reexecution after release: {batch}");
    });
}

#[test]
fn cli_disconnect_active_cancellation_reconnection_and_atomic_worker_policy() {
    rt().block_on(async {
        let f=Fixture::new();let exe=development_host(Mode::Release).unwrap();
        let request=request_file(&json!({"requestId":&nonce().unwrap()[..32],"seeds":["2".repeat(32),"3".repeat(32)],"cycles":100000,"workers":1}));
        let submitted=f.json_cli(&["submit-preset","--request",request.to_str().unwrap(),"--host",exe.to_str().unwrap()]);
        let batch=submitted["batch"].as_str().unwrap();
        // The CLI process has exited; this independently connected client observes active work.
        let state=f.app.experiments().await.unwrap().unwrap();consistent(&state);
        assert!(state["manager"]["active"].as_u64().unwrap()>0);
        let instance=state["instance"].as_str().unwrap();
        assert_eq!(f.raw(Request::ApplicationBatchPrepare{instance:"0".repeat(64),batch:"invalid".into(),workers:1,length:1,sha256:digest(b"x")}).await["error"],"instance_mismatch");
        assert_eq!(f.raw(Request::ApplicationBatchPrepare{instance:instance.into(),batch:"invalid".into(),workers:0,length:1,sha256:digest(b"x")}).await["error"],"worker_limit");
        if state["manager"]["cpuLimit"].as_u64().unwrap()>=2 {
            let error=f.app.submit_experiment(&exe,"release",submission(&nonce().unwrap()[..32],1,2),package::encode(Preset::FrozenOne.input())).await.unwrap_err();
            assert!(error.contains("worker_conflict"),"{error}");
            let unchanged=f.app.experiments().await.unwrap().unwrap();assert_eq!(unchanged["manager"]["workers"],1);assert_eq!(unchanged["jobs"].as_array().unwrap().len(),2);
        }
        assert!(!f.cli(&["cancel-batch","--instance-id",&"0".repeat(64),"--batch",batch]).status.success());
        f.json_cli(&["cancel-batch","--instance-id",instance,"--batch",batch]);
        let terminal=f.terminal().await;assert!(terminal["jobs"].as_array().unwrap().iter().all(|j|j["state"]=="stopped"));
        let again=Application::new(&f.namespace).unwrap();assert_eq!(again.experiments().await.unwrap().unwrap()["instance"],instance);
        println!("PHASE2 CLI exited with work active; runtime remained responsive; conflict did not change pool; cancellation and independent reconnect passed");
    });
}

#[test]
fn retained_single_result_requires_host_checked_replacement() {
    rt().block_on(async {
        let f=Fixture::new();let exe=development_host(Mode::Release).unwrap();
        let start=Start{request_id:nonce().unwrap()[..32].into(),preset:Preset::FrozenOne,expected:None};
        f.app.start_profile(&exe,start.clone(),"release").await.unwrap();
        let done=loop {let s=f.app.status().await.unwrap().unwrap();if s.state=="completed"{break s;}tokio::time::sleep(Duration::from_millis(10)).await;};
        let body=package::encode(Preset::FrozenOne.input());
        assert_eq!(f.raw(Request::Prepare{job:"other".into(),length:body.len(),sha256:digest(&body)}).await["error"],"replacement_confirmation_required");
        assert_eq!(f.raw(Request::PrepareChecked{instance:done.identity.instance.clone(),expected_job:done.identity.job.clone(),replace_completed:false,job:"other".into(),length:body.len(),sha256:digest(&body)}).await["error"],"replacement_confirmation_required");
        assert_eq!(f.raw(Request::CancelChecked{instance:"0".repeat(64),job:done.identity.job.clone()}).await["error"],"instance_mismatch");
        assert_eq!(f.app.status().await.unwrap().unwrap().identity,done.identity);
        assert_eq!(f.app.start_profile(&exe,start,"release").await.unwrap().identity,done.identity);
        println!("PHASE2 legacy and application requests cannot silently replace a retained single result");
    });
}

#[test]
fn raw_native_admission_rejects_duplicate_seeds_without_partial_mutation() {
    rt().block_on(async {
        let f = Fixture::new();
        f.app
            .launch(&development_host(Mode::Release).unwrap(), "release")
            .await
            .unwrap();
        let before = f.app.experiments().await.unwrap().unwrap();
        let spec = tournamentai_science_host::manager::BatchSpec {
            batch: "raw-duplicate-seeds".into(),
            jobs: (0..2)
                .map(|i| tournamentai_science_host::manager::JobSpec {
                    id: format!("raw-{i}"),
                    seed: "0".repeat(32),
                    cycles: 1,
                })
                .collect(),
        };
        let bytes = tournamentai_science_host::manager::encode(
            &spec,
            &package::encode(Preset::FrozenOne.input()),
        );
        let response = f
            .raw(Request::ApplicationBatchPrepare {
                instance: before["instance"].as_str().unwrap().into(),
                batch: spec.batch,
                workers: 1,
                length: bytes.len(),
                sha256: digest(&bytes),
            })
            .await;
        let offer = serde_json::from_value(response["upload"].clone()).unwrap();
        let ack = transport::upload(&offer, &bytes).await.unwrap();
        assert_eq!(ack["error"], "duplicate_seed");
        let after = f.app.experiments().await.unwrap().unwrap();
        assert_eq!(after["jobs"], json!([]));
        assert_eq!(after["manager"], before["manager"]);
        assert_eq!(after["applicationRequestRecords"], 0);
    });
}

#[test]
#[ignore = "requires TOURNAMENTAI_PHASE2_LEGACY_HOST pointing to the preserved Phase 1 host"]
fn older_host_remains_observable_and_refuses_new_application_work() {
    rt().block_on(async {
        let f = Fixture::new();
        let old = PathBuf::from(
            std::env::var_os("TOURNAMENTAI_PHASE2_LEGACY_HOST")
                .expect("Set preserved legacy host path"),
        );
        f.app.launch(&old, "release").await.unwrap();
        let expected =
            std::env::var("TOURNAMENTAI_LEGACY_HOST_VERSION").unwrap_or_else(|_| "0.6.0".into());
        assert_eq!(
            f.app.status().await.unwrap().unwrap().build.unwrap()["version"],
            expected
        );
        let capabilities = f.app.capabilities().await.unwrap().unwrap();
        if expected == "0.6.0" {
            assert_eq!(capabilities["legacy"], true);
        } else if expected == "0.7.0" {
            assert_eq!(capabilities["applicationApi"], 1);
            assert_eq!(capabilities["durableResults"], false);
        } else {
            assert_eq!(expected, "0.8.0");
            assert_eq!(capabilities["applicationApi"], 2);
            assert_eq!(capabilities["durableResults"], true);
        }
        assert!(f.app.experiments().await.unwrap().unwrap()["jobs"]
            .as_array()
            .unwrap()
            .is_empty());
        assert!(f
            .app
            .submit_experiment(
                &old,
                "release",
                submission(&nonce().unwrap()[..32], 1, 1),
                package::encode(Preset::FrozenOne.input())
            )
            .await
            .is_err());
        assert_eq!(f.app.status().await.unwrap().unwrap().state, "idle");
    });
}
