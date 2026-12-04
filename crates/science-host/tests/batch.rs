// Legacy bulk dataset transport is a controlled verification fixture only.
#![cfg(feature = "verification-fixtures")]
#![cfg(windows)]
mod support;
use serde_json::{json, Value};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tournamentai_micro_league_v2::{canonical, MicroEngine, MicroInput};
use tournamentai_science_host::{
    digest,
    manager::{self, BatchSpec, JobSpec},
    nonce, package,
    protocol::{Offer, Request},
    transport,
    windows::{spawn_engine, DetachedChild, Endpoint},
};
struct Server {
    ep: Endpoint,
    child: DetachedChild,
    instance: String,
}
impl Server {
    async fn new() -> Self {
        let ep = Endpoint::test_instance(&nonce().unwrap()).unwrap();
        let child = spawn_engine(
            std::path::Path::new(env!("CARGO_BIN_EXE_tournamentai-science-host")),
            Some(ep.pipe_name().rsplit(".Test.").next().unwrap()),
        )
        .unwrap();
        let r = transport::request(&ep, &Request::Status).await.unwrap();
        support::resume(&ep).await;
        Self {
            ep,
            child,
            instance: r["status"]["instance"].as_str().unwrap().into(),
        }
    }
    async fn req(&self, r: Request) -> Value {
        transport::request(&self.ep, &r).await.unwrap()
    }
    async fn cpu(&self, workers: usize) {
        let v = self
            .req(Request::MonitorObserve {
                workspace_path: None,
            })
            .await["observation"]
            .clone();
        let r=self.req(Request::MonitorControl {instance:self.instance.clone(),workspace_id:v["workspaceId"].as_str().unwrap().into(),action:"settings".into(),arguments:json!({"expectedRevision":v["ownerSettings"]["revision"],"computationalWorkers":workers})}).await;
        assert_eq!(r["ok"], true, "{r}");
    }
    async fn submit(&self, spec: &BatchSpec, input: Value) -> Vec<u8> {
        let bytes = manager::encode(spec, &package::encode(input));
        assert!(bytes.len() > 4096);
        let r = self
            .req(Request::BatchPrepare {
                batch: spec.batch.clone(),
                length: bytes.len(),
                sha256: digest(&bytes),
            })
            .await;
        assert_eq!(r["ok"], true, "{r}");
        let o: Offer = serde_json::from_value(r["upload"].clone()).unwrap();
        let r = transport::upload(&o, &bytes).await.unwrap();
        assert_eq!(r["ok"], true, "{r}");
        bytes
    }
    async fn status(&self, id: &str) -> Value {
        let r = self.req(Request::JobStatus { job: id.into() }).await;
        if r["error"] == "unknown_job" {
            let a = self.archived(id).await;
            return json!({"state":a["state"],"config":a["setup"]["config"]});
        }
        assert_eq!(r["ok"], true, "{r}");
        r["status"].clone()
    }
    async fn read(&self, request: Request) -> Value {
        let r = self.req(request).await;
        assert_eq!(r["ok"], true, "{r}");
        let offer: Offer = serde_json::from_value(r["download"].clone()).unwrap();
        let body = transport::download(&offer).await.unwrap();
        assert_eq!(digest(&body), offer.sha256);
        tokio::time::sleep(Duration::from_millis(5)).await;
        serde_json::from_slice(&body).unwrap()
    }
    async fn archived(&self, id: &str) -> Value {
        let mut after = 0;
        loop {
            let page = self
                .read(Request::ArchiveList {
                    after,
                    through: None,
                    limit: 100,
                })
                .await;
            let rows = page["attempts"].as_array().unwrap();
            if let Some(row) = rows.iter().find(|r| r["legacyJob"] == id) {
                return self
                    .read(Request::ArchiveAttempt {
                        attempt: row["attemptId"].as_str().unwrap().into(),
                    })
                    .await;
            }
            assert!(!rows.is_empty(), "missing durable attempt {id}");
            after = rows.last().unwrap()["sequence"].as_u64().unwrap();
        }
    }
    async fn terminal(&self, id: &str) -> Value {
        let t = Instant::now();
        loop {
            let r = self.status(id).await;
            if ["completed", "stopped", "failed"]
                .iter()
                .any(|s| r["state"] == *s)
            {
                return r;
            }
            assert!(t.elapsed() < Duration::from_secs(120), "{r}");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
    async fn result(&self, id: &str) -> Value {
        let a = self.archived(id).await;
        self.read(Request::ArchiveResult {
            attempt: a["attemptId"].as_str().unwrap().into(),
        })
        .await
    }
    async fn release(&self, id: &str) {
        let t = Instant::now();
        loop {
            let r = self.req(Request::ManagerStatus).await;
            if !r["manager"]["jobs"]
                .as_array()
                .unwrap()
                .iter()
                .any(|j| j == id)
            {
                break;
            }
            assert!(t.elapsed() < Duration::from_secs(3));
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
    async fn close(&self) {
        self.req(Request::Shutdown).await;
        for _ in 0..500 {
            if self.child.exited().unwrap() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("shutdown");
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        if !self.child.exited().unwrap_or(false) {
            let _ = self.child.terminate();
        }
    }
}
fn rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}
fn input() -> Value {
    serde_json::from_str::<Value>(include_str!(
        "../../../tests/reference-fixtures/micro-v2-1-cycle.json"
    ))
    .unwrap()["input"]
        .clone()
}
fn spec(batch: &str, n: usize, cycles: u64) -> BatchSpec {
    BatchSpec {
        batch: batch.into(),
        jobs: (0..n)
            .map(|i| JobSpec {
                id: format!("{batch}-{i}"),
                seed: format!("{i:032x}"),
                cycles,
            })
            .collect(),
    }
}
fn direct(mut v: Value, j: &JobSpec) -> Value {
    v["config"]["seed"] = json!(j.seed);
    v["config"]["cycles"] = json!(j.cycles);
    let mut e = MicroEngine::new_versioned(
        Arc::new(MicroInput::from_value(v).unwrap()),
        tournamentai_micro_league_v2::ScientificVersion::V8,
    )
    .unwrap();
    for _ in 0..j.cycles {
        e.cycle().unwrap();
    }
    e.finish(0.).unwrap().to_value()
}

#[test]
fn supported_worker_counts_have_exact_results_reconnect_and_bounded_admission() {
    rt().block_on(async {
        let s = Server::new().await;
        let mut b = spec("batch", 6, 3);
        for (i, j) in b.jobs.iter_mut().enumerate() {
            j.cycles = 1 + i as u64;
        }
        let expected: Vec<_> = b.jobs.iter().map(|j| direct(input(), j)).collect();
        for workers in [1, 2, 3, 4, 8, 12, 16]
            .into_iter()
            .filter(|n| *n <= tournamentai_science_host::resources::supported_capacity())
        {
            s.cpu(workers).await;
            b.batch = format!("batch-{workers}");
            for (i, job) in b.jobs.iter_mut().enumerate() {
                job.id = format!("{}-{i}", b.batch);
            }
            s.submit(&b, input()).await;
            // Durable replay/conflict is exercised through current MCP operations.
            // Completed fixture batches are automatically removed from live state.
            // Every request opens a new pipe. No client connection is retained.
            tokio::time::sleep(Duration::from_millis(60)).await;
            for (j, want) in b.jobs.iter().zip(&expected).rev() {
                assert_eq!(s.terminal(&j.id).await["state"], "completed");
                assert_eq!(canonical(&s.result(&j.id).await), canonical(want));
                assert_eq!(s.status(&j.id).await["config"], want["config"]);
            }
            let snapshot = s.req(Request::ManagerStatus).await;
            assert!(
                snapshot["manager"]["peakActive"].as_u64().unwrap()
                    <= snapshot["manager"]["cpuLimit"].as_u64().unwrap()
            );
            for j in &b.jobs {
                s.release(&j.id).await;
            }
            assert_eq!(
                s.req(Request::ManagerStatus).await["manager"]["retainedResults"],
                0
            );
            assert_eq!(
                s.req(Request::ManagerStatus).await["manager"]["jobs"],
                json!([])
            );
        }
        assert_eq!(
            s.req(Request::ManagerConfigure { workers: 0 }).await["error"],
            "worker_limit"
        );
        assert_eq!(
            s.req(Request::ManagerConfigure {
                workers: usize::MAX
            })
            .await["error"],
            "worker_limit"
        );
        s.close().await;
    });
}

#[test]
fn full_256_job_inventory_and_metadata_cross_native_ipc_bounds() {
    rt().block_on(async {
        let s = Server::new().await;
        let inventory = s.req(Request::ManagerStatus).await;
        assert_eq!(inventory["manager"]["jobLimit"], 256);
        assert_eq!(
            inventory["manager"]["cpuLimit"],
            tournamentai_science_host::resources::supported_capacity()
        );
        let mut b = spec("capacity", 256, 1);
        for (i, j) in b.jobs.iter_mut().enumerate() {
            j.id = format!("{}{:04}", "x".repeat(60), i);
        }
        let bytes = s.submit(&b, input()).await;
        let offset = manager::MAGIC.len();
        assert!(u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap()) > 16 * 1024);
        let inventory = s.req(Request::ManagerStatus).await;
        assert!(inventory["manager"]["jobs"].as_array().unwrap().len() <= 256);
        assert!(
            serde_json::to_vec(&inventory).unwrap().len()
                < tournamentai_science_host::protocol::MAX_CONTROL
        );
        for j in &b.jobs {
            assert_eq!(s.terminal(&j.id).await["state"], "completed");
            s.release(&j.id).await;
        }
        s.close().await;
    });
}

#[test]
fn cancellation_capacity_and_atomic_rejection() {
    rt().block_on(async {
        let s = Server::new().await;
        assert_eq!(
            s.req(Request::ManagerConfigure { workers: 1 }).await["ok"],
            true
        );
        s.cpu(1).await;
        let b = spec("cancel", manager::MAX_JOBS, 1_000_000);
        s.submit(&b, input()).await;
        assert_eq!(s.status("cancel-15").await["state"], "queued");
        assert_eq!(
            s.req(Request::JobRelease {
                instance: s.instance.clone(),
                job: "cancel-15".into()
            })
            .await["error"],
            "busy"
        );
        assert_eq!(
            s.req(Request::JobCancel {
                instance: "stale".into(),
                job: "cancel-0".into()
            })
            .await["error"],
            "instance_mismatch"
        );
        assert_eq!(
            s.req(Request::JobCancel {
                instance: s.instance.clone(),
                job: "cancel-15".into()
            })
            .await["ok"],
            true
        );
        assert_eq!(s.terminal("cancel-15").await["state"], "stopped");
        assert_eq!(
            s.req(Request::ManagerConfigure { workers: 2 }).await["error"],
            "busy"
        );
        // Capacity rejection is atomic, and does not affect the original running job.
        let bytes = manager::encode(&spec("overflow", 2, 1), &package::encode(input()));
        let p = s
            .req(Request::BatchPrepare {
                batch: "overflow".into(),
                length: bytes.len(),
                sha256: digest(&bytes),
            })
            .await;
        let o: Offer = serde_json::from_value(p["upload"].clone()).unwrap();
        assert_eq!(
            transport::upload(&o, &bytes).await.unwrap()["error"],
            "job_capacity"
        );
        assert_eq!(
            s.req(Request::JobStatus {
                job: "overflow-0".into()
            })
            .await["error"],
            "unknown_job"
        );
        assert_eq!(
            s.req(Request::BatchCancel {
                instance: s.instance.clone(),
                batch: "cancel".into()
            })
            .await["ok"],
            true
        );
        for j in &b.jobs {
            assert_eq!(s.terminal(&j.id).await["state"], "stopped");
            let a = s.archived(&j.id).await;
            assert_eq!(
                s.req(Request::ArchiveResult {
                    attempt: a["attemptId"].as_str().unwrap().into()
                })
                .await["error"],
                "result_unavailable"
            );
            s.release(&j.id).await;
        }
        // Independent controlled single-run fixtures still work after automatic archival.
        let bytes = package::encode(input());
        let p = s
            .req(Request::Prepare {
                job: "single".into(),
                length: bytes.len(),
                sha256: digest(&bytes),
            })
            .await;
        let o: Offer = serde_json::from_value(p["upload"].clone()).unwrap();
        assert_eq!(transport::upload(&o, &bytes).await.unwrap()["ok"], true);
        assert_eq!(
            s.req(Request::BatchPrepare {
                batch: "blocked".into(),
                length: 1,
                sha256: digest(b"x")
            })
            .await["error"],
            "single_league_busy"
        );
        assert_eq!(
            s.req(Request::Start {
                job: "single".into()
            })
            .await["ok"],
            true
        );
        for _ in 0..1000 {
            let r = s.req(Request::Status).await;
            if r["status"]["state"] == "completed" {
                s.close().await;
                return;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        panic!("legacy completion");
    });
}

#[test]
fn malformed_interrupted_upload_cancel_and_process_recovery() {
    rt().block_on(async {
        let s = Server::new().await;
        let bytes = manager::encode(&spec("bad", 2, 1), &package::encode(input()));
        let p = s
            .req(Request::BatchPrepare {
                batch: "bad".into(),
                length: bytes.len(),
                sha256: digest(b"not bytes"),
            })
            .await;
        let o: Offer = serde_json::from_value(p["upload"].clone()).unwrap();
        assert_eq!(transport::upload(&o, &bytes).await.unwrap()["ok"], false);
        assert_eq!(
            s.req(Request::ManagerStatus).await["manager"]["jobs"],
            json!([])
        );
        let p = s
            .req(Request::BatchPrepare {
                batch: "interrupted".into(),
                length: bytes.len(),
                sha256: digest(&bytes),
            })
            .await;
        assert_eq!(p["ok"], true);
        assert_eq!(
            s.req(Request::BatchCancel {
                instance: s.instance.clone(),
                batch: "interrupted".into()
            })
            .await["ok"],
            true
        );
        for _ in 0..100 {
            if s.req(Request::ManagerStatus).await["pendingBatch"].is_null() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(
            s.req(Request::ManagerStatus).await["admissionError"],
            "cancelled"
        );
        let mut b = spec("dup", 2, 1);
        b.jobs[1].id = b.jobs[0].id.clone();
        let bytes = manager::encode(&b, &package::encode(input()));
        let p = s
            .req(Request::BatchPrepare {
                batch: b.batch,
                length: bytes.len(),
                sha256: digest(&bytes),
            })
            .await;
        let o: Offer = serde_json::from_value(p["upload"].clone()).unwrap();
        assert_eq!(
            transport::upload(&o, &bytes).await.unwrap()["error"],
            "duplicate_job"
        );
        s.submit(&spec("lost", 2, 1_000_000), input()).await;
        s.child.terminate().unwrap();
        let new_child = spawn_engine(
            std::path::Path::new(env!("CARGO_BIN_EXE_tournamentai-science-host")),
            Some(s.ep.pipe_name().rsplit(".Test.").next().unwrap()),
        )
        .unwrap();
        let r = transport::request(&s.ep, &Request::ManagerStatus)
            .await
            .unwrap();
        assert_ne!(r["instance"], s.instance);
        assert_eq!(r["manager"]["jobs"], json!([]));
        transport::request(&s.ep, &Request::Shutdown).await.unwrap();
        for _ in 0..500 {
            if new_child.exited().unwrap() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        new_child.terminate().unwrap();
        panic!("recovery shutdown");
    });
}

#[test]
fn individual_running_cancel_disconnect_and_mixed_batches_are_isolated() {
    rt().block_on(async {
        let s = Server::new().await;
        let b = spec("independent", 3, 1_000_000);
        s.submit(&b, input()).await;
        // A period with no connected client cannot stop an active scientific worker.
        tokio::time::sleep(Duration::from_millis(250)).await;
        let status = s.status("independent-0").await;
        assert_eq!(status["state"], "running");
        assert!(status["elapsedMs"].as_u64().unwrap() >= 200);
        let mut small = spec("mixed", 1, 2);
        small.jobs[0].seed = "ffffffffffffffffffffffffffffffff".into();
        let mut different_config = input();
        different_config["config"]["diversityPasses"] = json!(5);
        different_config["birth"]["diversityPasses"] = json!(5);
        let want = direct(different_config.clone(), &small.jobs[0]);
        s.submit(&small, different_config.clone()).await;
        assert_eq!(
            s.req(Request::JobCancel {
                instance: s.instance.clone(),
                job: "independent-2".into()
            })
            .await["ok"],
            true
        );
        assert_eq!(s.terminal("independent-2").await["state"], "stopped");
        assert_eq!(
            s.req(Request::JobCancel {
                instance: s.instance.clone(),
                job: "independent-0".into()
            })
            .await["ok"],
            true
        );
        assert_eq!(s.terminal("independent-0").await["state"], "stopped");
        assert_eq!(s.terminal("mixed-0").await["state"], "completed");
        assert_eq!(canonical(&s.result("mixed-0").await), canonical(&want));
        assert_eq!(s.status("independent-1").await["state"], "running");
        let meta = s.archived("mixed-0").await["setup"].clone();
        assert_eq!(meta["config"], want["config"]);
        assert_eq!(meta["birth"], different_config["birth"]);
        assert_eq!(meta["source"], input()["source"]);
        assert_eq!(
            s.req(Request::BatchCancel {
                instance: s.instance.clone(),
                batch: b.batch
            })
            .await["ok"],
            true
        );
        assert_eq!(s.terminal("independent-1").await["state"], "stopped");
        s.close().await;
    });
}

#[test]
fn batch_admission_schema_and_configuration_are_atomic() {
    let raw = input();
    let package = package::encode(raw.clone());
    let spec = spec("schema", 2, 1);
    let bytes = manager::encode(&spec, &package);
    assert!(manager::admit(&bytes, "another-batch").is_err());
    for length in [0, 1, manager::MAGIC.len(), manager::MAGIC.len() + 2] {
        assert!(manager::admit(&bytes[..length], "schema").is_err());
    }
    let mut bad = bytes.clone();
    bad[manager::MAGIC.len()..manager::MAGIC.len() + 4].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(manager::admit(&bad, "schema").is_err());
    let mut bad_package: Value = serde_json::from_slice(&package).unwrap();
    bad_package["championship"]["stage"] = json!("practice");
    assert!(manager::admit(
        &manager::encode(&spec, &serde_json::to_vec(&bad_package).unwrap()),
        "schema"
    )
    .is_err());
    let m = manager::Manager::new().unwrap();
    let input = Arc::new(MicroInput::from_value(raw).unwrap());
    let oversized = BatchSpec {
        batch: "oversized".into(),
        jobs: (0..257)
            .map(|i| JobSpec {
                id: format!("over-{i}"),
                seed: format!("{i:032x}"),
                cycles: 1,
            })
            .collect(),
    };
    assert_eq!(
        m.submit(oversized, input.clone(), "commit"),
        Err("batch_schema")
    );
    assert_eq!(m.snapshot()["jobs"], json!([]));
    for mode in 0..4 {
        let mut spec = spec_clone(&spec);
        match mode {
            0 => spec.jobs[1].seed = "UPPERCASE".into(),
            1 => spec.jobs[1].cycles = 0,
            2 => spec.jobs[1].cycles = 1_000_001,
            _ => spec.jobs[1].id = spec.jobs[0].id.clone(),
        }
        assert!(m.submit(spec, input.clone(), "commit").is_err());
        assert_eq!(m.snapshot()["jobs"], json!([]));
    }
    fn spec_clone(spec: &BatchSpec) -> BatchSpec {
        BatchSpec {
            batch: spec.batch.clone(),
            jobs: spec.jobs.clone(),
        }
    }
}
