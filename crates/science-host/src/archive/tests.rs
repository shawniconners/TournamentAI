use super::*;
use crate::manager::{BatchSpec, JobSpec};
use tournamentai_micro_league_v2::{MicroEngine, ScientificVersion};
#[test]
fn orphan_registration_obeys_quota_even_when_bytes_already_exist() {
    let archive = Archive::open(root()).unwrap();
    let bytes = b"unregistered synthetic artifact";
    let hash = digest(bytes);
    let path = archive.path(&hash).unwrap();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
    archive.set_limit(1).unwrap();
    {
        let db = archive.db.lock().unwrap();
        assert_eq!(
            archive.put(&db, bytes, "test-artifact"),
            Err("insufficient_storage")
        );
        assert_eq!(
            db.query_row("SELECT COUNT(*) FROM artifacts", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            0
        );
    }
    archive.set_limit(0).unwrap();
    {
        let db = archive.db.lock().unwrap();
        assert_eq!(archive.put(&db, bytes, "test-artifact").unwrap(), hash);
    }
    archive.set_limit(bytes.len() as u64).unwrap();
    let db = archive.db.lock().unwrap();
    assert_eq!(archive.put(&db, bytes, "test-artifact").unwrap(), hash);
}
fn root() -> PathBuf {
    std::env::temp_dir().join(format!("TournamentAI-phase3-unit-{}", uid().unwrap()))
}
fn input() -> Vec<u8> {
    let value: Value = serde_json::from_str(include_str!(
        "../../../../tests/reference-fixtures/micro-v2-1-cycle.json"
    ))
    .unwrap();
    package::encode(value["input"].clone())
}
type Submission = (BatchSpec, Vec<u8>, Vec<(String, Vec<u8>)>, Vec<u8>);
#[test]
fn workspace_location_rejects_source_aliases_without_creating_research_files() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let name = format!("forbidden-phase3-{}", uid().unwrap());
    let forbidden = source.join(&name);
    let alias = PathBuf::from(
        forbidden
            .to_string_lossy()
            .replace('\\', "/")
            .to_uppercase(),
    );
    assert!(matches!(
        Archive::open(alias),
        Err("workspace_inside_source_repository")
    ));
    assert!(!forbidden.exists());
    assert!(inside(
        Path::new("C:/RESEARCH/child"),
        Path::new("c:\\research")
    ));
    assert!(!inside(
        Path::new("C:/research-other"),
        Path::new("c:\\research")
    ));
}
#[test]
fn failed_restore_is_terminal_and_keeps_partial_destination_unusable() {
    let mut archive = Archive::open(root()).unwrap();
    let backup = root();
    let partial = root();
    archive.backup("valid-source", &backup).unwrap();
    Arc::get_mut(&mut archive).unwrap().fault = Some("error:before_restore_copy".into());
    assert_eq!(
        archive
            .restore("failed-copy", &backup, &partial)
            .unwrap_err(),
        "injected_publication_failure"
    );
    let operation = archive.operation("restore:failed-copy").unwrap();
    assert_eq!(operation["state"], "failed");
    assert_eq!(
        operation["outcome"]["error"],
        "injected_publication_failure"
    );
    assert!(partial.join(".restoring").is_file());
    assert!(Archive::open(partial.clone()).is_err());
    Arc::get_mut(&mut archive).unwrap().fault = None;
    assert_eq!(
        archive
            .restore("failed-copy", &backup, &partial)
            .unwrap_err(),
        "maintenance_interrupted_use_new_request"
    );
    assert_eq!(
        archive.restore("explicit-retry", &backup, &root()).unwrap()["restored"],
        true
    );
}
#[test]
fn paused_cancellation_releases_reservations_without_executing_or_deleting_research() {
    let path = root();
    let archive = Archive::open(path.clone()).unwrap();
    let (spec, body, metadata, _) = submission();
    let attempt = archive
        .accept_batch(&spec, &body, &digest(&body), 1, &metadata)
        .unwrap()
        .jobs[0]
        .attempt
        .clone();
    drop(archive);
    let archive = Archive::open(path).unwrap();
    assert_eq!(archive.attempt(&attempt).unwrap()["state"], "paused");
    assert!(matches!(
        archive.activate(&"r".repeat(58), &attempt, false),
        Err("request_identity")
    ));
    let used: i64 = archive
        .db
        .lock()
        .unwrap()
        .query_row("SELECT SUM(bytes) FROM artifacts", [], |r| r.get(0))
        .unwrap();
    assert_eq!(
        archive.set_limit(used as u64 + 1).unwrap_err(),
        "storage_limit_below_reservations"
    );
    let outcome = archive.cancel_paused(&attempt).unwrap();
    assert_eq!(outcome["state"], "stopped");
    assert_eq!(archive.cancel_paused(&attempt).unwrap(), outcome);
    assert!(archive.attempt(&attempt).unwrap()["championId"].is_null());
    assert_eq!(
        archive.list(0, None, 100).unwrap()["attempts"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    archive.set_limit(used as u64 + 1).unwrap();
    assert_eq!(archive.verify().unwrap()["complete"], true);
}
fn submission() -> Submission {
    let body = input();
    let prepared = package::admit_job(&body).unwrap();
    let mut metadata = prepared.input.run_metadata();
    ScientificVersion::V8.label(&mut metadata);
    let spec = BatchSpec {
        batch: "unit-batch".into(),
        jobs: vec![JobSpec {
            id: "unit-job".into(),
            seed: metadata["config"]["seed"].as_str().unwrap().into(),
            cycles: 1,
        }],
    };
    let mut engine = MicroEngine::new_versioned(prepared.input, ScientificVersion::V8).unwrap();
    engine.cycle().unwrap();
    let result = serde_json::to_vec(&engine.finish(0.).unwrap().to_value()).unwrap();
    (
        spec,
        body,
        vec![("unit-job".into(), encoded(&metadata).unwrap())],
        result,
    )
}
#[test]
fn completed_research_and_request_identity_survive_restart_and_memory_release() {
    let path = root();
    let archive = Archive::open(path.clone()).unwrap();
    let (spec, body, metadata, result) = submission();
    let commitment = digest(&body);
    let accepted = archive
        .accept_batch(&spec, &body, &commitment, 1, &metadata)
        .unwrap();
    let attempt = accepted.jobs[0].attempt.clone();
    archive.state(&attempt, "running", None).unwrap();
    archive.complete(&attempt, &result).unwrap();
    let info = archive.attempt(&attempt).unwrap();
    let champion = info["championId"].as_str().unwrap().to_string();
    assert_eq!(archive.result(&attempt).unwrap(), result);
    assert_eq!(
        archive.champion(&champion).unwrap()["player"],
        parse(&result).unwrap()["champion"]
    );
    drop(archive);
    let restored = Archive::open(path).unwrap();
    assert_eq!(restored.result(&attempt).unwrap(), result);
    assert!(
        restored
            .accept_batch(&spec, &body, &commitment, 1, &metadata)
            .unwrap()
            .replay
    );
    assert!(matches!(
        restored.accept_batch(&spec, &body, &digest(b"conflict"), 1, &metadata),
        Err("request_conflict")
    ));
    assert_eq!(
        restored.list(0, None, 100).unwrap()["attempts"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}
#[test]
fn interrupted_running_and_paused_unstarted_are_distinct_and_retry_is_explicit() {
    let path = root();
    let archive = Archive::open(path.clone()).unwrap();
    let (spec, body, metadata, _) = submission();
    let accepted = archive
        .accept_batch(&spec, &body, &digest(&body), 1, &metadata)
        .unwrap();
    let first = accepted.jobs[0].attempt.clone();
    archive.state(&first, "running", None).unwrap();
    drop(archive);
    let archive = Archive::open(path.clone()).unwrap();
    assert_eq!(archive.attempt(&first).unwrap()["state"], "interrupted");
    let retry = archive.activate("retry-one", &first, true).unwrap();
    assert_ne!(retry.attempt, first);
    assert_eq!(retry.league, accepted.jobs[0].league);
    assert!(archive.activate("retry-one", &first, true).unwrap().replay);
    assert_eq!(archive.attempt(&first).unwrap()["state"], "interrupted");
    let second = retry.attempt;
    drop(archive);
    let archive = Archive::open(path).unwrap();
    assert_eq!(archive.attempt(&second).unwrap()["state"], "paused");
    let resumed = archive.activate("resume-one", &second, false).unwrap();
    assert_eq!(resumed.attempt, second);
}
#[test]
fn acceptance_failure_has_no_accepted_attempt_and_identical_retry_can_succeed() {
    let path = root();
    let archive =
        Archive::open_with_fault(path.clone(), Some("error:before_acceptance_commit".into()))
            .unwrap();
    let (spec, body, metadata, _) = submission();
    assert!(archive
        .accept_batch(&spec, &body, &digest(&body), 1, &metadata)
        .is_err());
    assert!(archive.list(0, None, 100).unwrap()["attempts"]
        .as_array()
        .unwrap()
        .is_empty());
    drop(archive);
    let archive = Archive::open(path).unwrap();
    assert!(
        !archive
            .accept_batch(&spec, &body, &digest(&body), 1, &metadata)
            .unwrap()
            .replay
    );
}
#[test]
fn publication_failure_never_claims_completed_champion() {
    let path = root();
    let archive =
        Archive::open_with_fault(path.clone(), Some("error:before_completion_commit".into()))
            .unwrap();
    let (spec, body, metadata, result) = submission();
    let attempt = archive
        .accept_batch(&spec, &body, &digest(&body), 1, &metadata)
        .unwrap()
        .jobs[0]
        .attempt
        .clone();
    archive.state(&attempt, "running", None).unwrap();
    assert!(archive.complete(&attempt, &result).is_err());
    assert_eq!(archive.attempt(&attempt).unwrap()["state"], "running");
    assert!(archive.result(&attempt).is_err());
    drop(archive);
    let archive = Archive::open(path).unwrap();
    assert_eq!(archive.attempt(&attempt).unwrap()["state"], "interrupted");
    assert!(archive.attempt(&attempt).unwrap()["championId"].is_null());
}
#[test]
fn corruption_missing_artifacts_and_insufficient_space_are_explicit() {
    let path = root();
    let archive = Archive::open(path).unwrap();
    archive.set_limit(1).unwrap();
    let (spec, body, metadata, result) = submission();
    assert!(matches!(
        archive.accept_batch(&spec, &body, &digest(&body), 1, &metadata),
        Err("insufficient_storage")
    ));
    archive.set_limit(0).unwrap();
    let attempt = archive
        .accept_batch(&spec, &body, &digest(&body), 1, &metadata)
        .unwrap()
        .jobs[0]
        .attempt
        .clone();
    archive.state(&attempt, "running", None).unwrap();
    archive.complete(&attempt, &result).unwrap();
    let hash = archive.attempt(&attempt).unwrap()["resultHash"]
        .as_str()
        .unwrap()
        .to_string();
    let target = archive.path(&hash).unwrap();
    std::fs::write(&target, b"corrupted").unwrap();
    assert_eq!(archive.result(&attempt).unwrap_err(), "artifact_corrupt");
    assert_eq!(archive.verify().unwrap()["complete"], false);
    std::fs::remove_file(target).unwrap();
    assert_eq!(archive.result(&attempt).unwrap_err(), "artifact_missing");
}
#[test]
fn unsupported_catalog_schema_is_refused_without_catalog_writes() {
    let path = root();
    let archive = Archive::open(path.clone()).unwrap();
    archive
        .db
        .lock()
        .unwrap()
        .execute_batch("PRAGMA user_version=999;")
        .unwrap();
    drop(archive);
    let before = std::fs::read(path.join("catalog.sqlite")).unwrap();
    assert!(matches!(
        Archive::open(path.clone()),
        Err("unsupported_storage_schema")
    ));
    assert_eq!(std::fs::read(path.join("catalog.sqlite")).unwrap(), before);
}
#[test]
fn disk_full_during_acceptance_and_completion_never_reports_a_false_result() {
    let path = root();
    let (spec, body, metadata, result) = submission();
    let archive = Archive::open_with_fault(path.clone(), Some("disk_full".into())).unwrap();
    assert!(matches!(
        archive.accept_batch(&spec, &body, &digest(&body), 1, &metadata),
        Err("insufficient_storage")
    ));
    assert!(archive.list(0, None, 100).unwrap()["attempts"]
        .as_array()
        .unwrap()
        .is_empty());
    drop(archive);
    let mut archive = Archive::open(path.clone()).unwrap();
    let attempt = archive
        .accept_batch(&spec, &body, &digest(&body), 1, &metadata)
        .unwrap()
        .jobs[0]
        .attempt
        .clone();
    archive.state(&attempt, "running", None).unwrap();
    Arc::get_mut(&mut archive).unwrap().fault = Some("disk_full".into());
    assert_eq!(
        archive.complete(&attempt, &result).unwrap_err(),
        "insufficient_storage"
    );
    assert!(archive.attempt(&attempt).unwrap()["championId"].is_null());
    drop(archive);
    assert_eq!(
        Archive::open(path).unwrap().attempt(&attempt).unwrap()["state"],
        "interrupted"
    );
}
#[test]
fn corrupt_backup_and_partial_restore_cannot_be_opened_as_valid_research() {
    let archive = Archive::open(root()).unwrap();
    let backup = root();
    let destination = root();
    archive.backup("complete-backup", &backup).unwrap();
    std::fs::write(backup.join("catalog.sqlite"), b"corrupt").unwrap();
    assert!(archive
        .restore("bad-restore", &backup, &destination)
        .is_err());
    assert!(!destination.exists());
    let partial = root();
    std::fs::create_dir_all(&partial).unwrap();
    std::fs::write(partial.join(".restoring"), b"incomplete").unwrap();
    assert!(Archive::open(partial).is_err());
    assert!(Archive::open(backup).is_err());
}
#[test]
fn consistent_backup_restore_relocation_and_exclusive_identity_ownership() {
    let path = root();
    let backup = root();
    let relocated = root();
    let archive = Archive::open(path.clone()).unwrap();
    let id = archive.id.clone();
    assert!(Archive::open(path).is_err());
    let (spec, body, metadata, result) = submission();
    let attempt = archive
        .accept_batch(&spec, &body, &digest(&body), 1, &metadata)
        .unwrap()
        .jobs[0]
        .attempt
        .clone();
    archive.state(&attempt, "running", None).unwrap();
    archive.complete(&attempt, &result).unwrap();
    let receipt = archive.backup("backup-one", &backup).unwrap();
    assert_eq!(archive.backup("backup-one", &backup).unwrap(), receipt);
    archive.restore("restore-one", &backup, &relocated).unwrap();
    assert!(matches!(
        Archive::open(relocated.clone()),
        Err("workspace_identity_owned")
    ));
    drop(archive);
    let relocated = Archive::open(relocated).unwrap();
    assert_eq!(relocated.id, id);
    assert_eq!(relocated.result(&attempt).unwrap(), result);
    assert_eq!(relocated.verify().unwrap()["complete"], true);
}
#[test]
fn authority_transaction_paused_funding_and_retry_are_durable() {
    use crate::research::{Authority, PublicOperation};
    let path = root();
    let archive = Archive::open(path.clone()).unwrap();
    let (spec, body, metadata, _) = submission();
    let policy = Authority {
        grant_id: "10000000-0000-0000-0000-000000000001".into(),
        max_attempts: 1,
        max_cycle_units: 1,
        max_cycles_per_league: 1,
        max_leagues_per_experiment: 1,
        max_workers: 1,
        max_code_lines: 100,
        max_constants: 100,
        max_variables: 100,
        max_diversity_passes: 100,
    };
    archive.set_authority(&policy).unwrap();
    let op = PublicOperation::new(
        "20000000-0000-0000-0000-000000000001",
        "tournamentai_experiment_submit",
        &json!({"test":1}),
    )
    .unwrap();
    let accepted = archive
        .accept_batch_public(&spec, &body, &digest(&body), 1, &metadata, &op)
        .unwrap();
    let attempt = accepted.jobs[0].attempt.clone();
    assert_eq!(archive.authority_info().unwrap()["attemptsUsed"], 1);
    assert_eq!(archive.authority_info().unwrap()["cycleUnitsUsed"], 1);
    assert!(
        archive
            .accept_batch_public(&spec, &body, &digest(&body), 8, &metadata, &op)
            .unwrap()
            .replay
    );
    drop(archive);
    let archive = Archive::open(path).unwrap();
    assert_eq!(archive.attempt(&attempt).unwrap()["state"], "paused");
    let mut revoked = policy.clone();
    revoked.grant_id = "10000000-0000-0000-0000-000000000002".into();
    revoked.max_attempts = 0;
    revoked.max_cycle_units = 0;
    archive.set_authority(&revoked).unwrap();
    let activate = PublicOperation::new(
        "30000000-0000-0000-0000-000000000001",
        "tournamentai_attempt_recover",
        &json!({"action":"start_paused"}),
    )
    .unwrap();
    archive
        .activate_public("funded-start", &attempt, false, 1, Some(&activate))
        .unwrap();
    assert_eq!(archive.authority_info().unwrap()["attemptsUsed"], 0);
    archive.state(&attempt, "stopped", None).unwrap();
    assert!(matches!(
        archive.activate_public("new-retry", &attempt, true, 1, None),
        Err("authority_exhausted")
    ));
    assert_eq!(
        archive.list(0, None, 100).unwrap()["attempts"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert!(archive.public_lookup(&op).unwrap().is_some());
    assert!(matches!(
        archive.set_authority(&policy),
        Err("grant_already_used")
    ));
}
#[test]
fn failed_admission_rolls_back_budget_and_legacy_paused_work_requires_funding() {
    use crate::research::{Authority, PublicOperation};
    let path = root();
    let mut archive = Archive::open(path.clone()).unwrap();
    let (spec, body, metadata, _) = submission();
    let policy = Authority {
        grant_id: "10000000-0000-0000-0000-000000000003".into(),
        max_attempts: 1,
        max_cycle_units: 1,
        max_cycles_per_league: 1,
        max_leagues_per_experiment: 1,
        max_workers: 1,
        max_code_lines: 100,
        max_constants: 100,
        max_variables: 100,
        max_diversity_passes: 100,
    };
    archive.set_authority(&policy).unwrap();
    Arc::get_mut(&mut archive).unwrap().fault = Some("error:before_acceptance_commit".into());
    let op = PublicOperation::new(
        "20000000-0000-0000-0000-000000000003",
        "tournamentai_experiment_submit",
        &json!({"test":3}),
    )
    .unwrap();
    assert!(archive
        .accept_batch_public(&spec, &body, &digest(&body), 1, &metadata, &op)
        .is_err());
    assert_eq!(archive.authority_info().unwrap()["attemptsUsed"], 0);
    assert!(archive.public_lookup(&op).unwrap().is_none());
    assert!(archive.list(0, None, 100).unwrap()["attempts"]
        .as_array()
        .unwrap()
        .is_empty());
    Arc::get_mut(&mut archive).unwrap().fault = None;
    archive
        .accept_batch_public(&spec, &body, &digest(&body), 1, &metadata, &op)
        .unwrap();
    assert_eq!(archive.authority_info().unwrap()["attemptsUsed"], 1);
    drop(archive);
    let archive = Archive::open(root()).unwrap();
    let accepted = archive
        .accept_batch(&spec, &body, &digest(&body), 1, &metadata)
        .unwrap();
    let attempt = accepted.jobs[0].attempt.clone();
    let path = archive.root.clone();
    drop(archive);
    let archive = Archive::open(path).unwrap();
    let mut zero = policy.clone();
    zero.max_attempts = 0;
    zero.max_cycle_units = 0;
    archive.set_authority(&zero).unwrap();
    assert!(matches!(
        archive.activate_public("unfunded", &attempt, false, 1, None),
        Err("authority_exhausted")
    ));
    assert_eq!(archive.attempt(&attempt).unwrap()["state"], "paused");
    let mut funded = policy;
    funded.grant_id = "10000000-0000-0000-0000-000000000004".into();
    archive.set_authority(&funded).unwrap();
    archive
        .activate_public("funded", &attempt, false, 1, None)
        .unwrap();
    assert_eq!(archive.authority_info().unwrap()["cycleUnitsUsed"], 1);
}
#[test]
fn explicit_migration_refuses_unknown_headers_and_is_idempotent_when_current() {
    let path = root();
    let archive = Archive::open(path.clone()).unwrap();
    drop(archive);
    let original = std::fs::read(path.join("workspace.json")).unwrap();
    assert_eq!(
        Archive::migrate(path.clone()).unwrap()["alreadyCurrent"],
        true
    );
    assert_eq!(
        std::fs::read(path.join("workspace.json")).unwrap(),
        original
    );
    let mut invalid: Value = parse(&original).unwrap();
    invalid["workspaceFormat"] = json!(123);
    let invalid = encoded(&invalid).unwrap();
    std::fs::write(path.join("workspace.json"), &invalid).unwrap();
    assert!(matches!(
        Archive::migrate(path.clone()),
        Err("workspace_header")
    ));
    assert_eq!(std::fs::read(path.join("workspace.json")).unwrap(), invalid);
}
