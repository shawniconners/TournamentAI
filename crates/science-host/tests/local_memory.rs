#![cfg(feature = "alloc-count")]
use serde_json::{json, Value};
use tournamentai_science_host::{allocation, core::Host, digest, local_input};
#[test]
fn cached_input_run_has_bounded_retained_state_for_1000_cycles() {
    let vectors: Vec<Value> = serde_json::from_slice(
        &std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/target/step28-vectors.json"
        ))
        .unwrap(),
    )
    .unwrap();
    let v = &vectors[0];
    let mut cfg = v["config"].clone();
    cfg["cycles"] = json!(1000);
    let bytes = local_input::encode(
        v["snapshotId"].as_str().unwrap(),
        &cfg,
        v["manifest"].as_str().unwrap().as_bytes(),
        v["practice"].as_str().unwrap().as_bytes(),
        v["championship"].as_str().unwrap().as_bytes(),
    )
    .unwrap();
    let h = Host::new().unwrap();
    h.reserve("local-memory", bytes.len(), &digest(&bytes))
        .unwrap();
    h.prepared_job(local_input::admit(&bytes));
    drop(bytes);
    drop(vectors);
    let baseline = allocation::snapshot().live;
    allocation::reset_peak();
    h.start("local-memory").unwrap();
    let mut samples = [(0u64, 0usize); 128];
    let mut count = 0;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while h.active() {
        assert!(std::time::Instant::now() < deadline);
        if count < samples.len() {
            let s = h.state.lock().unwrap();
            samples[count] = (
                s.progress.map_or(0, |p| p.completed),
                allocation::snapshot().live.saturating_sub(baseline),
            );
            count += 1;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    h.join();
    assert_eq!(h.snapshot()["state"], "completed");
    let peak = allocation::snapshot().peak.saturating_sub(baseline);
    assert!(peak < 128 * 1024, "bounded live allocations {peak}");
    {
        let s = h.state.lock().unwrap();
        assert!(s.input.is_none());
        assert!(s.result.is_some());
        assert!(s.details.is_some());
        assert!(!s.active);
        assert_eq!(s.progress.unwrap().completed, 1000);
    }
    println!(
        "Local input memory evidence: {}",
        json!({"profile":if cfg!(debug_assertions){"debug"}else{"release"},"cycles":1000,"additionalPeakLiveBytes":peak,"retainedChampions":1,"retainedHistory":0,"samples":samples[..count].iter().map(|(cycle,live)|json!({"completed":cycle,"additionalLiveBytes":live})).collect::<Vec<_>>()})
    );
    drop(h);
    assert!(allocation::snapshot().live <= baseline + 4096);
}
