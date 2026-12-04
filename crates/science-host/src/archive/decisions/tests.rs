use super::*;
use crate::manager::{BatchSpec, JobSpec};
use tournamentai_micro_league_v2::{MicroEngine, ScientificVersion};

fn root() -> PathBuf {
    std::env::temp_dir().join(format!("TournamentAI-8c-{}", uid().unwrap()))
}
fn args(a: &Archive) -> Value {
    json!({"workspaceId":a.id,"operationId":"10000000-0000-4000-8000-000000000001","intent":"Compare matched seeds — 科学", "basis":"Observed uncertainty; <script>untrusted()</script>","rationale":"Use the same immutable inputs.","originReference":"opaque:conversation/42"})
}
fn record(a: &Archive, v: &Value) -> Value {
    let op = PublicOperation::new(
        v["operationId"].as_str().unwrap(),
        "tournamentai_decision_record",
        v,
    )
    .unwrap();
    a.decision_record(&op, &serde_json::from_value(v.clone()).unwrap())
        .unwrap()
}
fn op(n: u64, decision: Option<&str>) -> PublicOperation {
    PublicOperation::new(
        &format!("20000000-0000-4000-8000-{n:012x}"),
        "tournamentai_experiment_submit",
        &json!({"decisionId":decision,"science":"unchanged"}),
    )
    .unwrap()
}

#[test]
fn decisions_replay_concurrently_and_preserve_opaque_text_after_restart() {
    let path = root();
    let a = Archive::open(path.clone()).unwrap();
    let v = args(&a);
    let threads = (0..8)
        .map(|_| {
            let a = a.clone();
            let v = v.clone();
            std::thread::spawn(move || record(&a, &v))
        })
        .collect::<Vec<_>>();
    let records = threads
        .into_iter()
        .map(|t| t.join().unwrap())
        .collect::<Vec<_>>();
    let id = records[0]["decisionId"].as_str().unwrap();
    assert!(package::valid_digest(id));
    assert!(records
        .iter()
        .all(|r| r["decision"] == records[0]["decision"]));
    let d = a.decision_get(id).unwrap();
    assert_eq!(d["intent"], v["intent"]);
    assert_eq!(d["basis"], v["basis"]);
    assert_eq!(d["originReference"], v["originReference"]);
    assert!(d["createdAt"].as_str().unwrap().ends_with('Z'));
    let mut changed = v.clone();
    changed["rationale"] = json!("different");
    let conflict = PublicOperation::new(
        v["operationId"].as_str().unwrap(),
        "tournamentai_decision_record",
        &changed,
    )
    .unwrap();
    assert_eq!(
        a.decision_record(&conflict, &serde_json::from_value(changed).unwrap())
            .err()
            .unwrap(),
        "request_conflict"
    );
    let db = a.db.lock().unwrap();
    assert_eq!(
        db.query_row("SELECT count(*) FROM decisions", [], |r| r.get::<_, u64>(0))
            .unwrap(),
        1
    );
    assert!(db
        .execute("UPDATE decisions SET intent='changed'", [])
        .is_err());
    assert!(db.execute("DELETE FROM decisions", []).is_err());
    drop(db);
    let id = id.to_string();
    drop(a);
    let reopened = Archive::open(path).unwrap();
    assert_eq!(reopened.decision_get(&id).unwrap(), d);
    assert_eq!(record(&reopened, &v)["decisionId"], id);
}

#[test]
fn decisions_bounds_optional_origin_and_strict_schema() {
    let a = Archive::open(root()).unwrap();
    let mut v = args(&a);
    v.as_object_mut().unwrap().remove("originReference");
    assert!(record(&a, &v)["decision"]["originReference"].is_null());
    let mut q: DecisionRecord = serde_json::from_value(v.clone()).unwrap();
    q.intent = " ".into();
    assert!(q.validate().is_err());
    q.intent = "x".repeat(2000);
    assert!(q.validate().is_ok());
    q.intent = "é".repeat(1001);
    assert!(q.validate().is_err());
    q.intent = "valid".into();
    q.origin_reference = Some("x".repeat(1001));
    assert!(q.validate().is_err());
    q.origin_reference = None;
    q.intent = "\u{0001}".repeat(2000);
    assert!(q.validate().is_err());
    v["createdAt"] = json!("caller supplied");
    assert!(serde_json::from_value::<DecisionRecord>(v).is_err());
    assert!(PublicOperation::new(
        "20000000-0000-4000-8000-000000000001",
        "test",
        &json!({"decisionId":"bad"})
    )
    .is_err());
}

#[test]
fn decisions_associations_are_optional_many_to_one_and_transactional() {
    let a = Archive::open(root()).unwrap();
    let r = record(&a, &args(&a));
    let id = r["decisionId"].as_str().unwrap();
    for n in 1..=3 {
        let op = op(n, if n == 3 { None } else { Some(id) });
        a.control_commit(&op, "no-attempt", None, &json!({"test":n}))
            .unwrap();
        assert_eq!(
            a.public_get(&op.id).unwrap()["decisionId"],
            json!(op.decision_id)
        );
    }
    let other = Archive::open(root()).unwrap();
    let foreign = op(4, Some(id));
    assert_eq!(
        other.public_lookup(&foreign).unwrap_err(),
        "unknown_decision"
    );
    assert_eq!(
        other
            .control_commit(&foreign, "no-attempt", None, &json!({}))
            .unwrap_err(),
        "unknown_decision"
    );
    assert_eq!(
        other.public_get(&foreign.id).unwrap_err(),
        "unknown_operation"
    );
    assert_eq!(
        a.db.lock()
            .unwrap()
            .query_row(
                "SELECT count(*) FROM operations WHERE decision_id=?1",
                [id],
                |r| r.get::<_, u64>(0)
            )
            .unwrap(),
        2
    );
    assert_eq!(
        a.public_lookup(&op(1, None)).unwrap_err(),
        "request_conflict"
    );
    let backup = root();
    a.backup("decisions-backup", &backup).unwrap();
    let restored = root();
    a.restore("decisions-restore", &backup, &restored).unwrap();
    // Restored copy has the original workspace identity; release its owner first.
    let expected = a.decision_get(id).unwrap();
    let id = id.to_string();
    drop(a);
    let restored = Archive::open(restored).unwrap();
    assert_eq!(restored.decision_get(&id).unwrap(), expected);
    assert_eq!(
        restored.public_get(&op(1, Some(&id)).id).unwrap()["decisionId"],
        id
    );
    assert_eq!(restored.verify().unwrap()["complete"], true);
}

fn trial(a: &Archive, op: &PublicOperation) -> (Vec<u8>, Value) {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../../../tests/reference-fixtures/micro-v2-1-cycle.json"
    ))
    .unwrap();
    let body = package::encode(fixture["input"].clone());
    let prepared = package::admit_job(&body).unwrap();
    let mut metadata = prepared.input.run_metadata();
    ScientificVersion::V8.label(&mut metadata);
    let spec = BatchSpec {
        batch: "same-batch".into(),
        jobs: vec![JobSpec {
            id: "same-job".into(),
            seed: metadata["config"]["seed"].as_str().unwrap().into(),
            cycles: 1,
        }],
    };
    let accepted = a
        .accept_batch_public(
            &spec,
            &body,
            &digest(&body),
            1,
            &[("same-job".into(), encoded(&metadata).unwrap())],
            op,
        )
        .unwrap();
    let attempt = &accepted.jobs[0].attempt;
    let mut engine = MicroEngine::new_versioned(prepared.input, ScientificVersion::V8).unwrap();
    engine.cycle().unwrap();
    // Operational elapsed time is fixed for an exact full-result byte comparison.
    let bytes = serde_json::to_vec(&engine.finish(0.).unwrap().to_value()).unwrap();
    a.state(attempt, "running", None).unwrap();
    a.complete(attempt, &bytes).unwrap();
    (a.result(attempt).unwrap(), a.attempt(attempt).unwrap())
}
#[test]
fn decisions_do_not_change_full_scientific_results_or_identity() {
    let plain = Archive::open(root()).unwrap();
    let explained = Archive::open(root()).unwrap();
    let r = record(&explained, &args(&explained));
    let id = r["decisionId"].as_str().unwrap();
    let (raw, p) = trial(&plain, &op(1, None));
    let (associated, e) = trial(&explained, &op(1, Some(id)));
    assert_eq!(raw, associated);
    assert_eq!(p["inputHash"], e["inputHash"]);
    assert_eq!(p["setupHash"], e["setupHash"]);
    let result = parse(&raw).unwrap();
    assert!(result["championFingerprint"].is_string());
    assert!(result["provenanceFingerprint"].is_string());
    // The association is operational metadata, independently retrievable.
    assert!(plain.public_get(&op(1, None).id).unwrap()["decisionId"].is_null());
    assert_eq!(
        explained.public_get(&op(1, Some(id)).id).unwrap()["decisionId"],
        id
    );
    let host = crate::core::Host::with_archive(Some(explained.clone())).unwrap();
    let access = crate::research::Access {
        workspace_path: explained.root.to_string_lossy().into(),
    };
    let cancel = json!({"workspaceId":explained.id,"operationId":"50000000-0000-4000-8000-000000000001","attemptId":e["attemptId"],"decisionId":id});
    let receipt = host
        .research(&access, "tournamentai_attempt_cancel", &cancel)
        .unwrap();
    assert_eq!(receipt["data"]["state"], "completed");
    assert_eq!(receipt["data"]["decisionId"], id);
    assert_eq!(
        explained.result(e["attemptId"].as_str().unwrap()).unwrap(),
        associated
    );
}

#[test]
fn decisions_fresh_workspace_refusal_preserves_existing_files() {
    let path = root();
    drop(Archive::open(path.clone()).unwrap());
    let db = Connection::open(path.join("catalog.sqlite")).unwrap();
    db.execute_batch("PRAGMA user_version=7;").unwrap();
    drop(db);
    let header = std::fs::read(path.join("workspace.json")).unwrap();
    let bytes = std::fs::read(path.join("catalog.sqlite")).unwrap();
    let error = Archive::open(path.clone()).err().unwrap();
    assert!(error.starts_with("fresh_workspace_required"));
    assert_eq!(std::fs::read(path.join("workspace.json")).unwrap(), header);
    assert_eq!(std::fs::read(path.join("catalog.sqlite")).unwrap(), bytes);
}

#[test]
fn decisions_preparation_admission_and_retry_use_the_fresh_schema() {
    let a = Archive::open(root()).unwrap();
    let r = record(&a, &args(&a));
    let decision = r["decisionId"].as_str().unwrap();
    // Internal controlled fixture registration, never a user-facing local import.
    let bytes = b"date,value\n2000-01-01,1\n";
    let snapshot = digest(bytes);
    let db = a.db.lock().unwrap();
    let body = a.put(&db, bytes, "raw-response-body").unwrap();
    let manifest = a
        .put(
            &db,
            &encoded(
                &json!({"publicFileFormat":"csv","parts":[{"sha256":body,"bytes":bytes.len()}]}),
            )
            .unwrap(),
            "raw-snapshot-manifest",
        )
        .unwrap();
    db.execute(
        "INSERT INTO raw_snapshots(id,manifest_hash,bytes,filename) VALUES(?1,?2,?3,'fixture.csv')",
        params![snapshot, manifest, bytes.len()],
    )
    .unwrap();
    drop(db);
    let define = json!({"workspaceId":a.id,"operationId":"30000000-0000-4000-8000-000000000001","action":"study","snapshotId":snapshot,"definition":{"title":"fixture","goal":"check the schema","researchUse":"exploratory"},"decisionId":decision});
    let op = PublicOperation::new(
        define["operationId"].as_str().unwrap(),
        "tournamentai_preparation_define",
        &define,
    )
    .unwrap();
    let study = a
        .preparation_define(&op, &serde_json::from_value(define.clone()).unwrap())
        .unwrap();
    let check: crate::preparation::Check = serde_json::from_value(
        json!({"workspaceId":a.id,"studyId":study["studyId"],"task":"structure","options":{}}),
    )
    .unwrap();
    let checked = a.preparation_check(&check).unwrap();
    let unknown = op_with_kind(2, Some(&"e".repeat(64)), "tournamentai_preparation_execute");
    assert_eq!(
        a.preparation_admit(&unknown, &check, checked["checkDigest"].as_str().unwrap())
            .err()
            .unwrap(),
        "unknown_decision"
    );
    assert_eq!(
        a.db.lock()
            .unwrap()
            .query_row("SELECT count(*) FROM preparation_attempts", [], |r| r
                .get::<_, u64>(0))
            .unwrap(),
        0
    );
    let execute = op_with_kind(3, Some(decision), "tournamentai_preparation_execute");
    let job = a
        .preparation_admit(&execute, &check, checked["checkDigest"].as_str().unwrap())
        .unwrap();
    assert_eq!(
        a.preparation_attempt(&job.id).unwrap()["decisionId"],
        decision
    );
    a.preparation_state(&job.id, "interrupted").unwrap();
    let retry = op_with_kind(4, None, "tournamentai_attempt_recover");
    let retried = a.preparation_recover(&retry, &job.id, "retry").unwrap();
    assert_ne!(retried.id, job.id);
    assert_eq!(retried.arguments, job.arguments);
    assert!(a.preparation_attempt(&retried.id).unwrap()["decisionId"].is_null());
    assert_eq!(a.public_get(&execute.id).unwrap()["decisionId"], decision);
    assert!(a.public_get(&retry.id).unwrap()["decisionId"].is_null());
}
fn op_with_kind(n: u64, id: Option<&str>, kind: &str) -> PublicOperation {
    PublicOperation::new(
        &format!("40000000-0000-4000-8000-{n:012x}"),
        kind,
        &json!({"decisionId":id}),
    )
    .unwrap()
}
