//! Runtime-owned remote acquisition. Only data definitions cross the application API.
#[cfg(windows)]
mod runtime;
#[cfg(windows)]
mod supervisor;
use serde::Deserialize;
use serde_json::{json, Value};
pub use tournamentai_acquisition_v1::*;
#[derive(Clone)]
pub struct Job {
    pub id: String,
    pub run: String,
    pub definition: Definition,
    pub grant: Grant,
    pub implementation: String,
    pub credential_generation: Option<String>,
    pub retry_of: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Check {
    pub workspace_id: String,
    pub definition: Definition,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Submit {
    pub workspace_id: String,
    pub operation_id: String,
    pub definition: Definition,
    pub expected_check_digest: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Control {
    pub workspace_id: String,
    pub operation_id: String,
    pub attempt_id: String,
    pub action: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Inspect {
    pub workspace_id: String,
    pub view: String,
    pub id: Option<String>,
    pub cursor: Option<String>,
    pub limit: Option<usize>,
    pub offset: Option<usize>,
}
pub fn guide() -> Value {
    json!({"version":VERSION,"formats":["UTF-8 CSV","UTF-8 TSV","JSON object records selected by recordsPointer (JSON Pointer)"],"requests":"HTTPS GET only; explicit query map, no embedded URL query/userinfo/fragment/escaped path; no arbitrary headers/code. Public port443 only, validated DNS and pinned actual peers. Identity content encoding only.","workflow":["Discover runtime capability and access. acquisition_inspect guide/status/sources shows exact owner-authorized routes, query parameters/constraints and finite credits. Remote submission requires both operate and separate --remote-acquisition permission.","Construct an immutable definition using the example; preserve a source selection/vintage explanation. Put request query parameters in query, not URL. Dates and other values are explicit before acceptance.","acquisition_check is metadata-only: no DNS or HTTP, no reservation or charge. Retain its checkDigest and the unchanged definition.","Generate a durable caller UUID operationId. acquisition_submit with definition and expectedCheckDigest. Acceptance commits the definition, grant, implementation and credential generation before network execution.","Poll acquisition_inspect attempt by attemptId. A completed attempt returns snapshotId, suitable for the unchanged preparation workflow. Incomplete transfers never register a preparation-ready snapshot.","Inspect runs, attempts, events and bounded provenance. Never ask for raw response pages: they may contain protected values or continuation tokens.","Use acquisition_control cancel/retry/start_paused explicitly. Disconnect is not cancellation. Restart interrupts running attempts and pauses queued work. Retained partials stay reserved and private; retry archives interrupted partials and restarts the whole request sequence.","Then use preparation_inspect guide, partition before numeric values, develop only Practice, finalize a Hopper, conduct native Leagues and a fixed Exhibition cohort. Interpret every control, units, dependence and external exposure."],"definitionExample":{"version":VERSION,"sourceId":"owner-authorized-source-id","title":"A documented public time series","url":"https://publisher.example/api/observations","query":{"format":"json"},"format":{"kind":"json","recordsPointer":"/data"},"pagination":{"kind":"page","parameter":"page","start":1,"step":1,"totalPagesPointer":"/meta/pages"},"selection":"Complete fixed date/series selection, not chosen after heldout values","sourceVintage":"Retrieved current revision; historical availability not independently established","credentialBinding":null,"predecessor":null},"responseAuthority":"The owner pins format/recordsPointer and all pagination fields through responseContract, or through the format/pagination in requestHint when no explicit contract exists. Without either, only nonpaginated CSV/TSV is allowed. A client cannot omit pages, change starts/steps, or substitute data-value pointers into observable pagination counters. URL/query hints remain declarations constrained by routes and query constraints; publisher truth and atomicity remain unverified.","pagination":{"none":"single complete response","page":"parameter/start/step/totalPagesPointer; page totals must stay consistent","offset":"parameter/start/step/totalRecordsPointer; exact row reconciliation","cursor":"parameter/nextPointer; opaque cursor only in worker memory, absent/null/empty terminates","next":"nextPointer/continuationParameters; same route, fixed selection query retained","link":"continuationParameters; validated RFC-style rel=next links"},"limits":"One acquisition at a time, holding one owner-authorized computational slot through retrieval and publication including network waiting. May overlap League, preparation or Exhibition when capacity permits; capacity one remains serialized. Owner capacities are separate from 20 MiB CAS objects, 64 KiB worker definitions, bounded JSON page materialization and 20 MiB private manifest format. Streaming bodies use disk staging and chunked archival, not full-file memory. No sampling/truncation. Failed work spends reserved worst-case request/byte authority; actual body bytes and process consumption are reported separately.","credentials":"Owner-bound separate Windows vault generations; no values in definitions/argv/environment/history/provenance. Opaque cursors and redirect locations are not returned. Original private response bodies may include upstream continuation fields; generic artifact access cannot disclose them.","provenance":"Original response bodies, ordered manifests, raw input content SHA-256, deterministic adapter lineage and distinct retrieval records. Same bytes may deduplicate storage without erasing retrieval history. Paginated retrieval is an interval, not an authenticated atomic provider snapshot. No historical availability, source authenticity or global first-use attestation.","holdout":"All existing overlap and disclosure protections remain. Changing source labels, URLs or credentials cannot erase exposure. Legacy unknown coverage stays unknown. Selection/vintage explanations are declarations, not authenticated proof. No raw values through acquisition metadata.","recovery":"v1 always restarts complete acquisition under a fresh explicit attempt; no byte/page continuation or mixing representations. Retained partial staging is accounted until archival. Operational retry retains definition and pinned implementation/credential generation, but reports a new retrieval interval; it is not evidence of the original representation.","verification":"Returned digests are runtime consistency checks, not independent caller hashing or League replay."})
}
