//! Synthetic streaming/archival capacity measurement, not a remote-source test.
use serde_json::{json, Value};
use std::{collections::BTreeMap, io::Read, time::Instant};
use tournamentai_science_host::{
    acquisition::{
        self,
        worker::{Engine, Input, Response, Transport},
    },
    archive::Archive,
    research::PublicOperation,
};
struct Generated {
    remaining: u64,
    position: u64,
}
impl Read for Generated {
    fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
        let n = b.len().min(self.remaining as usize);
        b[..n].fill(b'1');
        let label = format!("{:016}", self.position);
        let prefix = n.min(label.len());
        b[..prefix].copy_from_slice(&label.as_bytes()[..prefix]);
        self.remaining -= n as u64;
        self.position += n as u64;
        Ok(n)
    }
}
struct Source(u64);
impl Transport for Source {
    fn get(
        &mut self,
        _: &acquisition::Url,
        _: &acquisition::Grant,
        _: Option<&acquisition::vault::Secret>,
    ) -> acquisition::Result<Response> {
        Ok(Response {
            status: 200,
            headers: BTreeMap::from([("content-type".into(), "text/csv".into())]),
            body: Box::new(Generated {
                remaining: self.0,
                position: 0,
            }),
            peer: "synthetic".into(),
        })
    }
}
fn main() {
    let mib: u64 = std::env::args().nth(1).unwrap().parse().unwrap();
    assert!([16, 128, 256].contains(&mib));
    let bytes = mib * 1024 * 1024;
    let directory = std::env::temp_dir().join(format!(
        "TournamentAI-acquisition-capacity-{}-{mib}",
        std::process::id()
    ));
    let a = Archive::open(directory.clone()).unwrap();
    let grant:acquisition::Grant=serde_json::from_value(json!({"grantId":"synthetic-capacity","sourceId":"capacity","routes":[{"origin":"https://synthetic.example","pathPrefix":"/","queryParameters":[]}],"limits":{"maxBytesPerAttempt":bytes,"maxSnapshotBytes":bytes}})).unwrap();
    a.acquisition_grant(&grant).unwrap();
    let d:acquisition::Definition=serde_json::from_value(json!({"version":acquisition::VERSION,"sourceId":"capacity","title":"Synthetic identity-body capacity only","url":"https://synthetic.example/data","format":{"kind":"csv"},"pagination":{"kind":"none"},"selection":"Generated repeated ASCII bytes; not a scientifically prepared dataset","sourceVintage":"synthetic"})).unwrap();
    let check = a.acquisition_check(&d).unwrap();
    let op = PublicOperation::new(
        "00000000-0000-4000-8000-000000000001",
        "tournamentai_acquisition_submit",
        &json!({"syntheticMiB":mib}),
    )
    .unwrap();
    let job = a
        .acquisition_admit(&op, &d, check["checkDigest"].as_str().unwrap())
        .unwrap();
    a.acquisition_running(&job).unwrap();
    let stage = a.acquisition_stage(&job.id).unwrap();
    std::fs::create_dir(&stage).unwrap();
    let began = Instant::now();
    let outcome = Engine::new(
        Input {
            protocol: 1,
            definition: d,
            grant,
            directory: stage.clone(),
            credential: None,
        },
        Source(bytes),
    )
    .unwrap()
    .execute();
    assert!(outcome["error"].is_null());
    let manifest: Value =
        serde_json::from_slice(&std::fs::read(stage.join("manifest.json")).unwrap()).unwrap();
    assert_eq!(manifest["complete"], true);
    a.acquisition_finish(
        &job,
        Some(manifest),
        json!({"scope":"synthetic in-process driver"}),
        None,
    )
    .unwrap();
    let attempt = a.acquisition_attempt(&job.id).unwrap();
    assert_eq!(attempt["result"]["bytes"], bytes);
    let storage = a.storage_info().unwrap();
    assert_eq!(a.verify().unwrap()["complete"], true);
    #[cfg(windows)]
    let peak = unsafe {
        use windows_sys::Win32::System::{ProcessStatus::*, Threading::*};
        let mut m: PROCESS_MEMORY_COUNTERS_EX = std::mem::zeroed();
        m.cb = std::mem::size_of_val(&m) as u32;
        assert_ne!(
            GetProcessMemoryInfo(
                GetCurrentProcess(),
                (&mut m as *mut PROCESS_MEMORY_COUNTERS_EX).cast(),
                m.cb
            ),
            0
        );
        json!({"peakWorkingSetBytes":m.PeakWorkingSetSize,"privateBytesAtEnd":m.PrivateUsage})
    };
    #[cfg(not(windows))]
    let peak = Value::Null;
    println!(
        "{}",
        json!({"event":"capacity","synthetic":true,"networkTest":false,"containedWorkerTest":false,"inputMiB":mib,"inputBytes":bytes,"elapsedMs":began.elapsed().as_millis(),"memory":peak,"storage":storage,"scope":"fixed streaming adapter plus runtime archival; includes driver, source preservation and SQLite, excludes HTTP/TLS and clients","workspace":directory,"attempt":attempt})
    );
}
