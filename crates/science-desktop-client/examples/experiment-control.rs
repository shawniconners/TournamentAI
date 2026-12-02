//! Synthetic test namespace probe; cannot address the normal desktop endpoint.
use tournamentai_science_desktop_client::Client;
fn main() -> Result<(), String> {
    let a: Vec<_> = std::env::args().collect();
    let id = a.get(1).ok_or("test namespace")?;
    if !id.starts_with("desktop-test-") {
        return Err("test namespace required".into());
    }
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| "runtime")?
        .block_on(async {
            let c = Client::new(id)?;
            println!(
                "{}",
                serde_json::to_string(&c.experiments().await?).map_err(|_| "encoding")?
            );
            Ok(())
        })
}
