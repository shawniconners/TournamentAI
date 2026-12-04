use super::*;
fn fixture() -> (Arc<Archive>, Job) {
    let a = Archive::open(
        std::env::temp_dir().join(format!("TournamentAI-public-file-{}", uid().unwrap())),
    )
    .unwrap();
    let d:Definition=serde_json::from_value(json!({"version":acquisition::VERSION,"url":"https://example.com/data.csv?private-query=never-echo","format":"csv"})).unwrap();
    let op = PublicOperation::new(
        "10000000-0000-4000-8000-000000000001",
        "tournamentai_acquisition_submit",
        &json!({"definition":d}),
    )
    .unwrap();
    let job = a.acquisition_admit(&op, &d).unwrap();
    assert_eq!(a.public_lookup(&op).unwrap().unwrap()["attemptId"], job.id);
    (a, job)
}
fn stage(a: &Archive, j: &Job, bytes: &[u8]) -> Value {
    a.acquisition_running(j).unwrap();
    let dir = a.acquisition_stage(&j.id).unwrap();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("body.bin"), bytes).unwrap();
    json!({"version":acquisition::VERSION,"complete":true,"bytes":bytes.len(),"sha256":digest(bytes),"body":"body.bin","sourceUrl":j.definition.url,"finalUrl":j.definition.url,"bodyCompletedAtUnixMs":12345})
}
#[test]
fn whole_file_snapshot_preserves_exact_bytes_private_provenance_and_time() {
    let (a, j) = fixture();
    let bytes = b"date,value\r\n2025-01-01,1\r\n";
    let m = stage(&a, &j, bytes);
    a.acquisition_finish(&j, Some(m.clone()), json!({}), None)
        .unwrap();
    let result = a.acquisition_attempt(&j.id).unwrap();
    assert_eq!(result["state"], "completed");
    assert_eq!(result["result"]["acquiredAt"], 12345);
    assert!(!result.to_string().contains("private-query"));
    let provenance = result["result"]["privateProvenanceArtifact"]
        .as_str()
        .unwrap();
    assert_eq!(parse(&a.read_hash(provenance).unwrap()).unwrap(), m);
    let db = a.db.lock().unwrap();
    let hash: String = db
        .query_row(
            "SELECT manifest_hash FROM raw_snapshots WHERE id=?1",
            [digest(bytes)],
            |r| r.get(0),
        )
        .unwrap();
    drop(db);
    let body = parse(&a.read_hash(&hash).unwrap()).unwrap();
    let mut restored = Vec::new();
    for chunk in body["chunks"].as_array().unwrap() {
        restored.extend(a.read_hash(chunk["sha256"].as_str().unwrap()).unwrap());
    }
    assert_eq!(restored, bytes);
    assert_eq!(a.verify().unwrap()["complete"], true);
}
#[test]
fn source_headers_counters_and_body_values_never_become_public_metadata() {
    let (a, j) = fixture();
    let bytes = b"date,value\n2025-01-01,NEVER_DISCLOSE_CANARY\n";
    let mut manifest = stage(&a, &j, bytes);
    manifest["responseHeaders"] = json!({"etag":"NEVER_DISCLOSE_CANARY","x-source-counter":734128});
    manifest["sourceCounter"] = json!(734128);
    a.acquisition_finish(&j, Some(manifest), json!({}), None)
        .unwrap();
    let public = a.acquisition_attempt(&j.id).unwrap();
    let text = public.to_string();
    assert!(
        !text.contains("NEVER_DISCLOSE_CANARY")
            && !text.contains("sourceCounter")
            && !text.contains("private-query")
    );
    let provenance = public["result"]["privateProvenanceArtifact"]
        .as_str()
        .unwrap();
    assert_eq!(
        a.artifact_chunk(provenance, 0, 1024).unwrap_err(),
        "artifact_access_denied"
    );
    assert_eq!(
        a.artifact_chunk(&digest(bytes), 0, 1024).unwrap_err(),
        "artifact_access_denied"
    );
}
#[test]
fn cancellation_and_incomplete_transfers_never_publish_ready_snapshots() {
    for cancel in [false, true] {
        let (a, j) = fixture();
        let m = stage(&a, &j, b"partial");
        if cancel {
            let op = PublicOperation::new(
                "10000000-0000-4000-8000-000000000002",
                "tournamentai_acquisition_control",
                &json!({"cancel":j.id}),
            )
            .unwrap();
            a.acquisition_control(&op, &j.id, "cancel").unwrap();
        }
        a.acquisition_finish(
            &j,
            Some(m),
            json!({}),
            if cancel {
                None
            } else {
                Some("acquisition_body_interrupted")
            },
        )
        .unwrap();
        assert_eq!(
            a.acquisition_attempt(&j.id).unwrap()["state"],
            if cancel { "stopped" } else { "failed" }
        );
        let db = a.db.lock().unwrap();
        assert_eq!(
            db.query_row("SELECT COUNT(*) FROM raw_snapshots", [], |r| r
                .get::<_, u64>(0))
                .unwrap(),
            0
        );
        assert_eq!(
            db.query_row("SELECT COUNT(*) FROM acquisition_responses", [], |r| r
                .get::<_, u64>(0))
                .unwrap(),
            1
        );
    }
}

#[test]
fn pending_queue_is_a_simultaneous_bound_not_a_lifetime_allowance() {
    let (a, first) = fixture();
    for i in 2..=8 {
        let op = PublicOperation::new(
            &format!("10000000-0000-4000-8000-{i:012}"),
            "tournamentai_acquisition_submit",
            &json!({"test":i}),
        )
        .unwrap();
        a.acquisition_admit(&op, &first.definition).unwrap();
    }
    let op = PublicOperation::new(
        "10000000-0000-4000-8000-000000000009",
        "tournamentai_acquisition_submit",
        &json!({"test":9}),
    )
    .unwrap();
    assert!(matches!(
        a.acquisition_admit(&op, &first.definition),
        Err("acquisition_queue_full")
    ));
    let cancel = PublicOperation::new(
        "10000000-0000-4000-8000-000000000010",
        "tournamentai_acquisition_control",
        &json!({"test":10}),
    )
    .unwrap();
    a.acquisition_control(&cancel, &first.id, "cancel").unwrap();
    a.acquisition_admit(&op, &first.definition).unwrap();
    let db = a.db.lock().unwrap();
    assert_eq!(
        db.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='acquisition_grants'",
            [],
            |r| r.get::<_, u64>(0)
        )
        .unwrap(),
        0
    );
}

#[test]
fn later_download_cannot_reinterpret_an_immutable_snapshot() {
    let (a, first) = fixture();
    let bytes = b"date,value\n2025-01-01,1\n";
    let manifest = stage(&a, &first, bytes);
    a.acquisition_finish(&first, Some(manifest), json!({}), None)
        .unwrap();
    let mut definition = first.definition.clone();
    definition.format = acquisition::Format::Tsv;
    let op = PublicOperation::new(
        "10000000-0000-4000-8000-000000000022",
        "tournamentai_acquisition_submit",
        &json!({"test":22}),
    )
    .unwrap();
    let second = a.acquisition_admit(&op, &definition).unwrap();
    let manifest = stage(&a, &second, bytes);
    a.acquisition_finish(&second, Some(manifest), json!({}), None)
        .unwrap();
    assert_eq!(
        a.acquisition_attempt(&second.id).unwrap()["error"],
        "acquisition_snapshot_format_conflict"
    );
    assert_eq!(
        a.preparation_snapshot(&digest(bytes)).unwrap()["publicFileFormat"],
        "csv"
    );
    assert_eq!(
        a.acquisition_attempt(&first.id).unwrap()["state"],
        "completed"
    );
}

#[test]
fn missing_snapshot_format_is_not_relabelled_or_reported_as_ready() {
    let (a, first) = fixture();
    let bytes = b"date,value\n2025-01-01,1\n";
    let manifest = stage(&a, &first, bytes);
    a.acquisition_finish(&first, Some(manifest), json!({}), None)
        .unwrap();
    // Controlled malformed current-workspace fixture, never a compatibility reader.
    {
        let db = a.db.lock().unwrap();
        let hash: String = db
            .query_row(
                "SELECT manifest_hash FROM raw_snapshots WHERE id=?1",
                [digest(bytes)],
                |r| r.get(0),
            )
            .unwrap();
        let mut legacy = parse(&a.read_hash(&hash).unwrap()).unwrap();
        legacy.as_object_mut().unwrap().remove("publicFileFormat");
        let hash = a
            .put(&db, &encoded(&legacy).unwrap(), "raw-manifest-v1")
            .unwrap();
        db.execute(
            "UPDATE raw_snapshots SET manifest_hash=?2 WHERE id=?1",
            params![digest(bytes), hash],
        )
        .unwrap();
    }
    let mut definition = first.definition.clone();
    definition.format = acquisition::Format::JsonRecords;
    let op = PublicOperation::new(
        "10000000-0000-4000-8000-000000000023",
        "tournamentai_acquisition_submit",
        &json!({"test":23}),
    )
    .unwrap();
    let second = a.acquisition_admit(&op, &definition).unwrap();
    let manifest = stage(&a, &second, bytes);
    a.acquisition_finish(&second, Some(manifest), json!({}), None)
        .unwrap();
    assert_eq!(
        a.preparation_snapshot(&digest(bytes)).unwrap_err(),
        "raw_snapshot_format_corrupt"
    );
    let second = a.acquisition_attempt(&second.id).unwrap();
    assert_eq!(second["state"], "failed");
    assert_eq!(second["error"], "acquisition_snapshot_format_conflict");
    assert_eq!(second["result"]["completeTransfer"], false);
    assert_eq!(a.verify().unwrap()["complete"], true);
}
