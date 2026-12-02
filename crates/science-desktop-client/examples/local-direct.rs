//! Synthetic test-cache direct execution oracle. Never reads production cache paths.
use serde_json::Value;
use std::path::PathBuf;
use tournamentai_micro_league_v2::{MicroEngine, ScientificVersion};
use tournamentai_science_host::{digest, local_input};
fn main() {
    let args: Vec<_> = std::env::args().collect();
    let dir = PathBuf::from(args.get(1).expect("synthetic cache path"));
    assert!(
        dir.components().any(|p| p
            .as_os_str()
            .to_string_lossy()
            .starts_with("ballhopper-mock-cache-desktop-test-")),
        "synthetic cache only"
    );
    let config: Value = serde_json::from_str(args.get(2).expect("config JSON")).unwrap();
    let m = std::fs::read(dir.join("manifest.json")).unwrap();
    let p = std::fs::read(dir.join("practice.json")).unwrap();
    let c = std::fs::read(dir.join("championship.json")).unwrap();
    let bytes = local_input::encode(&digest(&m), &config, &m, &p, &c).unwrap();
    let input = local_input::admit(&bytes).unwrap().input;
    let cycles = input.config().cycles;
    // This oracle targets current desktop execution, not historical replay.
    let mut e = MicroEngine::new_versioned(input, ScientificVersion::V8).unwrap();
    for _ in 0..cycles {
        e.cycle().unwrap();
    }
    println!("{}", e.finish(0.).unwrap().to_value());
}
