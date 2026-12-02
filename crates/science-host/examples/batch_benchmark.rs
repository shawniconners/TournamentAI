//! Synthetic-only measurement driver; never connects to the user's host.
use serde_json::{json, Value};
use std::{
    io::{self, Read},
    sync::Arc,
    time::{Duration, Instant},
};
use tournamentai_micro_league_v2::{canonical, MicroInput};
use tournamentai_science_host::{
    allocation, digest,
    manager::{BatchSpec, JobSpec, Manager},
};
#[cfg(windows)]
fn memory() -> Value {
    use windows_sys::Win32::System::{
        ProcessStatus::{
            K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
        },
        Threading::GetCurrentProcess,
    };
    // Safety: initialized buffer of the documented size and current-process pseudo-handle.
    unsafe {
        let mut c: PROCESS_MEMORY_COUNTERS_EX = std::mem::zeroed();
        c.cb = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        assert_ne!(
            K32GetProcessMemoryInfo(
                GetCurrentProcess(),
                (&mut c as *mut PROCESS_MEMORY_COUNTERS_EX).cast::<PROCESS_MEMORY_COUNTERS>(),
                c.cb
            ),
            0
        );
        json!({"workingSetBytes":c.WorkingSetSize,"peakWorkingSetBytes":c.PeakWorkingSetSize,"privateCommitBytes":c.PrivateUsage})
    }
}
fn main() {
    let mut b = String::new();
    io::stdin().read_to_string(&mut b).unwrap();
    let q: Value = serde_json::from_str(&b).unwrap();
    let workers = q["workers"].as_u64().unwrap() as usize;
    let cycles = q["cycles"].as_u64().unwrap();
    let input = Arc::new(MicroInput::from_value(q["input"].clone()).unwrap());
    let variant = input
        .with_run("00000000000000000000000000000001", cycles)
        .unwrap();
    assert!(variant.shares_stages_with(&input));
    drop(variant);
    let m = Manager::new().unwrap();
    m.configure(workers).unwrap();
    let mut jobs: Vec<_> = (0..6)
        .map(|i| JobSpec {
            id: format!("job-{i}"),
            seed: format!("{i:032x}"),
            cycles,
        })
        .collect();
    if q["reverse"] == true {
        jobs.reverse();
    }
    let baseline = allocation::snapshot().live;
    allocation::reset_peak();
    let start = Instant::now();
    m.submit(
        BatchSpec {
            batch: "benchmark".into(),
            jobs: jobs.clone(),
        },
        input,
        "synthetic",
    )
    .unwrap();
    let mut samples = [(0u64, 0usize); 128];
    let mut count = 0;
    loop {
        let done = jobs
            .iter()
            .filter(|j| m.status(&j.id).unwrap()["state"] == "completed")
            .count();
        if count < samples.len() {
            samples[count] = (
                start.elapsed().as_millis() as u64,
                allocation::snapshot().live,
            );
            count += 1;
        }
        if done == jobs.len() {
            break;
        }
        for j in &jobs {
            assert_ne!(m.status(&j.id).unwrap()["state"], "failed");
        }
        assert!(start.elapsed() < Duration::from_secs(180));
        std::thread::sleep(Duration::from_millis(q["pollMs"].as_u64().unwrap_or(10)));
    }
    let elapsed = start.elapsed().as_secs_f64();
    let allocations = allocation::snapshot();
    let os = memory();
    let manager = m.snapshot();
    let mut results = Vec::new();
    let (mut matches, mut points, mut shots) = (0, 0, 0);
    for j in &jobs {
        let (body, _) = m.result(&j.id).unwrap();
        let v: Value = serde_json::from_slice(&body).unwrap();
        matches += v["matches"].as_u64().unwrap();
        points += v["points"].as_u64().unwrap();
        shots += v["shots"].as_u64().unwrap();
        results.push(json!({"id":j.id,"seed":j.seed,"config":v["config"],"canonicalSha256":digest(canonical(&v).as_bytes()),"championFingerprint":v["championFingerprint"],"provenanceFingerprint":v["provenanceFingerprint"],"matches":v["matches"],"points":v["points"],"shots":v["shots"]}));
        m.release(&j.id).unwrap();
    }
    let released = m.snapshot();
    assert_eq!(released["jobs"], json!([]));
    assert_eq!(released["retainedResults"], 0);
    drop(m);
    println!(
        "{}",
        json!({"workers":workers,"cyclesPerLeague":cycles,"shape":q["input"]["config"]["shape"],"seconds":elapsed,"cyclesPerSecond":cycles as f64*6./elapsed,"matchesPerSecond":matches as f64/elapsed,"pointsPerSecond":points as f64/elapsed,"shotsPerSecond":shots as f64/elapsed,"matches":matches,"points":points,"shots":shots,"immutableStagesShared":true,"manager":manager,"osMemory":os,"allocations":{"baselineLiveBytes":baseline,"peakLiveBytes":allocations.peak,"retainedWithResultsBytes":allocations.live,"afterReleaseAndManagerDropBytes":allocation::snapshot().live,"samples":samples[..count]},"results":results})
    );
}
