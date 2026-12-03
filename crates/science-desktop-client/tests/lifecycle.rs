#![cfg(windows)]
use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
use tournamentai_micro_league_v2::{MicroEngine, MicroInput};
use tournamentai_science_desktop_client::{Client, Identity, Preset, Snapshot, Start};
use tournamentai_science_host::{nonce, protocol::Request, transport, windows::Endpoint};
fn executable() -> PathBuf {
    artifact("release")
}
fn artifact(profile: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/native")
        .join(profile)
        .join("tournamentai-science-host.exe")
}

fn args(preset: Preset, expected: Option<Identity>) -> Start {
    Start {
        request_id: nonce().unwrap()[..32].into(),
        preset,
        expected,
    }
}
struct Guard(String);
impl Drop for Guard {
    fn drop(&mut self) {
        let id = self.0.clone();
        let _ = std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            rt.block_on(async {
                let ep = Endpoint::test_instance(&id).unwrap();
                let _ = transport::request(&ep, &Request::Shutdown).await;
            });
        })
        .join();
    }
}
fn setup() -> (Client, Guard) {
    let id = format!("desktop-test-{}", &nonce().unwrap()[..32]);
    (Client::new(&id).unwrap(), Guard(id))
}
async fn phase(c: &Client, want: &str) -> Snapshot {
    let start = Instant::now();
    loop {
        let s = c.status().await.unwrap().unwrap();
        if s.state == want {
            return s;
        }
        assert_ne!(s.state, "failed", "{s:?}");
        assert!(start.elapsed() < Duration::from_secs(45));
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}
fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}
#[test]
fn desktop_native_bulk_frozen_parity_and_duplicate_starts() {
    runtime().block_on(async {
        let (c, _guard) = setup();
        assert!(c.status().await.unwrap().is_none());
        let mut previous = None;
        for preset in [
            Preset::FrozenOne,
            Preset::FrozenThree,
            Preset::FrozenDiverse,
            Preset::LargeRacket,
        ] {
            let a = args(preset, previous.clone());
            let first = c.start(&executable(), a.clone()).await.unwrap();
            let duplicate = c.start(&executable(), a).await.unwrap();
            assert_eq!(first.identity, duplicate.identity);
            let done = phase(&c, "completed").await;
            let result = c.result(done.identity.clone()).await.unwrap();
            let input = Arc::new(MicroInput::from_value(preset.input()).unwrap());
            let mut e = MicroEngine::new_versioned(
                input,
                tournamentai_micro_league_v2::ScientificVersion::V8,
            )
            .unwrap();
            for _ in 0..preset.cycles() {
                e.cycle().unwrap();
            }
            let direct = e.finish(0.).unwrap();
            assert_eq!(result.champion_fingerprint, direct.champion_fingerprint);
            assert_eq!(result.provenance_fingerprint, direct.provenance_fingerprint);
            if preset == Preset::LargeRacket {
                assert!(result.result_bytes > 4096);
            }
            assert_eq!(
                c.result(done.identity.clone())
                    .await
                    .unwrap()
                    .champion_fingerprint,
                result.champion_fingerprint
            );
            assert_eq!(
                c.stop(done.identity.clone()).await.unwrap().state,
                "completed"
            );
            println!(
                "Desktop bridge parity: {preset:?} {} {}",
                result.champion_fingerprint, result.provenance_fingerprint
            );
            previous = Some(done.identity);
        }
    });
}
#[test]
fn reconnect_cancel_stale_identity_and_fresh_run() {
    runtime().block_on(async {
        let (c, guard) = setup();
        let s = c
            .start(&executable(), args(Preset::Endurance, None))
            .await
            .unwrap();
        drop(c);
        let c = Client::new(&guard.0).unwrap();
        let attached = c.status().await.unwrap().unwrap();
        assert_eq!(s.identity, attached.identity);
        let start = Instant::now();
        while c.status().await.unwrap().unwrap().completed_cycles == 0 {
            assert!(start.elapsed() < Duration::from_secs(5));
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let cancel = c.stop(s.identity.clone()).await.unwrap();
        assert!(matches!(
            cancel.state.as_str(),
            "stop_requested" | "stopped"
        ));
        let stopped = phase(&c, "stopped").await;
        assert!(!stopped.result_available);
        assert!(c.result(stopped.identity.clone()).await.is_err());
        assert!(c
            .stop(Identity {
                instance: "a".repeat(64),
                job: stopped.identity.job.clone()
            })
            .await
            .is_err());
        assert!(c
            .start(&executable(), args(Preset::FrozenOne, None))
            .await
            .is_err());
        c.start(
            &executable(),
            args(Preset::FrozenOne, Some(stopped.identity)),
        )
        .await
        .unwrap();
        phase(&c, "completed").await;
    });
}
#[test]
fn launch_failure_has_no_implicit_retry_or_saved_state() {
    runtime().block_on(async {
        let (c, _guard) = setup();
        assert!(c
            .start(
                &PathBuf::from("C:/does-not-exist/scientific-host.exe"),
                args(Preset::FrozenOne, None)
            )
            .await
            .unwrap_err()
            .contains("missing"));
        assert!(c.status().await.unwrap().is_none());
        // The Rust test harness rejects --serve and exits: failed startup must not
        // attach to any unrelated endpoint or invent a running state.
        let began = std::time::Instant::now();
        let failure = c
            .start(
                &std::env::current_exe().unwrap(),
                args(Preset::FrozenOne, None),
            )
            .await
            .unwrap_err();
        let code = failure
            .split(':')
            .next()
            .unwrap()
            .strip_prefix("startup_process_exited_")
            .expect("bounded exited-process diagnostic");
        let exit_code = code.parse::<u32>().unwrap();
        assert!(
            (1..u32::MAX).contains(&exit_code),
            "failed child must report its actual nonzero exit code"
        );
        assert!(failure.len() < 300 && failure.is_ascii());
        assert!(
            began.elapsed() < Duration::from_secs(4),
            "exited child must not consume the old eight-second generic timeout"
        );
        assert!(c.status().await.unwrap().is_none());
    });
}

#[test]
fn profiles_are_explicit_and_idle_restarts_preserve_running_and_completed_jobs() {
    runtime().block_on(async {
        let (c, _guard) = setup();
        assert!(c
            .start_profile(&artifact("release"), args(Preset::FrozenOne, None), "debug")
            .await
            .is_err());
        let idle = c.status().await.unwrap().unwrap();
        assert_eq!(idle.state, "idle");
        assert_eq!(idle.build.as_ref().unwrap()["profile"], "release");
        let debug = c
            .restart_profile(idle.identity, false, &artifact("debug"), "debug")
            .await
            .unwrap();
        assert_eq!(debug.state, "idle");
        assert_eq!(debug.build.as_ref().unwrap()["profile"], "debug");
        assert_eq!(debug.build.as_ref().unwrap()["optimizationLevel"], "0");
        let running = c
            .start_profile(&artifact("debug"), args(Preset::Endurance, None), "debug")
            .await
            .unwrap();
        assert!(c
            .restart_profile(
                running.identity.clone(),
                true,
                &artifact("release"),
                "release"
            )
            .await
            .is_err());
        assert_eq!(
            c.status().await.unwrap().unwrap().identity,
            running.identity
        );
        c.stop(running.identity).await.unwrap();
        let stopped = phase(&c, "stopped").await;
        let release = c
            .restart_profile(stopped.identity, false, &artifact("release"), "release")
            .await
            .unwrap();
        assert_eq!(release.build.as_ref().unwrap()["optimizationLevel"], "3");
        c.start_profile(
            &artifact("release"),
            args(Preset::FrozenOne, None),
            "release",
        )
        .await
        .unwrap();
        let done = phase(&c, "completed").await;
        let before = c.result(done.identity.clone()).await.unwrap();
        assert!(c
            .restart_profile(done.identity.clone(), false, &artifact("debug"), "debug")
            .await
            .is_err());
        assert_eq!(
            c.result(done.identity.clone())
                .await
                .unwrap()
                .champion_fingerprint,
            before.champion_fingerprint
        );
        let restarted = c
            .restart_profile(done.identity, true, &artifact("debug"), "debug")
            .await
            .unwrap();
        assert_eq!(restarted.state, "idle");
        assert!(!restarted.result_available);
    });
}
#[test]
fn legacy_host_is_reported_unknown_and_replaced_only_on_explicit_idle_request() {
    runtime().block_on(async {
        let legacy = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tools/architecture-review/target/step31-before/legacy-host.exe");
        let (c, _guard) = setup();
        assert!(c
            .start_profile(&legacy, args(Preset::FrozenOne, None), "release")
            .await
            .is_err());
        let old = c.status().await.unwrap().unwrap();
        assert_eq!(old.state, "idle");
        assert!(old.build.is_none());
        let new = c
            .restart_profile(old.identity.clone(), false, &artifact("release"), "release")
            .await
            .unwrap();
        assert_ne!(new.identity.instance, old.identity.instance);
        assert_eq!(new.state, "idle");
        assert_eq!(new.build.as_ref().unwrap()["profile"], "release");
    });
}

#[test]
fn local_snapshot_bulk_parity_reconnect_and_cancellation() {
    runtime().block_on(async {
        let (c, guard) = setup();
        let vectors: Vec<serde_json::Value> = serde_json::from_slice(
            &std::fs::read(
                std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../science-host/target/step28-vectors.json"),
            )
            .expect("Generate local-input-oracle.mjs first"),
        )
        .unwrap();
        let mut previous = None;
        for v in &vectors {
            let bytes = tournamentai_science_host::local_input::encode(
                v["snapshotId"].as_str().unwrap(),
                &v["config"],
                v["manifest"].as_str().unwrap().as_bytes(),
                v["practice"].as_str().unwrap().as_bytes(),
                v["championship"].as_str().unwrap().as_bytes(),
            )
            .unwrap();
            let prepared = tournamentai_science_host::local_input::admit(&bytes).unwrap();
            let cycles = prepared.input.config().cycles;
            let mut direct = MicroEngine::new_versioned(
                prepared.input,
                tournamentai_micro_league_v2::ScientificVersion::V8,
            )
            .unwrap();
            for _ in 0..cycles {
                direct.cycle().unwrap();
            }
            let direct = direct.finish(0.).unwrap();
            let s = c
                .start_local(&executable(), &nonce().unwrap()[..32], previous, bytes)
                .await
                .unwrap();
            let done = phase(&c, "completed").await;
            assert!(done.local_league.is_some());
            assert_eq!(done.identity, s.identity);
            let reconnected = Client::new(&guard.0).unwrap();
            let result = reconnected.result(done.identity.clone()).await.unwrap();
            assert_eq!(
                result.champion_fingerprint,
                v["expectedResult"]["championFingerprint"]
            );
            assert_eq!(result.provenance_fingerprint, direct.provenance_fingerprint);
            assert!(c.restart_idle(done.identity.clone(), false).await.is_err());
            previous = Some(done.identity);
        }
        let v = &vectors[0];
        let mut cfg = v["config"].clone();
        cfg["cycles"] = 100_000.into();
        let bytes = tournamentai_science_host::local_input::encode(
            v["snapshotId"].as_str().unwrap(),
            &cfg,
            v["manifest"].as_str().unwrap().as_bytes(),
            v["practice"].as_str().unwrap().as_bytes(),
            v["championship"].as_str().unwrap().as_bytes(),
        )
        .unwrap();
        let s = c
            .start_local(&executable(), &nonce().unwrap()[..32], previous, bytes)
            .await
            .unwrap();
        drop(c);
        let c = Client::new(&guard.0).unwrap();
        assert_eq!(c.status().await.unwrap().unwrap().identity, s.identity);
        c.stop(s.identity).await.unwrap();
        let stopped = phase(&c, "stopped").await;
        assert!(!stopped.result_available);
        assert!(c.result(stopped.identity.clone()).await.is_err());
        c.restart_idle(stopped.identity, false).await.unwrap();
    });
}
