//! Test cleanup/status helper; never accepts the normal desktop namespace.
fn main() -> Result<(), String> {
    use tournamentai_science_desktop_client::Client;
    use tournamentai_science_host::{protocol::Request, transport, windows::Endpoint};
    let args: Vec<_> = std::env::args().collect();
    let namespace = args
        .get(1)
        .filter(|s| s.starts_with("desktop-test-"))
        .ok_or("isolated test namespace required")?;
    let action = args.get(2).map(String::as_str).unwrap_or("status");
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| "runtime")?
        .block_on(async {
            let client = Client::new(namespace)?;
            if action == "status" {
                println!(
                    "{}",
                    serde_json::to_string(&client.status().await?).unwrap()
                );
            } else if action == "shutdown" {
                if client.status().await?.is_some() {
                    transport::request(
                        &Endpoint::test_instance(namespace).map_err(|_| "endpoint")?,
                        &Request::Shutdown,
                    )
                    .await
                    .map_err(|_| "shutdown")?;
                }
            } else {
                return Err("unknown test operation".into());
            }
            Ok(())
        })
}
