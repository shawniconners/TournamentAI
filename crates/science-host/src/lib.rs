//! Offline synthetic adapter. No scientific implementation lives here.
pub mod acquisition;
pub mod allocation;
pub mod application;
pub mod archive;
mod archive_platform;
pub mod core;
pub mod exhibition;
pub mod local_input;
pub mod manager;
#[cfg(windows)]
pub mod monitor;
pub mod observation;
pub mod owner_settings;
pub mod package;
pub mod preparation;
pub mod protocol;
pub mod research;
pub mod resources;
#[cfg(windows)]
pub mod startup;
#[cfg(windows)]
pub mod transport;
#[cfg(windows)]
pub mod windows;

use sha2::{Digest, Sha256};
/// Operational metadata only; never part of scientific canonical serialization.
pub fn build_info() -> serde_json::Value {
    serde_json::json!({"profile":env!("HOST_PROFILE"),"optimizationLevel":env!("HOST_OPT_LEVEL"),"version":env!("CARGO_PKG_VERSION"),"debugAssertions":cfg!(debug_assertions)})
}
pub fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
pub fn nonce() -> std::io::Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| std::io::Error::other("OS random unavailable"))?;
    Ok(bytes.iter().map(|x| format!("{x:02x}")).collect())
}
