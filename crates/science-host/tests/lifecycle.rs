// Legacy bulk dataset transport is a controlled verification fixture only.
#![cfg(feature = "verification-fixtures")]
#![cfg(windows)]
mod support;
use serde_json::{json, Value};
use std::{
    io,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::windows::named_pipe::ClientOptions,
};
use tournamentai_micro_league_v2::{canonical, MicroEngine, MicroInput};
use tournamentai_science_host::{
    digest, nonce, package,
    protocol::{self, BulkHeader, Offer, Request},
    transport,
    windows::{spawn_engine, DetachedChild, Endpoint},
};

struct Server {
    endpoint: Endpoint,
    child: DetachedChild,
}
impl Server {
    async fn new() -> Self {
        let id = nonce().unwrap();
        let endpoint = Endpoint::test_instance(&id).unwrap();
        let child = spawn_engine(
            std::path::Path::new(env!("CARGO_BIN_EXE_tournamentai-science-host")),
            Some(&id),
        )
        .unwrap();
        let s = Self { endpoint, child };
        support::resume(&s.endpoint).await;
        let r = transport::request(&s.endpoint, &Request::Status)
            .await
            .unwrap();
        assert_eq!(r["status"]["state"], "idle");
        s
    }
    async fn req(&self, r: Request) -> Value {
        transport::request(&self.endpoint, &r).await.unwrap()
    }
    async fn phase(&self, want: &str) -> Value {
        let start = Instant::now();
        loop {
            let s = self.req(Request::Status).await["status"].clone();
            if s["state"] == want {
                return s;
            }
            assert!(
                start.elapsed() < Duration::from_secs(45),
                "Waiting {want}, got {s}"
            );
            assert_ne!(s["state"], "failed", "{s}");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
    async fn prepare_bytes(&self, job: &str, b: &[u8]) -> Value {
        let current = self.req(Request::Status).await["status"].clone();
        let r = self
            .req(Request::PrepareChecked {
                instance: current["instance"].as_str().unwrap().into(),
                expected_job: current["job"].as_str().unwrap().into(),
                replace_completed: true,
                job: job.into(),
                length: b.len(),
                sha256: digest(b),
            })
            .await;
        assert_eq!(r["ok"], true, "{r}");
        r
    }
    async fn prepare(&self, job: &str, input: Value) {
        let bytes = package::encode(input);
        let r = self.prepare_bytes(job, &bytes).await;
        let o: Offer = serde_json::from_value(r["upload"].clone()).unwrap();
        let ack = transport::upload(&o, &bytes).await.unwrap();
        assert_eq!(ack["status"]["state"], "ready", "{ack}");
    }
    async fn finish(&self) {
        assert_eq!(self.req(Request::Shutdown).await["ok"], true);
        for _ in 0..500 {
            if self.child.exited().unwrap() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("host failed to shut down");
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        if !self.child.exited().unwrap_or(false) {
            let _ = self.child.terminate();
        }
    }
}
fn fixture(name: &str) -> Value {
    serde_json::from_str(
        &std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../tests/reference-fixtures")
                .join(name),
        )
        .unwrap(),
    )
    .unwrap()
}
fn input() -> Value {
    fixture("micro-v2-1-cycle.json")["input"].clone()
}
fn direct(v: Value) -> Value {
    let input = Arc::new(MicroInput::from_value(v).unwrap());
    let cycles = input.config().cycles;
    let mut e =
        MicroEngine::new_versioned(input, tournamentai_micro_league_v2::ScientificVersion::V8)
            .unwrap();
    for _ in 0..cycles {
        e.cycle().unwrap();
    }
    e.finish(0.).unwrap().to_value()
}
fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

#[test]
fn actual_process_frozen_results_polling_reconnect_and_transitions() {
    runtime().block_on(async {
        let s = Server::new().await;
        assert_eq!(
            s.req(Request::Start {
                job: "missing".into()
            })
            .await["error"],
            "unknown_job"
        );
        for name in [
            "micro-v2-1-cycle.json",
            "micro-v2-3-cycles.json",
            "micro-v2-diverse-3-cycles.json",
        ] {
            let f = fixture(name);
            let job = name.replace('.', "-");
            let raw = f["input"].clone();
            s.prepare(&job, raw.clone()).await;
            assert_eq!(
                s.req(Request::Prepare {
                    job: "other".into(),
                    length: 1,
                    sha256: digest(b"x")
                })
                .await["error"],
                "busy"
            );
            let start = Request::Start { job: job.clone() };
            assert_eq!(s.req(start).await["ok"], true);
            let state = s.phase("completed").await;
            assert_eq!(state["activeWorkers"], 0);
            assert_eq!(
                s.req(Request::Start { job: job.clone() }).await["status"]["state"],
                "completed"
            );
            let repeat = s.prepare_bytes(&job, &package::encode(raw.clone())).await;
            assert!(repeat["upload"].is_null());
            assert_eq!(repeat["status"]["state"], "completed");
            let r = s.req(Request::Result { job: job.clone() }).await;
            let o: Offer = serde_json::from_value(r["download"].clone()).unwrap();
            let bytes = transport::download(&o).await.unwrap();
            let actual: Value = serde_json::from_slice(&bytes).unwrap();
            let expected = direct(raw);
            assert_eq!(canonical(&actual), canonical(&expected));
            assert_eq!(
                { let mut projected = actual.clone(); projected.as_object_mut().unwrap().remove("engineVersion"); projected.as_object_mut().unwrap().remove("tennisVersion"); projected["provenanceFingerprint"] = f["result"]["provenanceFingerprint"].clone(); digest(canonical(&projected).as_bytes()) },
                f["resultFingerprint"]
            );
            assert_eq!(
                actual["championFingerprint"],
                expected["championFingerprint"]
            );
            assert_eq!(
                actual["provenanceFingerprint"],
                expected["provenanceFingerprint"]
            );
            println!("Host parity case: {}",json!({"fixture":name,"profile":if cfg!(debug_assertions){"debug"}else{"release"},"championFingerprint":actual["championFingerprint"],"provenanceFingerprint":actual["provenanceFingerprint"],"canonicalResultSha256":digest(canonical(&actual).as_bytes()),"resultBytes":bytes.len()}));
            assert_eq!(
                s.req(Request::Cancel { job }).await["error"],
                "invalid_transition"
            );
        }
        println!("3 frozen host results match direct execution and frozen complete fingerprints");
        s.finish().await;
    });
}

#[test]
fn disconnect_reconnect_determinism_and_duplicate_process() {
    runtime().block_on(async {
    let s=Server::new().await;let mut raw=input();raw["config"]["cycles"]=json!(1000);
    s.prepare("survive",raw.clone()).await;
    // This controlling client is a separate process which exits after starting.
    let status=std::process::Command::new(env!("CARGO_BIN_EXE_tournamentai-science-host"))
        .args(["--client-start",s.endpoint.pipe_name(),"survive"]).status().unwrap();assert!(status.success());
    tokio::time::sleep(Duration::from_millis(100)).await;
    let before=s.req(Request::Status).await;assert!(before["status"]["pid"].as_u64().unwrap()>0);
    assert_eq!(s.req(Request::Start{job:"survive".into()}).await["ok"],true);
    // Dropped/abandoned status request and frequent polling cannot drive science.
    let mut abandoned=ClientOptions::new().open(s.endpoint.pipe_name()).unwrap();protocol::write(&mut abandoned,&Request::Status).await.unwrap();drop(abandoned);
    let start=Instant::now();let mut min_private=usize::MAX;let mut max_private=0;let mut peak_working_set=0;let mut samples=0;
    let state=loop {
        let state=s.req(Request::Status).await["status"].clone();
        let (_,peak,private)=s.child.memory().unwrap();peak_working_set=peak_working_set.max(peak);
        if state["progress"]["completed"].as_u64().unwrap_or(0)>=10 {min_private=min_private.min(private);max_private=max_private.max(private);samples+=1;}
        if state["state"]=="completed"{break state;}
        assert_ne!(state["state"],"failed");assert!(start.elapsed()<Duration::from_secs(60));tokio::time::sleep(Duration::from_millis(50)).await;
    };
    assert!(samples>0);assert!(max_private-min_private<4*1024*1024);assert!(peak_working_set<64*1024*1024);
    println!("Host process memory evidence: {}",json!({"profile":if cfg!(debug_assertions){"debug"}else{"release"},"cycles":1000,"samplesAfterWarmup":samples,"minPrivateBytes":min_private,"maxPrivateBytes":max_private,"peakWorkingSetBytes":peak_working_set}));
    assert_eq!(state["progress"]["completed"],1000);assert_eq!(state["retainedHistory"],0);
    let r=s.req(Request::Result{job:"survive".into()}).await;let o:Offer=serde_json::from_value(r["download"].clone()).unwrap();let actual:Value=serde_json::from_slice(&transport::download(&o).await.unwrap()).unwrap();assert_eq!(canonical(&actual),canonical(&direct(raw)));
    // A second first-instance listener must fail without displacing the owner.
    assert!(s.endpoint.listen(true).is_err());assert_eq!(s.req(Request::Status).await["status"]["instance"],before["status"]["instance"]);
    let id=s.endpoint.pipe_name().rsplit(".Test.").next().unwrap();
    let duplicate=spawn_engine(std::path::Path::new(env!("CARGO_BIN_EXE_tournamentai-science-host")),Some(id)).unwrap();
    for _ in 0..100 {if duplicate.exited().unwrap(){break;}tokio::time::sleep(Duration::from_millis(10)).await;}
    assert!(duplicate.exited().unwrap());assert_eq!(s.req(Request::Status).await["status"]["pid"],before["status"]["pid"]);
    println!("client process exited; original host completed 1000 cycles; polling-independent result matched");s.finish().await;
});
}

#[test]
fn cooperative_cancel_mid_match_and_restart() {
    runtime().block_on(async {
    let s=Server::new().await;let mut raw=input();raw["config"]["cycles"]=json!(1_000_000);
    // Repeated ties create long/deadlocked games, still actual Felt execution.
    for name in ["practice","championship"] {for b in raw[name]["balls"].as_array_mut().unwrap(){b["values"]=json!(vec![0.;100]);}}
    s.prepare("cancel",raw).await;assert_eq!(s.req(Request::Start{job:"cancel".into()}).await["ok"],true);
    let mut saw_mid_match=false;for _ in 0..500 {let status=s.req(Request::Status).await;let p=&status["status"]["progress"];if p["matchPointIndex"].as_u64().unwrap_or(0)>=70 {saw_mid_match=true;break;}tokio::time::sleep(Duration::from_millis(10)).await;}
    assert!(saw_mid_match,"expected an in-match progress pulse");
    let now=Instant::now();assert_eq!(s.req(Request::Cancel{job:"cancel".into()}).await["ok"],true);let stopped=s.phase("stopped").await;let stop_latency=now.elapsed();assert!(stop_latency<Duration::from_secs(3));
    assert_eq!(stopped["activeWorkers"],0);assert_eq!(stopped["resultAvailable"],false);assert_eq!(stopped["preparedInputs"],0);
    assert_eq!(s.req(Request::Result{job:"cancel".into()}).await["error"],"result_unavailable");assert_eq!(s.req(Request::Start{job:"cancel".into()}).await["error"],"invalid_transition");
    assert_eq!(s.req(Request::Cancel{job:"cancel".into()}).await["ok"],true);
    s.prepare("fresh",input()).await;s.req(Request::Start{job:"fresh".into()}).await;s.phase("completed").await;
    println!("point-boundary cancellation acknowledged and worker stopped in {:?}; no partial result",stop_latency);s.finish().await;
});
}

#[test]
fn bulk_tamper_interruption_limits_and_responsiveness() {
    runtime().block_on(async {
    let s=Server::new().await;
    let mut large=input();
    large["config"]["shape"]["codeLines"]=json!(1000);
    for name in ["practice","championship"] {
        let original=large[name]["balls"].as_array().unwrap().clone();
        large[name]["balls"]=Value::Array((0..128).map(|i|{let mut b=original[i%original.len()].clone();b["id"]=json!(format!("{name}-{i}"));b}).collect());
    }
    let body=package::encode(large.clone());assert!(body.len()>64*1024);
    let r=s.prepare_bytes("interrupted",&body).await;let o:Offer=serde_json::from_value(r["upload"].clone()).unwrap();
    let duplicate=s.prepare_bytes("interrupted",&body).await;assert!(duplicate["upload"].is_null(), "checked retries must not share a one-use upload token");
    assert_eq!(s.req(Request::Prepare{job:"interrupted".into(),length:body.len(),sha256:digest(b"different")}).await["error"],"request_conflict");
    let mut pipe=ClientOptions::new().open(&o.pipe).unwrap();protocol::write(&mut pipe,&BulkHeader{protocol:protocol::VERSION,token:o.token.clone()}).await.unwrap();pipe.write_u64(body.len() as u64).await.unwrap();pipe.write_u32(100).await.unwrap();pipe.write_all(&body[..5]).await.unwrap();drop(pipe);
    s.phase("failed").await;assert_eq!(s.req(Request::Status).await["status"]["preparedInputs"],0);
    assert!(ClientOptions::new().open(&o.pipe).is_err());
    let r=s.prepare_bytes("wrong-hash",&body).await;let o:Offer=serde_json::from_value(r["upload"].clone()).unwrap();let mut wrong=body.clone();wrong[0]=b'!';let _=transport::upload(&o,&wrong).await;s.phase("failed").await;
    let r=s.prepare_bytes("wrong-token",&body).await;let mut o:Offer=serde_json::from_value(r["upload"].clone()).unwrap();o.token="0".repeat(64);let _=transport::upload(&o,&body).await;s.phase("failed").await;
    let r=s.prepare_bytes("stalled",&body).await;let o:Offer=serde_json::from_value(r["upload"].clone()).unwrap();let _stalled=ClientOptions::new().open(&o.pipe).unwrap();
    let now=Instant::now();s.req(Request::Cancel{job:"stalled".into()}).await;s.phase("stopped").await;assert!(now.elapsed()<Duration::from_secs(2));
    assert_eq!(s.req(Request::Prepare{job:"huge".into(),length:package::MAX_PACKAGE+1,sha256:digest(b"x")}).await["error"],"invalid_prepare");
    let mut oversized=ClientOptions::new().open(s.endpoint.pipe_name()).unwrap();oversized.write_u32((protocol::MAX_CONTROL + 1) as u32).await.unwrap();assert!(oversized.read_u8().await.is_err());
    let mut stalled=ClientOptions::new().open(s.endpoint.pipe_name()).unwrap();stalled.write_u32(10).await.unwrap();
    assert_eq!(s.req(Request::Status).await["ok"],true);tokio::time::sleep(Duration::from_millis(2100)).await;assert!(stalled.read_u8().await.is_err());
    s.prepare("recovered",large.clone()).await;s.req(Request::Start{job:"recovered".into()}).await;s.phase("completed").await;
    let r=s.req(Request::Result{job:"recovered".into()}).await;let o:Offer=serde_json::from_value(r["download"].clone()).unwrap();assert!(o.length>4096);let result:Value=serde_json::from_slice(&transport::download(&o).await.unwrap()).unwrap();assert_eq!(canonical(&result),canonical(&direct(large)));
    println!("large bulk, interrupted/stalled upload, hash/token tamper, oversized/stalled control rejected without poisoning host");s.finish().await;
});
}

#[test]
fn stage_bytes_schema_identity_and_bulk_framing() {
    runtime()
        .block_on(async {
            let good = package::encode(input());
            assert!(package::admit(&good).is_ok());
            for mode in 0..7 {
                let mut v: Value = serde_json::from_slice(&good).unwrap();
                match mode {
                    0 => v["practice"]["bytes"] = json!(1),
                    1 => v["practice"]["sha256"] = json!("0".repeat(64)),
                    2 => v["practice"]["stage"] = json!("championship"),
                    3 => v["practice"]["hopper_id"] = json!("wrong"),
                    4 => v["synthetic"] = json!(false),
                    5 => v["extra"] = json!(1),
                    _ => {
                        let mut b: Value =
                            serde_json::from_str(v["practice"]["body"].as_str().unwrap()).unwrap();
                        b[0]["stage"] = json!("exhibition");
                        let text = serde_json::to_string(&b).unwrap();
                        v["practice"]["bytes"] = json!(text.len());
                        v["practice"]["sha256"] = json!(digest(text.as_bytes()));
                        v["practice"]["body"] = json!(text);
                    }
                }
                assert!(
                    package::admit(&serde_json::to_vec(&v).unwrap()).is_err(),
                    "case {mode}"
                );
            }
            // In-memory framed peers exercise incorrect declarations and chunk bounds.
            for bytes in [vec![0; 8], {
                let mut b = 1u64.to_be_bytes().to_vec();
                b.extend_from_slice(&65537u32.to_be_bytes());
                b
            }] {
                let mut cursor = &bytes[..];
                assert!(transport::receive_body(&mut cursor, 1, 100).await.is_err());
            }
            Ok::<_, io::Error>(())
        })
        .unwrap();
}

#[test]
fn upload_expiry_ready_cancel_and_abandoned_shutdown() {
    runtime().block_on(async {
    let s=Server::new().await;let body=package::encode(input());
    let r=s.prepare_bytes("expire",&body).await;let offer:Offer=serde_json::from_value(r["upload"].clone()).unwrap();
    s.phase("failed").await;assert!(ClientOptions::new().open(&offer.pipe).is_err());
    s.prepare("ready-cancel",input()).await;s.req(Request::Cancel{job:"ready-cancel".into()}).await;
    let stopped=s.phase("stopped").await;assert_eq!(stopped["preparedInputs"],0);assert_eq!(stopped["resultAvailable"],false);
    let mut raw=input();raw["config"]["cycles"]=json!(1_000_000);s.prepare("shutdown-running",raw).await;s.req(Request::Start{job:"shutdown-running".into()}).await;
    let mut p=ClientOptions::new().open(s.endpoint.pipe_name()).unwrap();protocol::write(&mut p,&Request::Shutdown).await.unwrap();drop(p);
    for _ in 0..500 {if s.child.exited().unwrap(){break;}tokio::time::sleep(Duration::from_millis(10)).await;}
    assert!(s.child.exited().unwrap());assert!(ClientOptions::new().open(s.endpoint.pipe_name()).is_err());
    let id=s.endpoint.pipe_name().rsplit(".Test.").next().unwrap();
    let child=spawn_engine(std::path::Path::new(env!("CARGO_BIN_EXE_tournamentai-science-host")),Some(id)).unwrap();
    let restarted=Server{endpoint:s.endpoint.clone(),child};
    let r=restarted.req(Request::Status).await;assert_eq!(r["status"]["state"],"idle");assert_eq!(r["status"]["resultAvailable"],false);
    println!("expired upload cleaned up; Ready cancellation drops input; abandoned shutdown joins worker; process restart restores no active single run; durable history is queried separately");restarted.finish().await;
});
}
