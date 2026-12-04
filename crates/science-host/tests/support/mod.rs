use tournamentai_science_host::{protocol::Request, transport, windows::Endpoint};
// Calibration transport fixtures explicitly configure and resume their own machine.
pub async fn resume(ep: &Endpoint) {
    let v = transport::request(
        ep,
        &Request::MonitorObserve {
            workspace_path: None,
        },
    )
    .await
    .unwrap()["observation"]
        .clone();
    let request = |action: &str, arguments| Request::MonitorControl {
        instance: v["instance"].as_str().unwrap().into(),
        workspace_id: v["workspaceId"].as_str().unwrap().into(),
        action: action.into(),
        arguments,
    };
    let reply=transport::request(ep,&request("settings",serde_json::json!({"expectedRevision":v["ownerSettings"]["revision"],"computationalWorkers":v["ownerSettings"]["logicalProcessors"]}))).await.unwrap();
    assert_eq!(reply["ok"], true, "{reply}");
    let reply = transport::request(ep, &request("resume", serde_json::Value::Null))
        .await
        .unwrap();
    assert_eq!(reply["ok"], true, "{reply}");
}
