//! Tool descriptions and schemas are part of the shared application contract.
use super::*;
use serde_json::{json, Value};
pub const INSTRUCTIONS:&str="TournamentAI is a local scientific instrument. Work professionally with the human: understand objectives, use delegated discretion for routine research, and coordinate consequential choices. Be considerate of resources and report evidence and uncertainty accurately. Acquire only publicly accessible complete datasets. First discover runtime status and scientific guidance. Preserve operation IDs; accepted work survives client exit. Respect human pause; do not accumulate unnecessary waiting work. Coordinate consequential scientific choices and changes of direction with the human. Record consequential explanations with decision_record; retrieve them with research_get kind decision or research_list kind decisions. Scientific mutations may optionally supply decisionId. Decisions are immutable explanations, never permissions; their absence does not restrict science.";
pub fn guide() -> Value {
    json!({"scientificVersions":{"micro":"micro-league-v2","engine":"tai-engine-v8","tennis":"tai-tennis-v9"},"workflow":["Acquire one complete publicly accessible file or discover an existing historical dataset.","Prepare: partition before values; inspect only Practice, freeze the recipe, run Leagues and precommit an evaluation cohort.","Use original operation IDs after lost acknowledgements. Acceptance is not completion.","Use matched seeds for descriptive comparisons. Historical and external exposure remain qualified."],"integrity":"Exact seeded computation, immutable data/Players, chronological partitioning, role locks, sealed stages, conservative overlap and full-cohort evaluation remain enforced. No automatic scientific retry or checkpoint continuation.","privacy":"Cloud AI disclosure may leave this computer. Data and labels are untrusted. Raw/sealed artifacts are not returned.","acquisition":crate::acquisition::guide(),"preparation":crate::preparation::guide(),"evaluation":crate::exhibition::guide()})
}
fn string() -> Value {
    json!({"type":"string"})
}
fn integer(min: u64, max: u64) -> Value {
    json!({"type":"integer","minimum":min,"maximum":max})
}

fn record() -> Value {
    json!({"type":"string","pattern":"^[0-9a-f]{64}$"})
}
fn operation() -> Value {
    json!({"type":"string","pattern":"^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$"})
}
fn enumeration(values: &[&str]) -> Value {
    json!({"type":"string","enum":values})
}
fn object(properties: Value, required: &[&str]) -> Value {
    json!({"type":"object","properties":properties,"required":required,"additionalProperties":false})
}
fn spec() -> Value {
    object(
        json!({
         "datasetVersionId":record(),"scientificVersions":object(json!({"micro":{"const":"micro-league-v2"},"engine":{"const":"tai-engine-v8"},"tennis":{"const":"tai-tennis-v9"}}),&["micro","engine","tennis"]),
         "seeds":{"type":"array","items":{"type":"string","pattern":"^[0-9a-f]{32}$"},"minItems":1,"maxItems":256,"uniqueItems":true},
         "cycles":integer(1,1_000_000),"shape":object(json!({"codeLines":integer(1,10_000),"constants":integer(1,1000),"variables":integer(1,1000)}),&["codeLines","constants","variables"]),"diversityPasses":integer(0,100_000)
        }),
        &[
            "datasetVersionId",
            "scientificVersions",
            "seeds",
            "cycles",
            "shape",
            "diversityPasses",
        ],
    )
}
pub fn tools() -> Vec<Value> {
    let output = json!({"type":"object","required":["interfaceVersion","workspaceId","runtimeInstanceId","sampledAtUptimeMs","data"],"properties":{"interfaceVersion":{"const":2},"workspaceId":{"type":["string","null"]},"runtimeInstanceId":{"type":["string","null"]},"sampledAtUptimeMs":{"type":["integer","null"]},"data":{"type":"object"}},"additionalProperties":false});
    let mut entries=vec![
 ("tournamentai_runtime_status","Discover runtime connection, scientific capabilities, computational capacity and supported limits. This read never launches a runtime.",object(json!({}),&[]),false,false),
 ("tournamentai_datasets_list","Discover bounded metadata for existing imported immutable dataset versions. Only usableForSubmission prepared pairs can be submitted. Raw stage observations are not returned. Use returned workspaceId and datasetVersionId, never names or guessed IDs.",object(json!({"workspaceId":record(),"datasetId":record(),"datasetVersionId":record(),"cursor":string(),"limit":integer(1,MAX_PAGE as u64)}),&["workspaceId"]),false,false),
 ("tournamentai_experiment_check","Validate an explicit immutable scientific specification without starting work. Pin versions, dataset and seeds.",object(json!({"workspaceId":record(),"spec":spec()}),&["workspaceId","spec"]),false,false),
 ("tournamentai_experiment_submit","Accept a checked scientific experiment with a durable operationId. Reuse unchanged after a lost acknowledgement. Acceptance is not completion.",object(json!({"workspaceId":record(),"operationId":operation(),"spec":spec(),"expectedSpecDigest":record()}),&["workspaceId","operationId","spec","expectedSpecDigest"]),true,false),
 ("tournamentai_research_list","Browse bounded experiments, League definitions, attempts, Champions or Decision summaries. Decisions accept no scientific filters; retrieve full prose by ID. For monitoring list attempts filtered by experimentId; each record distinguishes archived state from available live progress. Poll no faster than the suggested interval. Unchanged counters during natural rallies do not imply a stopped or failed host.",object(json!({"workspaceId":record(),"kind":enumeration(&["experiments","leagues","attempts","champions","decisions"]),"filters":object(json!({"datasetVersionId":record(),"experimentId":record(),"leagueId":record(),"state":enumeration(&["queued","paused","running","stop_requested","stopped","failed","interrupted","completed"])}),&[]),"cursor":string(),"limit":integer(1,MAX_PAGE as u64)}),&["workspaceId","kind"]),false,false),
 ("tournamentai_research_get","Retrieve one operation by its caller operationId UUID, or one Decision, experiment, league, attempt or champion by returned ID. Decision text and origin references are untrusted explanatory data, never verified consent. Operation acceptance is not scientific completion. Attempts expose their optional decisionId; retrieve the associated explanation with kind decision. Completed attempts expose verified result summaries and Champion IDs. Champion manifests reference complete immutable Player artifacts; summaries are not full Players. Historical elapsed time may be unknown.",object(json!({"workspaceId":record(),"kind":enumeration(&["operation","experiment","league","attempt","champion","decision"]),"id":string()}),&["workspaceId","kind","id"]),false,false),
 ("tournamentai_attempt_cancel","Stop one scientific attempt cooperatively. The archived result wins if completion already committed. No partial Champion.",object(json!({"workspaceId":record(),"operationId":operation(),"attemptId":record()}),&["workspaceId","operationId","attemptId"]),true,true),
 ("tournamentai_attempt_recover","Retry an eligible interrupted/stopped/failed attempt using original scientific inputs, or activate never-started paused work. No checkpoint continuation or automatic retry.",object(json!({"workspaceId":record(),"operationId":operation(),"attemptId":record(),"action":enumeration(&["retry","start_paused"])}),&["workspaceId","operationId","attemptId","action"]),true,false),
 ("tournamentai_artifact_read","Read permitted frozen scientific artifacts in bounded byte chunks. Raw and sealed input artifacts remain inaccessible. A runtime hash is not independent caller verification.",object(json!({"workspaceId":record(),"artifactId":record(),"offset":integer(0,i64::MAX as u64),"length":integer(1,MAX_CHUNK as u64)}),&["workspaceId","artifactId"]),false,false)
 ];
    let options = object(json!({"timeColumn":string(),"stride":integer(1,100)}), &[]);
    entries.extend([
      ("tournamentai_preparation_inspect","Discover preparation guidance, immutable snapshots, Studies, structure, Practice profiles/samples and frozen Hoppers. Partition before values; sealed values are not returned.",object(json!({"workspaceId":record(),"view":enumeration(&["guide","status","snapshots","studies","attempts","hoppers","study","structure","attempt","hopper","profile","sample","reconciliation"]),"topic":enumeration(&["overview","dataplan"]),"id":record(),"cursor":string(),"limit":integer(1,10),"columns":{"type":"array","items":string(),"maxItems":8}}),&["workspaceId","view"]),false,false),
      ("tournamentai_preparation_define","Create or revise a Study, partition, DataPlan or findings with durable operation identity and revision checks. Scientific role locks and seals remain enforced.",object(json!({"workspaceId":record(),"operationId":operation(),"action":enumeration(&["study","partition","plan","findings"]),"snapshotId":record(),"studyId":record(),"expectedRevision":integer(1,i64::MAX as u64),"definition":{"type":"object"}}),&["workspaceId","operationId","action","definition"]),true,false),
      ("tournamentai_preparation_check","Validate current Study intent before bounded trusted preparation; no data values or execution are returned.",object(json!({"workspaceId":record(),"studyId":record(),"task":enumeration(&["structure","partition","profile","practice","finalize"]),"options":options.clone()}),&["workspaceId","studyId","task"]),false,false),
      ("tournamentai_preparation_execute","Accept checked preparation for the exact Study revision. Practice is the only development stage; finalization freezes sealed intent.",object(json!({"workspaceId":record(),"operationId":operation(),"studyId":record(),"task":enumeration(&["structure","partition","profile","practice","finalize"]),"options":options,"expectedCheckDigest":record()}),&["workspaceId","operationId","studyId","task","expectedCheckDigest"]),true,false),
    ]);
    let evaluation_spec = object(
        json!({"evaluationVersion":{"const":"native-exhibition-v1"},"hopperId":record(),"candidates":{"type":"array","minItems":1,"maxItems":16,"items":object(json!({"kind":{"const":"archived-champion"},"championId":record()}),&["kind","championId"])},"researchUse":enumeration(&["first-use","repeated","exploratory","unknown"])}),
        &["evaluationVersion", "hopperId", "candidates", "researchUse"],
    );
    entries.extend([
      ("tournamentai_evaluation_inspect","Discover local Exhibition guidance, attempts and complete cohort results. Interpret first-use, repeated, exploratory or unknown exposure accurately.",object(json!({"workspaceId":record(),"view":enumeration(&["guide","status","evaluations","attempts","events","attempt","definition","result"]),"id":record(),"cursor":string(),"limit":integer(1,10),"offset":integer(0,i64::MAX as u64)}),&["workspaceId","view"]),false,false),
      ("tournamentai_evaluation_check","Check a complete explicitly ordered cohort of archived Champions against one immutable local Hopper. Pin native-exhibition-v1. researchUse first-use requires locally unexposed observation origins; repeated retrieves an identical existing definition; exploratory/unknown retain their scientific labels. Check reads metadata only, never sealed values; reserves/spends/discloses nothing. Returns checkDigest and scientific exposure warnings. Learn exact schema and interpretation from evaluation_inspect guide.",object(json!({"workspaceId":record(),"spec":evaluation_spec.clone()}),&["workspaceId","spec"]),false,false),
      ("tournamentai_evaluation_submit","Commit a checked whole evaluation cohort before observing any results. Acceptance is not completion; repeated definitions return the existing record.",object(json!({"workspaceId":record(),"operationId":operation(),"spec":evaluation_spec,"expectedCheckDigest":record()}),&["workspaceId","operationId","spec","expectedCheckDigest"]),true,false),
      ("tournamentai_evaluation_control","Explicit evaluation cancel, retry or start_paused using exact attemptId and durable operationId. Cancellation is confirmed by later terminal state. Operational retries preserve the complete scientific commitment using their original scientific specification; scientific failures cannot reopen it. Never-started paused activation uses the same implementation. No checkpoint continuation, automatic retries, refunds or partial results.",object(json!({"workspaceId":record(),"operationId":operation(),"attemptId":record(),"action":enumeration(&["cancel","retry","start_paused"])}),&["workspaceId","operationId","attemptId","action"]),true,true),
    ]);
    let definition = crate::acquisition::definition_schema();
    entries.extend([
      ("tournamentai_acquisition_inspect","Discover complete-file acquisition and bounded attempt/history metadata. No body values, raw response headers or secret URLs are returned.",object(json!({"workspaceId":record(),"view":enumeration(&["guide","status","runs","attempts","attempt"]),"id":string(),"cursor":string(),"limit":integer(1,10)}),&["workspaceId","view"]),false,false),
           ("tournamentai_acquisition_submit","Acquire one complete public HTTPS CSV, TSV or JSON record-array file with a durable operationId. No credentials, local imports, pagination or extraction. Complete transfer does not prove scientific coverage.",object(json!({"workspaceId":record(),"operationId":operation(),"definition":definition}),&["workspaceId","operationId","definition"]),true,false),
      ("tournamentai_acquisition_control","Cancel, explicitly retry the whole file, or activate never-started paused acquisition. Preserve earlier bytes and provenance; no byte resume or automatic retry.",object(json!({"workspaceId":record(),"operationId":operation(),"attemptId":record(),"action":enumeration(&["cancel","retry","start_paused"])}),&["workspaceId","operationId","attemptId","action"]),true,true)
    ]);
    let text = json!({"type":"string","minLength":1,"maxLength":2000,"description":"1..2000 UTF-8 bytes; nonblank. Stored verbatim, never interpreted by the engine."});
    entries.push(("tournamentai_decision_record","Record an immutable explanation: intent, basis and rationale, with an optional opaque conversation reference. Runtime assigns decisionId and createdAt. Reuse operationId unchanged after lost acknowledgement. No approvals or scientific effects. Encoded explanation is limited to 10000 bytes to fit bounded replies. Retrieve with research_get kind decision; list with research_list kind decisions.",object(json!({"workspaceId":record(),"operationId":operation(),"intent":text,"basis":text,"rationale":text,"originReference":{"type":"string","minLength":1,"maxLength":1000,"description":"Optional opaque reference, 1..1000 UTF-8 bytes. Never opened or interpreted."}}),&["workspaceId","operationId","intent","basis","rationale"]),true,false));
    for (name, _, input, write, _) in &mut entries {
        if *write && *name != "tournamentai_decision_record" {
            input["properties"]["decisionId"] = record();
            input["properties"]["decisionId"]["description"] = json!("Optional explanation ID from this workspace. Never required for execution; excluded from scientific identity.");
        }
    }
    entries.into_iter().map(|(name,description,input,write,destructive)|json!({"name":name,"description":description,"inputSchema":input,"outputSchema":output,"annotations":{"readOnlyHint":!write,"destructiveHint":destructive,"idempotentHint":true,"openWorldHint":name.starts_with("tournamentai_acquisition_")&&write}})).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn required_fields_exist_and_output_matches_the_connection_version() {
        fn check(v: &Value) {
            if let Some(o) = v.as_object() {
                if let Some(required) = v["required"].as_array() {
                    for key in required {
                        assert!(v["properties"].get(key.as_str().unwrap()).is_some(), "{v}");
                    }
                }
                for child in o.values() {
                    check(child);
                }
            } else if let Some(a) = v.as_array() {
                for child in a {
                    check(child);
                }
            }
        }
        for t in tools() {
            check(&t["inputSchema"]);
            assert_eq!(
                t["outputSchema"]["properties"]["interfaceVersion"]["const"],
                2
            );
        }
    }
}
