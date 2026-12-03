//! Synthetic catalog fixtures exercise transaction/recovery rules, not evolution.
use super::*;
fn op(n: u64) -> PublicOperation {
    PublicOperation::new(
        &format!("00000000-0000-4000-8000-{n:012}"),
        "tournamentai_evaluation_control",
        &json!({"n":n}),
    )
    .unwrap()
}
fn fixture(state: &str) -> (Arc<Archive>, Job, String) {
    let a = Archive::open(
        std::env::temp_dir().join(format!("TournamentAI-evaluation-unit-{}", uid().unwrap())),
    )
    .unwrap();
    let p = ExecutionLimits::default();
    let db = a.db.lock().unwrap();
    let source = uid().unwrap();
    let raw = a
        .put(&db, b"{\"test\":\"raw-metadata\"}", "raw-manifest-v1")
        .unwrap();
    sql(db.execute(
        "INSERT INTO raw_snapshots(id,manifest_hash,bytes,filename) VALUES(?1,?2,1,'synthetic')",
        params![source, raw],
    ))
    .unwrap();
    let study = uid().unwrap();
    let head = a
        .put(&db, b"{\"test\":\"study\"}", "preparation-study-v2")
        .unwrap();
    sql(db.execute("INSERT INTO preparation_studies(id,snapshot_id,revision,state,head_hash) VALUES(?1,?2,1,'frozen',?3)",params![study,source,head])).unwrap();
    let implementation = a.preserve_current(&db).unwrap();
    let hopper = a
        .put(
            &db,
            b"{\"test\":\"hopper\"}",
            "preparation-hopper-manifest-v2",
        )
        .unwrap();
    sql(db.execute(
        "INSERT INTO preparation_hoppers(id,study_id,implementation_id) VALUES(?1,?2,?3)",
        params![hopper, study, implementation],
    ))
    .unwrap();
    let definition = json!({"workUnits":10,"inputBytesUpperBound":128,"exhibition":{"count":1},"candidates":[{"championId":"synthetic","championFingerprint":"a".repeat(64),"controlsSpecificationHash":"b".repeat(64)}]});
    let evaluation = a
        .put(
            &db,
            scientific_json(&definition).as_bytes(),
            "evaluation-definition-v1",
        )
        .unwrap();
    sql(db.execute(
        "INSERT INTO evaluations(id,hopper_id,snapshot_id,exposure) VALUES(?1,?2,?3,'first-use')",
        params![evaluation, hopper, source],
    ))
    .unwrap();
    let id = uid().unwrap();
    let operation = op(1);
    Archive::public_commit(
        &db,
        &operation,
        &json!({"attemptId":id,"evaluationId":evaluation}),
    )
    .unwrap();
    sql(db.execute("INSERT INTO evaluation_attempts(id,evaluation_id,operation_key,grant_id,policy,implementation_id,state,reserved_bytes,temporary_reserved_bytes) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,128)",params![id,evaluation,operation.key(),Option::<String>::None,serde_json::to_string(&p).unwrap(),implementation,state,RESULT_LIMIT])).unwrap();

    let coverage = a
        .put(&db, b"{\"test\":\"coverage\"}", "preparation-identities-v2")
        .unwrap();
    sql(db.execute(
        "INSERT INTO observation_coverage VALUES(?1,?2)",
        params![source, coverage],
    ))
    .unwrap();
    sql(db.execute("INSERT INTO observation_roles(snapshot_id,stage,origin,content) VALUES(?1,'exhibition','origin-A','content-A')",[&source])).unwrap();
    sql(db.execute(
        "INSERT INTO evaluation_seals VALUES('origin-A',?1,?2)",
        params![evaluation, source],
    ))
    .unwrap();
    drop(db);
    let job = Job {
        id,
        evaluation_id: evaluation,
        limits: p,
        implementation,
    };
    (a, job, source)
}
#[test]
fn subset_reformat_and_revised_target_origins_cannot_reset_exposure() {
    let (a, job, source) = fixture("stopped");
    let db = a.db.lock().unwrap();
    assert_eq!(a.eval_exposure(&db, &source).unwrap(), "exploratory");
    let copy = uid().unwrap();
    let raw = a
        .put(
            &db,
            b"{\"test\":\"different raw bytes\"}",
            "raw-manifest-v1",
        )
        .unwrap();
    sql(db.execute("INSERT INTO raw_snapshots(id,manifest_hash,bytes,filename) VALUES(?1,?2,2,'subset-renamed')",params![copy,raw])).unwrap();
    let coverage = a
        .put(
            &db,
            b"{\"test\":\"copy coverage\"}",
            "preparation-identities-v2",
        )
        .unwrap();
    sql(db.execute(
        "INSERT INTO observation_coverage VALUES(?1,?2)",
        params![copy, coverage],
    ))
    .unwrap();
    sql(db.execute("INSERT INTO observation_roles(snapshot_id,stage,origin,content) VALUES(?1,'practice','origin-A','revised-content')",[&copy])).unwrap();
    assert_eq!(
        a.observation_development(&db, &copy, "practice"),
        Err("evaluation_holdout_protected")
    );
    assert_eq!(
        sql(db.query_row(
            "SELECT COUNT(*) FROM evaluation_seals WHERE evaluation_id=?1",
            [&job.evaluation_id],
            |r| r.get::<_, u64>(0)
        ))
        .unwrap(),
        1
    );
    sql(db.execute(
        "DELETE FROM observation_coverage WHERE snapshot_id=?1",
        [&source],
    ))
    .unwrap();
    assert_eq!(a.eval_exposure(&db, &source).unwrap(), "unknown");
}
#[test]
fn scientific_failure_has_no_partial_result_or_retry_and_retains_the_seal() {
    let (a, job, _) = fixture("running");
    a.evaluation_finish(
        &job,
        Err("evaluation_scientific_failure"),
        json!({"final":true}),
        Some("scientific"),
    )
    .unwrap();
    assert_eq!(
        a.evaluation_attempt(&job.id).unwrap()["resultAvailable"],
        false
    );
    assert!(matches!(
        a.evaluation_control(&op(2), &job.id, "retry"),
        Err("evaluation_recovery_state")
    ));
    let db = a.db.lock().unwrap();
    assert_eq!(
        sql(
            db.query_row("SELECT COUNT(*) FROM evaluation_seals", [], |r| r
                .get::<_, u64>(0))
        )
        .unwrap(),
        1
    );
}
#[test]
fn interrupted_and_paused_recovery_preserve_commitment_without_grants() {
    let (a, job, _) = fixture("queued");
    let root = a.root.clone();
    drop(a);
    let a = Archive::open(root).unwrap();
    assert_eq!(a.evaluation_attempt(&job.id).unwrap()["state"], "paused");

    let activated = a
        .evaluation_control(&op(2), &job.id, "start_paused")
        .unwrap()
        .unwrap();
    assert_eq!(activated.evaluation_id, job.evaluation_id);
    a.evaluation_state(&activated, "running").unwrap();
    let root = a.root.clone();
    drop(a);
    let a = Archive::open(root).unwrap();
    assert_eq!(
        a.evaluation_attempt(&job.id).unwrap()["state"],
        "interrupted"
    );

    let retry = a
        .evaluation_control(&op(4), &job.id, "retry")
        .unwrap()
        .unwrap();
    assert_ne!(retry.id, job.id);
    assert_eq!(retry.evaluation_id, job.evaluation_id);
    assert_eq!(a.evaluation_attempt(&retry.id).unwrap()["retryOf"], job.id);
}
#[test]
fn cancellation_is_durable_and_operation_replay_is_idempotent() {
    let (a, job, _) = fixture("queued");
    let operation = op(2);
    a.evaluation_control(&operation, &job.id, "cancel").unwrap();
    assert_eq!(a.evaluation_attempt(&job.id).unwrap()["state"], "stopped");
    assert_eq!(
        a.public_lookup(&operation).unwrap().unwrap()["attemptId"],
        job.id
    );
    let db = a.db.lock().unwrap();
    assert_eq!(
        sql(db.query_row(
            "SELECT reserved_bytes+temporary_reserved_bytes FROM evaluation_attempts WHERE id=?1",
            [&job.id],
            |r| r.get::<_, u64>(0)
        ))
        .unwrap(),
        0
    );
}
#[test]
fn malformed_or_partial_candidate_output_cannot_be_published() {
    let (a, job, _) = fixture("running");
    let fake = json!({"evaluationId":job.evaluation_id,"candidates":[{}]});
    assert_eq!(
        a.evaluation_finish(&job, Ok(fake), json!({}), None),
        Err("evaluation_result_integrity")
    );
    assert_eq!(
        a.evaluation_attempt(&job.id).unwrap()["resultAvailable"],
        false
    );
}

#[test]
fn evaluation_retains_physical_output_reservations() {
    let (a, _, _) = fixture("queued");
    assert_eq!(
        a.storage_info().unwrap()["reservedEvaluationBytes"],
        RESULT_LIMIT
    );
}

#[test]
fn later_identity_metadata_never_erases_legacy_history_gaps() {
    let (a, _, source) = fixture("stopped");
    let db = a.db.lock().unwrap();
    let old: String = sql(db.query_row(
        "SELECT identity_hash FROM observation_coverage WHERE snapshot_id=?1",
        [&source],
        |r| r.get(0),
    ))
    .unwrap();
    sql(db.execute("INSERT INTO preparation_exposure_state(snapshot_id,roles,source_rows,identity_contract,ranges_hash) VALUES(?1,'{}',1,'legacy',?2)",params![source,old])).unwrap();
    sql(db.execute(
        "DELETE FROM observation_coverage WHERE snapshot_id=?1",
        [&source],
    ))
    .unwrap();
    let identity = json!({"format":"raw-observation-overlap-v1","sourceRows":1,"stages":{"practice":[],"championship":[],"exhibition":[{"origin":"a".repeat(64),"content":"b".repeat(64)}]}});
    let hash = a
        .put(
            &db,
            &encoded(&identity).unwrap(),
            "preparation-identities-v2",
        )
        .unwrap();
    a.record_observation_keys(&db, &source, &hash).unwrap();
    assert_eq!(a.eval_exposure(&db, &source).unwrap(), "unknown");
    a.record_observation_keys(&db, &source, &hash).unwrap();
    assert_eq!(a.eval_exposure(&db, &source).unwrap(), "unknown");
}
