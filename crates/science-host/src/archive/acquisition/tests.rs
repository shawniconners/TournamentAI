use super::*;
fn op(n: u64) -> PublicOperation {
    PublicOperation::new(
        &format!("00000000-0000-4000-8000-{n:012}"),
        "tournamentai_acquisition_submit",
        &json!({"n":n}),
    )
    .unwrap()
}
fn fixture() -> (Arc<Archive>, Definition, Grant) {
    let a = Archive::open(std::env::temp_dir().join(format!(
        "TournamentAI-acquisition-catalog-{}",
        uid().unwrap()
    )))
    .unwrap();
    let d=decode(&json!({"version":acquisition::VERSION,"sourceId":"catalog-unit","title":"Synthetic catalog","url":"https://public.example/data","format":{"kind":"csv"},"pagination":{"kind":"none"},"selection":"fixed","sourceVintage":"synthetic"})).unwrap();
    let p:Grant=decode(&json!({"grantId":"catalog-grant","sourceId":"catalog-unit","routes":[{"origin":"https://public.example","pathPrefix":"/data","queryParameters":[]}],"limits":{"maxBytesPerAttempt":1048576,"maxSnapshotBytes":1048576,"maxRequestsPerAttempt":2,"maxRequests":20,"maxAttempts":10}})).unwrap();
    a.acquisition_grant(&p).unwrap();
    (a, d, p)
}
fn admit(a: &Archive, d: &Definition, n: u64) -> Job {
    let c = a.acquisition_check(d).unwrap();
    a.acquisition_admit(&op(n), d, c["checkDigest"].as_str().unwrap())
        .unwrap()
}
fn stage(a: &Archive, job: &Job, raw: &[u8]) -> Value {
    let dir = a.acquisition_stage(&job.id).unwrap();
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(dir.join("response-000001.bin"), raw).unwrap();
    let p = json!({"filename":"response-000001.bin","sha256":digest(raw),"bytes":raw.len(),"suggestedFilename":"acquired.csv","adapter":"identity-body-v1"});
    json!({"version":acquisition::VERSION,"complete":true,"error":null,"counts":{"requests":1,"receivedBytes":raw.len(),"pages":1,"records":0,"stagedBytes":raw.len()},"projection":p,"responses":[{"filename":"response-000001.bin","sha256":digest(raw),"bytes":raw.len(),"complete":true,"status":200,"origin":"https://public.example","validators":{"etag":"private-opaque-token"}}]})
}
#[test]
fn immutable_admission_finite_charge_and_content_dedup_keep_retrieval_history() {
    let (a, d, p) = fixture();
    let check = a.acquisition_check(&d).unwrap();
    assert_eq!(check["networkRequestsMade"], 0);
    let first = admit(&a, &d, 1);
    assert!(a.public_lookup(&op(1)).unwrap().is_some());
    let mut conflict = p.clone();
    conflict.max_redirects = 1;
    assert_eq!(a.acquisition_grant(&conflict), Err("runtime_busy"));
    let raw = b"date,value\n2000-01-01,1.2\n";
    let m = stage(&a, &first, raw);
    a.acquisition_finish(&first, Some(m), json!({"childCpu100ns":100}), None)
        .unwrap();
    let second = admit(&a, &d, 2);
    let m = stage(&a, &second, raw);
    a.acquisition_finish(&second, Some(m), json!({}), None)
        .unwrap();
    assert_ne!(first.run, second.run);
    assert_eq!(
        a.acquisition_attempt(&first.id).unwrap()["result"]["snapshotId"],
        digest(raw)
    );
    let db = a.db.lock().unwrap();
    assert_eq!(
        db.query_row("SELECT COUNT(*) FROM raw_snapshots", [], |r| r
            .get::<_, u64>(0))
            .unwrap(),
        1
    );
    assert_eq!(
        db.query_row("SELECT COUNT(*) FROM acquisition_runs", [], |r| r
            .get::<_, u64>(0))
            .unwrap(),
        2
    );
    assert_eq!(
        db.query_row("SELECT attempts_used FROM acquisition_grants", [], |r| r
            .get::<_, u64>(0))
            .unwrap(),
        2
    );
    drop(db);
    assert_eq!(
        a.artifact_chunk(&digest(raw), 0, 10),
        Err("artifact_access_denied")
    );
    assert!(!a
        .acquisition_attempt(&first.id)
        .unwrap()
        .to_string()
        .contains("private-opaque-token"));
    let q: Inspect =
        decode(&json!({"workspaceId":a.id,"view":"provenance","id":first.id})).unwrap();
    assert!(!a
        .acquisition_inspect(&q)
        .unwrap()
        .to_string()
        .contains("private-opaque-token"));
    assert_eq!(a.verify().unwrap()["complete"], true);
}
#[test]
fn incomplete_and_cancelled_work_keep_private_bodies_without_a_snapshot() {
    for n in 1..=2 {
        let (a, d, _) = fixture();
        let job = admit(&a, &d, n);
        let mut m = stage(&a, &job, b"partial");
        if n == 1 {
            m["complete"] = json!(false);
            m["error"] = json!("acquisition_body_interrupted");
            m["projection"] = Value::Null;
        } else {
            a.acquisition_control(&op(30), &job.id, "cancel").unwrap();
        }
        a.acquisition_finish(&job, Some(m), json!({"childCpu100ns":52}), None)
            .unwrap();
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
        drop(db);
        assert_eq!(
            a.acquisition_attempt(&job.id).unwrap()["result"]["preparationReady"],
            false
        );
    }
}
#[test]
fn interrupted_archival_is_idempotent_and_retry_keeps_commitment() {
    let (a, d, _) = fixture();
    let job = admit(&a, &d, 1);
    a.acquisition_running(&job).unwrap();
    let _ = stage(&a, &job, b"retained partial response");
    std::fs::write(
        a.acquisition_stage(&job.id).unwrap().join("manifest.json"),
        b"{\"crashedDuringManifestWrite\":",
    )
    .unwrap();
    let root = a.root.clone();
    drop(a);
    let a = Archive::open(root).unwrap();
    assert_eq!(
        a.acquisition_attempt(&job.id).unwrap()["state"],
        "interrupted"
    );
    let path = a
        .acquisition_stage(&job.id)
        .unwrap()
        .join("response-000001.bin");
    let first = a.acquisition_body(&job.id, &path, None).unwrap();
    let before = a.storage_info().unwrap()["reservedAcquisitionBytes"].clone();
    assert_eq!(a.acquisition_body(&job.id, &path, None).unwrap(), first);
    assert_eq!(
        a.storage_info().unwrap()["reservedAcquisitionBytes"],
        before
    );
    let retry = a
        .acquisition_control(&op(2), &job.id, "retry")
        .unwrap()
        .unwrap();
    assert_eq!(retry.run, job.run);
    assert_eq!(retry.retry_of, Some(job.id.clone()));
    assert_eq!(retry.implementation, job.implementation);
    a.acquisition_archive_interrupted(&job.id).unwrap();
    assert!(!path.exists());
    assert_eq!(
        a.acquisition_attempt(&job.id).unwrap()["result"],
        Value::Null
    );
    a.acquisition_control(&op(3), &retry.id, "cancel").unwrap();
    assert_eq!(a.verify().unwrap()["complete"], true);
}
#[test]
fn recovered_paid_queue_requires_compatible_policy_without_second_charge() {
    let (a, d, _) = fixture();
    let job = admit(&a, &d, 1);
    let root = a.root.clone();
    drop(a);
    let a = Archive::open(root).unwrap();
    assert_eq!(a.acquisition_attempt(&job.id).unwrap()["state"], "paused");
    let paid = a
        .acquisition_control(&op(2), &job.id, "start_paused")
        .unwrap()
        .unwrap();
    assert_eq!(paid.id, job.id);
    let db = a.db.lock().unwrap();
    assert_eq!(
        db.query_row("SELECT attempts_used FROM acquisition_grants", [], |r| r
            .get::<_, u64>(0))
            .unwrap(),
        1
    );
}
#[test]
fn source_history_and_predecessors_do_not_replace_raw_identity() {
    let (a, mut d, _) = fixture();
    let first = admit(&a, &d, 1);
    a.acquisition_finish(
        &first,
        None,
        json!({}),
        Some("acquisition_network_or_tls_failed"),
    )
    .unwrap();
    d.predecessor = Some(first.run.clone());
    let second = admit(&a, &d, 2);
    assert_eq!(second.definition.predecessor, Some(first.run));
    assert_ne!(first.id, second.id);
    assert_eq!(a.acquisition_check(&d).unwrap()["networkRequestsMade"], 0);
}
#[test]
fn vault_generations_are_workspace_isolated_and_absent_from_catalog_and_artifacts() {
    let (a, mut d, mut p) = fixture();
    let secret =
        acquisition::vault::Secret::new(format!("synthetic-test-only-{}", uid().unwrap())).unwrap();
    let text = secret.expose_to_worker().to_string();
    let binding = "unit-credential";
    let metadata = a.acquisition_credential(binding, Some(&secret)).unwrap();
    assert!(!metadata.to_string().contains(&text));
    p.grant_id = "credential-grant".into();
    p.credential_binding = Some(binding.into());
    p.credential_origin = Some("https://public.example".into());
    p.authentication = Some(acquisition::Authentication::Bearer);
    a.acquisition_grant(&p).unwrap();
    d.credential_binding = Some(binding.into());
    let job = admit(&a, &d, 1);
    assert_eq!(
        a.acquisition_secret(&job).unwrap().as_deref(),
        Some(text.as_str())
    );
    assert!(acquisition::vault::load(
        &"b".repeat(64),
        &vault_binding(binding, job.credential_generation.as_deref().unwrap())
    )
    .is_err());
    a.acquisition_finish(
        &job,
        None,
        json!({}),
        Some("acquisition_network_or_tls_failed"),
    )
    .unwrap();
    let replacement =
        acquisition::vault::Secret::new("another-synthetic-test-only-secret".into()).unwrap();
    a.acquisition_credential(binding, Some(&replacement))
        .unwrap();
    assert_eq!(
        a.acquisition_secret(&job).unwrap().as_deref(),
        Some(text.as_str())
    );
    a.acquisition_credential(binding, None).unwrap();
    assert!(a.acquisition_secret(&job).is_err());
    let bytes = std::fs::read(a.root.join("catalog.sqlite")).unwrap();
    assert!(!bytes.windows(text.len()).any(|w| w == text.as_bytes()));
    assert!(!format!("{secret:?}").contains(&text));
    assert_eq!(a.verify().unwrap()["complete"], true);
}
#[test]
fn acquisition_manifest_rejects_untrusted_projection_and_diagnostic_text() {
    let (a, d, _) = fixture();
    let job = admit(&a, &d, 1);
    let m = stage(&a, &job, b"x,y\n1,2");
    let mut cases = vec![m.clone(), m.clone(), m];
    cases[0]["projection"]["filename"] = json!("../outside");
    cases[1]["counts"]["receivedBytes"] = json!(0);
    cases[2]["projection"]["adapter"] = json!("unapproved-adapter");
    for bad in cases {
        assert_eq!(
            validate_manifest(&job, &bad),
            Err("acquisition_worker_manifest")
        );
    }
    let bad = json!({"version":acquisition::VERSION,"complete":false,"error":"https://publisher/?token=SECRET","counts":{"requests":1,"receivedBytes":0,"pages":0},"responses":[]});
    assert_eq!(
        validate_manifest(&job, &bad),
        Err("acquisition_worker_manifest")
    );
}

#[test]
fn owner_response_shape_rejects_omitted_pages_and_data_pointers_without_admission() {
    let (a, mut d, mut p) = fixture();
    d.format = acquisition::Format::Json {
        records_pointer: "/data".into(),
    };
    d.pagination = acquisition::Pagination::Page {
        parameter: "page".into(),
        start: 1,
        step: 1,
        total_pages_pointer: "/meta/pages".into(),
    };
    p.grant_id = "pinned-response-grant".into();
    p.routes[0].query_parameters.push("page".into());
    p.request_hint = Some(acquisition::RequestHint {
        url: d.url.clone(),
        query: d.query.clone(),
        format: d.format.clone(),
        pagination: d.pagination.clone(),
        notes: "Owner authorized structure".into(),
    });
    a.acquisition_grant(&p).unwrap();
    assert_eq!(a.acquisition_check(&d).unwrap()["networkRequestsMade"], 0);
    let mut omitted = d.clone();
    omitted.pagination = acquisition::Pagination::None;
    assert_eq!(
        a.acquisition_check(&omitted),
        Err("acquisition_response_contract_not_authorized")
    );
    let mut substituted = d.clone();
    substituted.pagination = acquisition::Pagination::Page {
        parameter: "page".into(),
        start: 1,
        step: 1,
        total_pages_pointer: "/data/0/heldoutValue".into(),
    };
    assert_eq!(
        a.acquisition_check(&substituted),
        Err("acquisition_response_contract_not_authorized")
    );
    let mut records = d;
    records.format = acquisition::Format::Json {
        records_pointer: "/data/0/privateArray".into(),
    };
    assert_eq!(
        a.acquisition_check(&records),
        Err("acquisition_response_contract_not_authorized")
    );
    let db = a.db.lock().unwrap();
    assert_eq!(db.query_row("SELECT attempts_used+requests_reserved+bytes_reserved FROM acquisition_grants WHERE id=?1",[&p.grant_id],|r|r.get::<_,u64>(0)).unwrap(),0);
    assert_eq!(
        db.query_row("SELECT COUNT(*) FROM acquisition_attempts", [], |r| r
            .get::<_, u64>(0))
            .unwrap(),
        0
    );
}
