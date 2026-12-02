#![cfg(feature = "alloc-count")]
use serde_json::{json, Value};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tournamentai_science_host::{
    allocation,
    core::{Host, Phase},
    digest, package,
};
#[test]
fn actual_host_worker_has_bounded_live_allocations_for_1000_cycles() {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/reference-fixtures/micro-v2-1-cycle.json"
    ))
    .unwrap();
    let mut raw = fixture["input"].clone();
    raw["config"]["cycles"] = json!(1000);
    let body = package::encode(raw);
    let input = package::admit(&body).unwrap();
    drop(body);
    let host = Host::new().unwrap();
    host.reserve("memory", 1, &digest(b"x")).unwrap();
    host.prepared(Ok(input));
    let baseline = allocation::snapshot().live;
    allocation::reset_peak();
    host.start("memory").unwrap();
    let mut samples = [(0u64, 0usize); 256];
    let mut count = 0;
    let start = Instant::now();
    loop {
        let (phase, completed) = {
            let s = host.state.lock().unwrap();
            (s.phase, s.progress.map_or(0, |p| p.completed))
        };
        let live = allocation::snapshot().live;
        if count < samples.len() {
            samples[count] = (completed, live.saturating_sub(baseline));
            count += 1;
        }
        assert_ne!(phase, Phase::Failed);
        assert!(start.elapsed() < Duration::from_secs(60));
        if phase == Phase::Completed {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    host.join();
    let peak = allocation::snapshot().peak.saturating_sub(baseline);
    assert!(
        peak < 128 * 1024,
        "bounded host/worker peak exceeded: {peak}"
    );
    {
        let s = host.state.lock().unwrap();
        assert_eq!(s.progress.unwrap().completed, 1000);
        assert!(!s.active);
        assert!(s.input.is_none());
        assert!(s.result.is_some());
        assert!(Arc::strong_count(s.result.as_ref().unwrap()) == 1);
    }
    drop(host);
    let after = allocation::snapshot().live;
    assert!(after <= baseline + 4096, "unexpected retained host state");
    println!(
        "Host memory evidence: {}",
        json!({"cycles":1000,"profile":if cfg!(debug_assertions){"debug"}else{"release"},"additionalPeakLiveBytes":peak,"retainedHistory":0,"samples":samples[..count].iter().map(|(c,b)|json!({"completed":c,"additionalLiveBytes":b})).collect::<Vec<_>>(),"afterDropVsPreparedBaseline":after as i64-baseline as i64})
    );
}
