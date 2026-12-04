//! Internal deterministic fixture seeding for the Monitor verification harness.
use serde_json::{json, Value};
use tournamentai_micro_league_v2::{MicroEngine, ScientificVersion};
use tournamentai_science_host::{
    archive::Archive,
    digest, local_input,
    manager::{BatchSpec, JobSpec},
    package,
    research::PublicOperation,
};
fn main() {
    let root = std::path::PathBuf::from(std::env::args().nth(1).expect("new isolated workspace"));
    assert!(!root.exists());
    let v: Value =
        serde_json::from_str(include_str!("../../../tools/phase8d/prepared-fixture.json")).unwrap();
    let body = local_input::encode(
        v["snapshotId"].as_str().unwrap(),
        &v["config"],
        v["manifest"].as_str().unwrap().as_bytes(),
        v["practice"].as_str().unwrap().as_bytes(),
        v["championship"].as_str().unwrap().as_bytes(),
    )
    .unwrap();
    let a = Archive::open(root).unwrap();
    let version = a.import("monitor-fixture", &body).unwrap();
    let q = json!({"workspaceId":a.id,"operationId":"81000000-0000-4000-8000-000000000001","intent":"Compare candidate predictions on the same research data.","basis":"A small synthetic dataset is available for a controlled comparison.","rationale":"Use matched starting conditions so differences can be interpreted carefully.","originReference":"verification:example-investigation"});
    let op = PublicOperation::new(
        q["operationId"].as_str().unwrap(),
        "tournamentai_decision_record",
        &q,
    )
    .unwrap();
    let decision = a
        .decision_record(&op, &serde_json::from_value(q).unwrap())
        .unwrap()["decisionId"]
        .as_str()
        .unwrap()
        .to_string();
    let prepared = package::admit_job(&body).unwrap();
    let mut metadata = prepared.input.run_metadata();
    ScientificVersion::V8.label(&mut metadata);
    let mut engine = MicroEngine::new_versioned(prepared.input, ScientificVersion::V8).unwrap();
    engine.cycle().unwrap();
    let result = serde_json::to_vec(&engine.finish(0.).unwrap().to_value()).unwrap();
    for n in 0..2 {
        let batch = format!("sample-{n}");
        let job = format!("sample-{n}-0");
        let spec = BatchSpec {
            batch,
            jobs: vec![JobSpec {
                id: job.clone(),
                seed: v["config"]["seed"].as_str().unwrap().into(),
                cycles: 1,
            }],
        };
        let args = json!({"decisionId":if n==0 {Some(&decision)}else{None}});
        let op = PublicOperation::new(
            &format!("82000000-0000-4000-8000-{n:012}"),
            "tournamentai_experiment_submit",
            &args,
        )
        .unwrap();
        let accepted = a
            .accept_batch_public(
                &spec,
                &body,
                &digest(&body),
                1,
                &[(job, serde_json::to_vec(&metadata).unwrap())],
                &op,
            )
            .unwrap();
        let attempt = &accepted.jobs[0].attempt;
        a.state(attempt, "running", None).unwrap();
        if n == 0 {
            a.complete(attempt, &result).unwrap();
        }
    }
    println!(
        "{}",
        json!({"workspaceId":a.id,"datasetVersionId":version["datasetVersionId"],"decisionId":decision,"spec":{"datasetVersionId":version["datasetVersionId"],"scientificVersions":{"micro":"micro-league-v2","engine":"tai-engine-v8","tennis":"tai-tennis-v9"},"seeds":[v["config"]["seed"]],"cycles":100000,"shape":v["config"]["shape"],"diversityPasses":0}})
    );
}
