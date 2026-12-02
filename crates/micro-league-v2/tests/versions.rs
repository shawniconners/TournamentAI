use serde_json::{json, Value};
use std::sync::Arc;
use tournamentai_micro_league_v2::*;

#[test]
fn new_version_changes_only_explicit_tags_and_provenance_for_short_rallies() {
    for fixture in [
        include_str!("../../../tests/reference-fixtures/micro-v2-1-cycle.json"),
        include_str!("../../../tests/reference-fixtures/micro-v2-3-cycles.json"),
        include_str!("../../../tests/reference-fixtures/micro-v2-diverse-3-cycles.json"),
    ] {
        let f: Value = serde_json::from_str(fixture).unwrap();
        let input = Arc::new(MicroInput::from_value(f["input"].clone()).unwrap());
        let mut old = MicroEngine::new(input.clone()).unwrap();
        let mut new = MicroEngine::new_versioned(input.clone(), ScientificVersion::V8).unwrap();
        for _ in 0..input.config().cycles {
            old.cycle().unwrap();
            new.cycle().unwrap();
        }
        let old = old.finish(0.).unwrap().to_value();
        let mut new = new.finish(0.).unwrap().to_value();
        assert_eq!(canonical(&old), canonical(&f["result"]));
        assert_eq!(new["engineVersion"], CURRENT_ENGINE_VERSION);
        assert_eq!(new["tennisVersion"], CURRENT_TENNIS_VERSION);
        assert_ne!(new["provenanceFingerprint"], old["provenanceFingerprint"]);
        new.as_object_mut().unwrap().remove("engineVersion");
        new.as_object_mut().unwrap().remove("tennisVersion");
        new["provenanceFingerprint"] = old["provenanceFingerprint"].clone();
        assert_eq!(new, old);
    }
}
#[test]
fn version_tuple_and_wide_shot_totals_are_exact() {
    assert_eq!(
        ScientificVersion::from_result(&json!({})),
        Ok(ScientificVersion::LegacyV7)
    );
    for v in [
        json!({"engineVersion":"tai-engine-v8"}),
        json!({"engineVersion":"tai-engine-v8","tennisVersion":"tai-tennis-v8"}),
    ] {
        assert!(ScientificVersion::from_result(&v).is_err());
    }
    let totals = Totals {
        shots: u128::from(u64::MAX) + 1,
        ..Totals::default()
    };
    assert_eq!(
        serde_json::to_value(totals).unwrap()["shots"],
        "18446744073709551616"
    );
    assert_eq!(
        serde_json::to_value(Totals {
            shots: 9_007_199_254_740_992,
            ..Totals::default()
        })
        .unwrap()["shots"],
        "9007199254740992"
    );
    assert_eq!(
        serde_json::to_value(Totals {
            shots: 42,
            ..Totals::default()
        })
        .unwrap()["shots"],
        42
    );
}
