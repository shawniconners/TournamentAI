#![cfg(windows)]
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use tournamentai_science_desktop_client::{monitor::Control, Client};
use tournamentai_science_host::{
    acquisition::{Definition, Format, VERSION},
    archive::Archive,
    digest, nonce,
    research::PublicOperation,
    windows::ControlledProcess,
};
use windows_sys::Win32::{
    Foundation::*,
    System::{Diagnostics::ToolHelp::*, Threading::*},
};
#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtSuspendProcess(handle: HANDLE) -> i32;
}
struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
struct Guard {
    process: ControlledProcess,
    sha: String,
}
impl Drop for Guard {
    fn drop(&mut self) {
        let _ = self.process.terminate(&self.sha);
    }
}
fn exe() -> PathBuf {
    std::env::var_os("TOURNAMENTAI_HOST_EXE")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../target/phase8e/bin/tournamentai-science-host.exe")
        })
}
fn control(v: &Value, action: &str) -> Control {
    Control {
        instance: v["instance"].as_str().unwrap().into(),
        workspace_id: v["workspaceId"].as_str().unwrap().into(),
        action: action.into(),
        arguments: Value::Null,
    }
}
fn seed(root: &Path) -> String {
    // Generated internal verification fixture, never a user-facing import.
    let a = Archive::open(root.to_path_buf()).unwrap();
    let d = Definition {
        version: VERSION.into(),
        url: "https://example.com/controlled-verification.csv".into(),
        format: Format::Csv,
        title: "controlled fixture".into(),
        expected_sha256: None,
    };
    let op = PublicOperation::new(
        "81000000-0000-4000-8000-000000000001",
        "tournamentai_acquisition_submit",
        &json!({"definition":d}),
    )
    .unwrap();
    let job = a.acquisition_admit(&op, &d).unwrap();
    a.acquisition_running(&job).unwrap();
    let mut bytes = String::from("date,value\n");
    for i in 0..200_000 {
        bytes.push_str(&format!("2000-01-01,{i}\n"));
    }
    let dir = a.acquisition_stage(&job.id).unwrap();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("body.bin"), bytes.as_bytes()).unwrap();
    a.acquisition_finish(&job,Some(json!({"version":VERSION,"complete":true,"body":"body.bin","bytes":bytes.len(),"sha256":digest(bytes.as_bytes()),"bodyCompletedAtUnixMs":1})),json!({}),None).unwrap();
    digest(bytes.as_bytes())
}
fn child(parent: u32, node: &Path) -> Option<Handle> {
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return None;
        }
        let _snapshot = Handle(snapshot);
        let mut row: PROCESSENTRY32W = std::mem::zeroed();
        row.dwSize = std::mem::size_of_val(&row) as u32;
        let mut more = Process32FirstW(snapshot, &mut row);
        while more != 0 {
            if row.th32ParentProcessID == parent {
                let h = OpenProcess(
                    PROCESS_SYNCHRONIZE
                        | PROCESS_QUERY_LIMITED_INFORMATION
                        | PROCESS_SUSPEND_RESUME,
                    0,
                    row.th32ProcessID,
                );
                if !h.is_null() {
                    let held = Handle(h);
                    let mut name = [0u16; 32768];
                    let mut size = name.len() as u32;
                    if QueryFullProcessImageNameW(h, 0, name.as_mut_ptr(), &mut size) != 0 {
                        let actual =
                            PathBuf::from(String::from_utf16_lossy(&name[..size as usize]));
                        let mut mask = 0;
                        let mut system = 0;
                        if std::fs::canonicalize(actual).ok() == std::fs::canonicalize(node).ok()
                            && GetProcessAffinityMask(h, &mut mask, &mut system) != 0
                            && mask.count_ones() == 1
                            && WaitForSingleObject(h, 0) == WAIT_TIMEOUT
                            && NtSuspendProcess(h) == 0
                        {
                            return Some(held);
                        }
                    }
                }
            }
            more = Process32NextW(snapshot, &mut row);
        }
        None
    }
}
#[test]
fn real_suspended_preparation_child_obeys_cancel_shutdown_and_emergency() {
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
        for action in ["cancel","shutdown","stop_now"] {
            let root=std::env::temp_dir().join(format!("TournamentAI-8e-worker-{}",nonce().unwrap()));let snapshot=seed(&root);
            let namespace=format!("desktop-test-8e-{}",nonce().unwrap());let c=Client::with_workspace(&namespace,root).unwrap();let host=exe();
            c.launch_resident(&host,"release").await.unwrap();let view=c.monitor_observe().await.unwrap().unwrap();
            let mut _guard=Guard{process:ControlledProcess::pin(view["pid"].as_u64().unwrap() as u32,&view["processIdentity"]).unwrap(),sha:view["executableSha256"].as_str().unwrap().into()};
            c.monitor_control(control(&view,"resume")).await.unwrap();
            let wid=view["workspaceId"].as_str().unwrap();
            let study=c.research("tournamentai_preparation_define",json!({"workspaceId":wid,"operationId":"81000000-0000-4000-8000-000000000002","action":"study","snapshotId":snapshot,"definition":{"title":"worker intervention","goal":"controlled verification","researchUse":"exploratory"}})).await.unwrap()["data"]["studyId"].clone();
            let check=c.research("tournamentai_preparation_check",json!({"workspaceId":wid,"studyId":study,"task":"structure","options":{}})).await.unwrap();
            let accepted=c.research("tournamentai_preparation_execute",json!({"workspaceId":wid,"operationId":"81000000-0000-4000-8000-000000000003","studyId":study,"task":"structure","options":{},"expectedCheckDigest":check["data"]["checkDigest"]})).await.unwrap();
            let attempt=accepted["data"]["attemptId"].clone();let wait=Instant::now();
            let held=loop {if let Some(h)=child(view["pid"].as_u64().unwrap() as u32,&host.parent().unwrap().join("preparation/node.exe")){break h;}assert!(wait.elapsed()<Duration::from_secs(10),"contained worker was not observed");tokio::time::sleep(Duration::from_millis(1)).await;};
            let mut allowed=0;let mut system=0;unsafe{assert_ne!(GetProcessAffinityMask(held.0,&mut allowed,&mut system),0);}assert_eq!(allowed.count_ones(),1);
            let started=Instant::now();
            if action=="cancel" {
                c.research("tournamentai_attempt_cancel",json!({"workspaceId":wid,"operationId":"81000000-0000-4000-8000-000000000004","attemptId":attempt})).await.unwrap();
                assert!(started.elapsed()<Duration::from_secs(1));
            } else {assert_eq!(c.monitor_control(control(&view,action)).await.unwrap()["terminated"],true);}
            while unsafe{WaitForSingleObject(held.0,0)}!=WAIT_OBJECT_0 {assert!(started.elapsed()<Duration::from_secs(if action=="shutdown"{15}else{5}));tokio::time::sleep(Duration::from_millis(5)).await;}
            assert!(started.elapsed()<Duration::from_secs(if action=="shutdown"{15}else{5}));
            if action=="cancel" {
                let deadline=Instant::now()+Duration::from_secs(5);
                loop {let a=c.research("tournamentai_preparation_inspect",json!({"workspaceId":wid,"view":"attempt","id":attempt})).await.unwrap();if a["data"]["state"]=="stopped"{break;}assert!(Instant::now()<deadline);tokio::time::sleep(Duration::from_millis(10)).await;}
                c.monitor_control(control(&view,"shutdown")).await.unwrap();
            }else{
                c.launch_resident(&host,"release").await.unwrap();let next=c.monitor_observe().await.unwrap().unwrap();assert_eq!(next["dispatchPaused"],true);
                _guard=Guard{process:ControlledProcess::pin(next["pid"].as_u64().unwrap() as u32,&next["processIdentity"]).unwrap(),sha:next["executableSha256"].as_str().unwrap().into()};
                let a=c.research("tournamentai_preparation_inspect",json!({"workspaceId":wid,"view":"attempt","id":attempt})).await.unwrap();assert_eq!(a["data"]["state"],if action=="stop_now"{"interrupted"}else{"stopped"});
                c.monitor_control(control(&next,"shutdown")).await.unwrap();
            }
            println!("{action}: suspended real worker exited and durable state verified in {:?}",started.elapsed());
        }
    });
}
