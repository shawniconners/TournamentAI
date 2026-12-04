#![cfg(windows)]
use serde_json::{json, Value};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};
use tournamentai_science_desktop_client::{monitor::Control, Client};
use tournamentai_science_host::{
    nonce,
    windows::{current_process_identity, spawn_engine_with_residency, ControlledProcess},
};
use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SUSPEND_RESUME};
#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtSuspendProcess(handle: *mut std::ffi::c_void) -> i32;
}
fn rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}
fn exe() -> PathBuf {
    if let Some(p) = std::env::var_os("TOURNAMENTAI_HOST_EXE") {
        return p.into();
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/native/release/tournamentai-science-host.exe")
}
struct Guard {
    process: ControlledProcess,
    sha256: String,
}
impl Drop for Guard {
    fn drop(&mut self) {
        let _ = self.process.terminate(&self.sha256);
    }
}
async fn setup() -> (Client, String, PathBuf, Value, Guard) {
    let namespace = format!("desktop-test-8d-{}", &nonce().unwrap()[..20]);
    let root = std::env::temp_dir().join(format!("TournamentAI-8d-{}", nonce().unwrap()));
    let c = Client::with_workspace(&namespace, root.clone()).unwrap();
    c.launch_resident(&exe(), "release").await.unwrap();
    let view = c.monitor_observe().await.unwrap().unwrap();
    let guard = Guard {
        process: ControlledProcess::pin(
            view["pid"].as_u64().unwrap() as u32,
            &view["processIdentity"],
        )
        .unwrap(),
        sha256: view["executableSha256"].as_str().unwrap().into(),
    };
    (c, namespace, root, view, guard)
}
fn control(v: &Value, action: &str) -> Control {
    Control {
        instance: v["instance"].as_str().unwrap().into(),
        workspace_id: v["workspaceId"].as_str().unwrap().into(),
        action: action.into(),
        arguments: Value::Null,
    }
}
fn suspend(pid: u32) {
    unsafe {
        let h = OpenProcess(PROCESS_SUSPEND_RESUME, 0, pid);
        assert!(!h.is_null());
        assert_eq!(NtSuspendProcess(h), 0);
        windows_sys::Win32::Foundation::CloseHandle(h);
    }
}
#[test]
fn phase8d_native_pause_restart_and_bound_identity() {
    rt().block_on(async {
        let (c, namespace, root, view, _guard) = setup().await;
        assert_eq!(view["dispatchPaused"], true);
        assert!(!view.as_object().unwrap().contains_key("operations"));
        assert!(!view.as_object().unwrap().contains_key("problems"));
        assert!(view["ownerSettings"]["logicalProcessors"].as_u64().unwrap() > 0);
        assert!(c.monitor_control(control(&view, "cancel")).await.is_err());
        let start = Instant::now();
        c.monitor_control(control(&view, "resume")).await.unwrap();
        assert!(start.elapsed() < Duration::from_secs(1));
        let v = c.monitor_observe().await.unwrap().unwrap();
        assert_eq!(v["dispatchPaused"], false);
        let mut wrong = control(&v, "stop_now");
        wrong.workspace_id = "f".repeat(64);
        assert!(c.monitor_control(wrong).await.is_err());
        assert!(c.monitor_observe().await.unwrap().is_some());
        let before = Instant::now();
        let stopped = c.monitor_control(control(&v, "shutdown")).await.unwrap();
        assert_eq!(stopped["terminated"], true);
        assert!(before.elapsed() < Duration::from_secs(15));
        c.launch_resident(&exe(), "release").await.unwrap();
        let next = c.monitor_observe().await.unwrap().unwrap();
        assert_eq!(next["dispatchPaused"], true);
        assert_ne!(next["instance"], v["instance"]);
        assert!(c.monitor_control(control(&v, "stop_now")).await.is_err());
        assert!(c.monitor_observe().await.unwrap().is_some());
        c.monitor_control(control(&next, "resume")).await.unwrap();
        // A controlled crash uses the exact child handle, never a PID selected by name.
        c.monitor_control(control(&next, "stop_now")).await.unwrap();
        let restarted = Client::with_workspace(&namespace, root).unwrap();
        restarted.launch_resident(&exe(), "release").await.unwrap();
        let final_view = restarted.monitor_observe().await.unwrap().unwrap();
        assert_eq!(final_view["dispatchPaused"], true);
        restarted
            .monitor_control(control(&final_view, "shutdown"))
            .await
            .unwrap();
    });
}
#[test]
fn phase8d_ten_second_fallback_terminates_an_unresponsive_runtime() {
    rt().block_on(async {
        let (c, _, _, view, _guard) = setup().await;
        suspend(view["pid"].as_u64().unwrap() as u32);
        let start = Instant::now();
        let result = c.monitor_control(control(&view, "shutdown")).await.unwrap();
        assert_eq!(result["forced"], true);
        assert!(start.elapsed() >= Duration::from_secs(10));
        assert!(start.elapsed() < Duration::from_secs(15));
    });
}
#[test]
fn phase8d_emergency_bypasses_a_pending_shutdown_and_ignores_unrelated_processes() {
    rt().block_on(async {
        let (c, _, _, view, _guard) = setup().await;
        let mut bad = view["processIdentity"].clone();
        bad["created"] = json!(0);
        assert!(ControlledProcess::pin(view["pid"].as_u64().unwrap() as u32, &bad).is_err());
        assert!(
            ControlledProcess::pin(std::process::id(), &current_process_identity().unwrap())
                .is_err()
        );
        suspend(view["pid"].as_u64().unwrap() as u32);
        let start = Instant::now();
        let shutdown = async { c.monitor_control(control(&view, "shutdown")).await };
        let emergency = async {
            tokio::time::sleep(Duration::from_millis(100)).await;
            c.monitor_control(control(&view, "stop_now")).await
        };
        let (a, b) = tokio::join!(shutdown, emergency);
        assert_eq!(a.unwrap()["terminated"], true);
        assert_eq!(b.unwrap()["terminated"], true);
        assert!(start.elapsed() < Duration::from_secs(5));
    });
}
#[test]
fn phase8d_unclean_exit_starts_paused_without_requiring_a_pause_write() {
    rt().block_on(async {
        let (c, namespace, root, view, _guard) = setup().await;
        c.monitor_control(control(&view, "resume")).await.unwrap();
        // The owned handle creates a separate runtime; normal owner intent has no role
        // in this abrupt termination, so the running marker must supply recovery.
        c.monitor_control(control(&view, "shutdown")).await.unwrap();
        let child =
            spawn_engine_with_residency(&exe(), Some(&namespace), Some(&root), true).unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        let view = loop {
            if let Ok(Some(v)) = c.monitor_observe().await {
                break v;
            }
            assert!(Instant::now() < deadline);
            tokio::time::sleep(Duration::from_millis(20)).await;
        };
        c.monitor_control(control(&view, "resume")).await.unwrap();
        child.terminate().unwrap();
        c.launch_resident(&exe(), "release").await.unwrap();
        let v = c.monitor_observe().await.unwrap().unwrap();
        assert_eq!(v["dispatchPaused"], true);
        assert_eq!(v["ownerSettings"]["recovery"], "unclean_exit");
        c.monitor_control(control(&v, "shutdown")).await.unwrap();
    });
}
