use super::*;
use crate::manager::{BatchSpec, JobSpec};
use tournamentai_micro_league_v2::{MicroEngine, ScientificVersion};
#[test]
fn orphan_registration_verifies_exact_bytes() {
    let archive = Archive::open(root()).unwrap();
    let bytes = b"unregistered synthetic artifact";
    let hash = digest(bytes);
    let path = archive.path(&hash).unwrap();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, bytes).unwrap();
    let db = archive.db.lock().unwrap();
    assert_eq!(archive.put(&db, bytes, "test-artifact").unwrap(), hash);
    drop(db);
    assert_eq!(archive.read_hash(&hash).unwrap(), bytes);
}
fn root() -> PathBuf {
    std::env::temp_dir().join(format!("TournamentAI-phase3-unit-{}", uid().unwrap()))
}

#[test]
fn phase8d_monitor_explanations_and_shutdown_preserve_science_and_unstarted_identity() {
    use crate::research::PublicOperation;
    let path = root();
    let a = Archive::open(path.clone()).unwrap();
    let q = json!({"workspaceId":a.id,"operationId":"60000000-0000-4000-8000-000000000001","intent":"Compare predictions","basis":"<script>untrusted label</script>","rationale":"Use matched inputs"});
    let op = PublicOperation::new(
        q["operationId"].as_str().unwrap(),
        "tournamentai_decision_record",
        &q,
    )
    .unwrap();
    let d = a
        .decision_record(&op, &serde_json::from_value(q).unwrap())
        .unwrap();
    let decision = d["decisionId"].as_str().unwrap();
    let (mut spec, body, metadata, result) = submission();
    let mut accepted = Vec::new();
    for n in 0..3 {
        spec.batch = format!("monitor-test-{n}");
        let op = PublicOperation::new(
            &format!("70000000-0000-4000-8000-{n:012}"),
            "tournamentai_experiment_submit",
            &json!({"decisionId":decision}),
        )
        .unwrap();
        accepted.push(
            a.accept_batch_public(&spec, &body, &digest(&body), 1, &metadata, &op)
                .unwrap()
                .jobs[0]
                .attempt
                .clone(),
        );
    }
    a.state(&accepted[0], "running", None).unwrap();
    a.complete(&accepted[0], &result).unwrap();
    a.state(&accepted[2], "running", None).unwrap();
    let info = a.monitor_detail(&accepted[0]).unwrap();
    assert_eq!(
        info["decision"]["basis"],
        "<script>untrusted label</script>"
    );
    assert_eq!(info["relatedActivities"].as_array().unwrap().len(), 2);
    assert_eq!(
        a.monitor_recent().unwrap()["activities"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    a.shutdown_waiting().unwrap();
    assert_eq!(a.attempt(&accepted[1]).unwrap()["state"], "stopped");
    assert_eq!(a.result(&accepted[0]).unwrap(), result);
    drop(a);
    let a = Archive::open(path).unwrap();
    assert_eq!(a.attempt(&accepted[2]).unwrap()["state"], "interrupted");
    assert_eq!(a.attempt(&accepted[1]).unwrap()["state"], "stopped");
    assert_eq!(a.result(&accepted[0]).unwrap(), result);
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
    let (spec, body, metadata, result) = submission();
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
fn public_operation_replay_and_retry_need_no_grant() {
    use crate::research::PublicOperation;
    let path = root();
    let archive = Archive::open(path.clone()).unwrap();
    let (spec, body, metadata, _) = submission();
    let op = PublicOperation::new(
        "10000000-0000-4000-8000-000000000001",
        "tournamentai_experiment_submit",
        &json!({"test":1}),
    )
    .unwrap();
    let accepted = archive
        .accept_batch_public(&spec, &body, &digest(&body), 1, &metadata, &op)
        .unwrap();
    assert!(
        archive
            .accept_batch_public(&spec, &body, &digest(&body), 8, &metadata, &op)
            .unwrap()
            .replay
    );
    let id = accepted.jobs[0].attempt.clone();
    drop(archive);
    let archive = Archive::open(path).unwrap();
    assert_eq!(archive.attempt(&id).unwrap()["state"], "paused");
    archive
        .activate_public("start", &id, false, 1, None)
        .unwrap();
    archive.state(&id, "interrupted", Some("test")).unwrap();
    let retry = archive
        .activate_public("retry", &id, true, 1, None)
        .unwrap();
    assert_ne!(retry.attempt, id);
    let db = archive.db.lock().unwrap();
    assert_eq!(
        db.query_row("SELECT COUNT(*) FROM attempt_funding", [], |r| r
            .get::<_, u64>(0))
            .unwrap(),
        0
    );
}
#[test]
fn failed_public_admission_rolls_back_operation_and_attempt() {
    use crate::research::PublicOperation;
    let mut archive = Archive::open(root()).unwrap();
    let (spec, body, metadata, _) = submission();
    Arc::get_mut(&mut archive).unwrap().fault = Some("error:before_acceptance_commit".into());
    let op = PublicOperation::new(
        "10000000-0000-4000-8000-000000000002",
        "tournamentai_experiment_submit",
        &json!({"test":2}),
    )
    .unwrap();
    assert!(archive
        .accept_batch_public(&spec, &body, &digest(&body), 1, &metadata, &op)
        .is_err());
    assert!(archive.public_lookup(&op).unwrap().is_none());
    assert!(archive.list(0, None, 100).unwrap()["attempts"]
        .as_array()
        .unwrap()
        .is_empty());
    Arc::get_mut(&mut archive).unwrap().fault = None;
    archive
        .accept_batch_public(&spec, &body, &digest(&body), 1, &metadata, &op)
        .unwrap();
}
