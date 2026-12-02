//! Developer-only synthetic client. Host receives bytes, never filesystem paths.
#[cfg(windows)]
fn main() -> std::io::Result<()> {
    use serde_json::{json, Value};
    use tournamentai_science_host::{
        digest, package,
        protocol::{Offer, Request},
        transport,
        windows::{spawn_engine, Endpoint},
    };
    let args: Vec<_> = std::env::args().collect();
    let action = args.get(1).map(String::as_str).unwrap_or("status");
    let id = args
        .get(2)
        .map(String::as_str)
        .unwrap_or("manual-synthetic");
    let job = args.get(3).cloned().unwrap_or_else(|| "synthetic-1".into());
    let endpoint = Endpoint::test_instance(id)?;
    let owned_child = if action == "launch" {
        let executable = std::env::current_exe()?
            .parent()
            .and_then(|p| p.parent())
            .ok_or_else(|| std::io::Error::other("example_location"))?
            .join("tournamentai-science-host.exe");
        Some(spawn_engine(&executable, Some(id))?)
    } else {
        None
    };
    let outcome=tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
        let response=match action {
            "launch"|"status"=>transport::request(&endpoint,&Request::Status).await?,
            "prepare"=>{
                let f:Value=serde_json::from_str(include_str!("../../../tests/reference-fixtures/micro-v2-1-cycle.json")).unwrap();let mut input=f["input"].clone();
                if let Some(cycles)=args.get(4){input["config"]["cycles"]=json!(cycles.parse::<u64>().map_err(|_|std::io::Error::other("cycles"))?);}
                let bytes=package::encode(input);
                let r=transport::request(&endpoint,&Request::Prepare{job,length:bytes.len(),sha256:digest(&bytes)}).await?;
                if !r["upload"].is_null(){let offer:Offer=serde_json::from_value(r["upload"].clone()).map_err(std::io::Error::other)?;transport::upload(&offer,&bytes).await?}else{r}
            },
            "start"=>transport::request(&endpoint,&Request::Start{job}).await?,
            "cancel"=>transport::request(&endpoint,&Request::Cancel{job}).await?,
            "result"=>{
                let r=transport::request(&endpoint,&Request::Result{job}).await?;
                if !r["download"].is_null(){let offer:Offer=serde_json::from_value(r["download"].clone()).map_err(std::io::Error::other)?;let b=transport::download(&offer).await?;let v:Value=serde_json::from_slice(&b).map_err(std::io::Error::other)?;json!({"bytes":b.len(),"sha256":digest(&b),"championFingerprint":v["championFingerprint"],"provenanceFingerprint":v["provenanceFingerprint"]})}else{r}
            },
            "shutdown"=>transport::request(&endpoint,&Request::Shutdown).await?,
            _=>return Err(std::io::Error::other("Use launch/status/prepare/start/cancel/result/shutdown"))
        };
        // Transfer capabilities stay native; do not print token/pipe offers.
        println!("{}",serde_json::to_string_pretty(&response).unwrap());
        Ok(())
    });
    if outcome.is_err() {
        if let Some(child) = owned_child {
            if !child.exited()? {
                child.terminate()?;
            }
        }
    }
    outcome
}
#[cfg(not(windows))]
fn main() {
    panic!("Windows only");
}
