// Legacy bulk dataset transport is a controlled verification fixture only.
#![cfg(feature = "verification-fixtures")]
#![cfg(windows)]
use serde_json::{json, Value};
use std::{
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};
use tournamentai_micro_league_v2::{canonical, MicroEngine, ScientificVersion};
use tournamentai_science_host::{
    digest,
    manager::{self, BatchSpec, JobSpec},
    nonce, package,
    protocol::{Offer, Request},
    transport,
    windows::Endpoint,
};
fn root() -> PathBuf {
    std::env::temp_dir().join(format!(
        "TournamentAI-phase3-native-{}",
        &nonce().unwrap()[..24]
    ))
}
fn rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}
struct Server {
    child: Child,
    ep: Endpoint,
    instance: String,
}
impl Server {
    async fn new(root: PathBuf, fault: Option<&str>) -> Self {
        let namespace = format!("desktop-test-phase3-{}", &nonce().unwrap()[..24]);
        let mut command = Command::new(env!("CARGO_BIN_EXE_tournamentai-science-host"));
        command
            .args(["--serve", "--test-instance", &namespace, "--workspace"])
            .arg(&root)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(0x08000000);
        if let Some(fault) = fault {
            command.args(["--durability-fault", fault]);
        }
        let mut child = command.spawn().unwrap();
        let ep = Endpoint::test_instance(&namespace).unwrap();
        let started = Instant::now();
        let status = loop {
            assert!(
                child.try_wait().unwrap().is_none(),
                "runtime startup failed for {}",
                root.display()
            );
            if let Ok(reply) = transport::request(&ep, &Request::Status).await {
                break reply["status"].clone();
            }
            assert!(started.elapsed() < Duration::from_secs(10));
            tokio::time::sleep(Duration::from_millis(25)).await;
        };
        Self {
            child,
            ep,
            instance: status["instance"].as_str().unwrap().into(),
        }
    }
    async fn req(&self, request: Request) -> Value {
        transport::request(&self.ep, &request).await.unwrap()
    }
    async fn read(&self, request: Request) -> Value {
        let mut tries = 0;
        let reply = loop {
            let reply = transport::request_timeout(&self.ep, &request, Duration::from_secs(60))
                .await
                .unwrap();
            if reply["error"] == "transfer_busy" && tries < 40 {
                tries += 1;
                tokio::time::sleep(Duration::from_millis(25)).await;
                continue;
            }
            assert_eq!(reply["ok"], true, "{reply}");
            break reply;
        };
        let offer: Offer = serde_json::from_value(reply["download"].clone()).unwrap();
        serde_json::from_slice(&transport::download(&offer).await.unwrap()).unwrap()
    }
    async fn history(&self) -> Value {
        self.read(Request::ArchiveList {
            after: 0,
            through: None,
            limit: 100,
        })
        .await
    }
    async fn completed(&self, attempt: &str) -> Value {
        let started = Instant::now();
        loop {
            let value = self
                .read(Request::ArchiveAttempt {
                    attempt: attempt.into(),
                })
                .await;
            if value["state"] == "completed" {
                return value;
            }
            assert!(
                !matches!(
                    value["state"].as_str(),
                    Some("failed" | "stopped" | "interrupted")
                ),
                "{value}"
            );
            assert!(started.elapsed() < Duration::from_secs(30), "{value}");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
    fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
    #[cfg(feature = "durability-test")]
    async fn crash_exit(&mut self) {
        let started = Instant::now();
        while self.child.try_wait().unwrap().is_none() {
            assert!(started.elapsed() < Duration::from_secs(15));
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        self.kill();
    }
}
fn synthetic(cycles: u64) -> (BatchSpec, Vec<u8>, Value) {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/reference-fixtures/micro-v2-1-cycle.json"
    ))
    .unwrap();
    let input = fixture["input"].clone();
    let seed = input["config"]["seed"].as_str().unwrap().to_string();
    let spec = BatchSpec {
        batch: "durable-batch".into(),
        jobs: vec![JobSpec {
            id: "durable-job".into(),
            seed: seed.clone(),
            cycles,
        }],
    };
    (spec, package::encode(input.clone()), input)
}
#[cfg(feature = "durability-test")]
#[test]
fn recovered_paused_work_can_be_canceled_without_starting_the_scientific_engine() {
    rt().block_on(async{
        let path=root();let mut server=Server::new(path.clone(),Some("abort:after_acceptance_commit")).await;
        let (spec,package,_)=synthetic(3);let _=submit(&server,&spec,&package).await;
        server.crash_exit().await;drop(server);
        let mut server=Server::new(path.clone(),None).await;
        let history=server.history().await;let attempt=history["attempts"][0]["attemptId"].as_str().unwrap().to_string();
        assert_eq!(history["attempts"][0]["state"],"paused");
        let canceled=if let Some(cli)=std::env::var_os("TOURNAMENTAI_PHASE3_TEST_CLI"){
            let namespace=server.ep.pipe_name().rsplit(".Test.").next().unwrap();
            let response=Command::new(cli).args(["cancel-paused","--instance",namespace,"--workspace"]).arg(&path).args(["--attempt",&attempt]).creation_flags(0x08000000).output().unwrap();
            assert!(response.status.success(),"{}",String::from_utf8_lossy(&response.stderr));
            println!("PHASE3 actual CLI canceled recovered paused work without launching computation");
            serde_json::from_slice::<Value>(&response.stdout).unwrap()["execution"].clone()
        }else{server.read(Request::ArchiveCancelPaused{attempt:attempt.clone()}).await};
        assert_eq!(canceled["state"],"stopped");
        assert_eq!(server.read(Request::ArchiveCancelPaused{attempt:attempt.clone()}).await,canceled);
        assert_eq!(server.req(Request::ManagerStatus).await["manager"]["jobs"],json!([]));
        assert!(server.read(Request::ArchiveAttempt{attempt:attempt.clone()}).await["championId"].is_null());
        server.kill();drop(server);let server=Server::new(path,None).await;
        assert_eq!(server.history().await["attempts"][0]["state"],"stopped");
        println!("PHASE3 paused cancellation persisted across restart without CPU scheduling, lost research or duplicate attempts");
    });
}
async fn submit(server: &Server, spec: &BatchSpec, package: &[u8]) -> std::io::Result<Value> {
    let body = manager::encode(spec, package);
    let offer = server
        .req(Request::ApplicationBatchPrepare {
            instance: server.instance.clone(),
            batch: spec.batch.clone(),
            workers: 1,
            length: body.len(),
            sha256: digest(&body),
        })
        .await;
    if offer["submitted"] == true {
        return Ok(offer);
    }
    assert_eq!(offer["ok"], true, "{offer}");
    let offer: Offer = serde_json::from_value(offer["upload"].clone()).unwrap();
    transport::upload(&offer, &body).await
}
fn pair() -> (Vec<u8>, Value) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/step28-vectors.json");
    let vectors: Vec<Value> = serde_json::from_slice(
        &std::fs::read(path).expect("Prepare the existing public Step 28 vectors"),
    )
    .unwrap();
    let v = &vectors[0];
    let mut config = v["config"].clone();
    config["cycles"] = json!(3);
    let bytes = tournamentai_science_host::local_input::encode(
        v["snapshotId"].as_str().unwrap(),
        &config,
        v["manifest"].as_str().unwrap().as_bytes(),
        v["practice"].as_str().unwrap().as_bytes(),
        v["championship"].as_str().unwrap().as_bytes(),
    )
    .unwrap();
    (bytes, config)
}

#[test]
fn fully_offline_import_complete_champion_release_restart_and_durable_duplicate() {
    rt().block_on(async{
    let path=root();let mut server=Server::new(path.clone(),None).await;let (body,config)=pair();
    let offer=server.req(Request::ArchiveImportPrepare{request:"offline-import".into(),length:body.len(),sha256:digest(&body)}).await;
    let imported=transport::upload(&serde_json::from_value(offer["upload"].clone()).unwrap(),&body).await.unwrap();assert_eq!(imported["ok"],true,"{imported}");
    let version=imported["import"]["datasetVersionId"].as_str().unwrap().to_string();let request=nonce().unwrap()[..32].to_string();
    let submit_request=||Request::ArchiveSubmitDataset{request:request.clone(),dataset_version:version.clone(),seeds:vec![config["seed"].as_str().unwrap().into()],config:config.clone(),workers:1};
    let accepted=server.read(submit_request()).await;let attempt=accepted["attemptIds"][0].as_str().unwrap().to_string();
    let done=server.completed(&attempt).await;let result=server.read(Request::ArchiveResult{attempt:attempt.clone()}).await;
    let mut direct=MicroEngine::new_versioned(package::admit_job(&body).unwrap().input,ScientificVersion::V8).unwrap();for _ in 0..3{direct.cycle().unwrap();}
    assert_eq!(canonical(&result),canonical(&direct.finish(0.).unwrap().to_value()));
    let champion=server.read(Request::ArchiveChampion{champion:done["championId"].as_str().unwrap().into()}).await;assert_eq!(champion["player"],result["champion"]);
    assert_eq!(server.req(Request::JobRelease{instance:server.instance.clone(),job:done["legacyJob"].as_str().unwrap().into()}).await["ok"],true);
    assert_eq!(server.req(Request::ManagerStatus).await["manager"]["jobs"],json!([]));
    assert_eq!(server.read(Request::ArchiveResult{attempt:attempt.clone()}).await,result);server.kill();drop(server);
    let server=Server::new(path,None).await;let replay=server.read(submit_request()).await;assert_eq!(replay,accepted);
    assert_eq!(server.history().await["attempts"].as_array().unwrap().len(),1);
    assert_eq!(server.read(Request::ArchiveResult{attempt:attempt.clone()}).await,result);
    let (one,two)=tokio::join!(server.history(),server.history());assert_eq!(one,two);
    let conflict=server.read(Request::ArchiveOperation{request:format!("batch:exp-{request}")}).await;assert_eq!(conflict["outcome"],accepted);
    let verified=server.read(Request::ArchiveVerify).await;assert_eq!(verified["complete"],true);
    println!("PHASE3 offline pair import, exact scientific parity, full Champion, unload, restart, durable duplicate, concurrent archive reads passed");
});
}

#[test]
fn killed_active_runtime_is_interrupted_and_explicit_retry_creates_new_attempt() {
    rt().block_on(async{
    let path=root();let mut server=Server::new(path.clone(),None).await;let (spec,body,_)=synthetic(100000);
    assert_eq!(submit(&server,&spec,&body).await.unwrap()["ok"],true);
    let attempt=server.history().await["attempts"][0]["attemptId"].as_str().unwrap().to_string();
    let started=Instant::now();loop{if server.read(Request::ArchiveAttempt{attempt:attempt.clone()}).await["state"]=="running"{break;}assert!(started.elapsed()<Duration::from_secs(10));tokio::time::sleep(Duration::from_millis(10)).await;}
    server.kill();drop(server);let server=Server::new(path,None).await;
    assert_eq!(server.read(Request::ArchiveAttempt{attempt:attempt.clone()}).await["state"],"interrupted");
    tokio::time::sleep(Duration::from_millis(100)).await;assert_eq!(server.req(Request::ManagerStatus).await["manager"]["jobs"],json!([]));
    let recovered=server.read(Request::ArchiveRun{request:"explicit-retry".into(),attempt:attempt.clone(),retry:true}).await;
    assert_ne!(recovered["attemptId"],attempt);assert_eq!(server.read(Request::ArchiveAttempt{attempt:recovered["attemptId"].as_str().unwrap().into()}).await["setup"],server.read(Request::ArchiveAttempt{attempt:attempt.clone()}).await["setup"]);
    server.req(Request::BatchCancel{instance:server.instance.clone(),batch:recovered["batch"].as_str().unwrap().into()}).await;
    let started=Instant::now();loop{let value=server.read(Request::ArchiveAttempt{attempt:recovered["attemptId"].as_str().unwrap().into()}).await;if value["state"]=="stopped"{break;}assert!(started.elapsed()<Duration::from_secs(15));tokio::time::sleep(Duration::from_millis(20)).await;}
    assert_eq!(server.read(Request::ArchiveAttempt{attempt}).await["state"],"interrupted");
    println!("PHASE3 actual process termination, honest interruption, explicit new attempt, exact setup preservation and durable stop passed");
});
}

#[cfg(feature = "durability-test")]
#[test]
fn process_crashes_at_durability_boundaries_never_invent_acceptance_or_completion() {
    rt().block_on(async {
        for point in [
            "before_artifact_publish",
            "before_acceptance_commit",
            "after_acceptance_commit",
            "before_result_publish",
            "before_completion_commit",
            "after_completion_commit",
        ] {
            let path = root();
            let mut server = Server::new(path.clone(), Some(&format!("abort:{point}"))).await;
            let (spec, body, _) = synthetic(3);
            let _ack = submit(&server, &spec, &body).await;
            server.crash_exit().await;
            drop(server);
            let server = Server::new(path, None).await;
            let history = server.history().await;
            let attempts = history["attempts"].as_array().unwrap();
            match point {
                "before_artifact_publish" | "before_acceptance_commit" => {
                    assert!(attempts.is_empty(), "{point}: {history}")
                }
                "after_acceptance_commit" => {
                    assert_eq!(attempts[0]["state"], "paused");
                    let original = attempts[0]["attemptId"].as_str().unwrap().to_string();
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    assert_eq!(
                        server.req(Request::ManagerStatus).await["manager"]["active"],
                        0
                    );
                    let begun = server
                        .read(Request::ArchiveRun {
                            request: "start-paused".into(),
                            attempt: original.clone(),
                            retry: false,
                        })
                        .await;
                    assert_eq!(begun["attemptId"], original);
                    server.completed(&original).await;
                }
                "after_completion_commit" => {
                    assert_eq!(attempts[0]["state"], "completed");
                    let id = attempts[0]["attemptId"].as_str().unwrap();
                    assert_eq!(
                        server
                            .read(Request::ArchiveResult { attempt: id.into() })
                            .await["completed"],
                        3
                    );
                }
                _ => {
                    assert_eq!(attempts[0]["state"], "interrupted");
                    assert!(attempts[0]["championId"].is_null());
                }
            }
            println!("PHASE3 process crash boundary recovered honestly: {point}");
        }
    });
}
