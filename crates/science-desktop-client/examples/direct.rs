//! Offline comparison helper for the real desktop integration test.
use std::sync::Arc;
use tournamentai_micro_league_v2::{MicroEngine, MicroInput, ScientificVersion};
use tournamentai_science_desktop_client::Preset;
fn main() {
    let preset = match std::env::args().nth(1).as_deref() {
        Some("frozen-one") => Preset::FrozenOne,
        Some("frozen-three") => Preset::FrozenThree,
        Some("frozen-diverse") => Preset::FrozenDiverse,
        Some("large-racket") => Preset::LargeRacket,
        Some("endurance") => Preset::Endurance,
        _ => panic!("synthetic preset required"),
    };
    let input = Arc::new(MicroInput::from_value(preset.input()).unwrap());
    // Compare the current desktop tuple explicitly; new() intentionally remains
    // historical Engine v7 for exact replay and existing reference fixtures.
    let mut engine = MicroEngine::new_versioned(input, ScientificVersion::V8).unwrap();
    for _ in 0..preset.cycles() {
        engine.cycle().unwrap();
    }
    let r = engine.finish(0.).unwrap();
    println!("{}", serde_json::to_string(&r.to_value()).unwrap());
}
