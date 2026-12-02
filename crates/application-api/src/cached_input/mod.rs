//! Offline access only. No website, credentials, HTTP, download or publication service.
mod contract;
mod store;
pub use store::{ExecutionBytes, Saved, Store};
#[derive(Debug)]
pub enum Error {
    Storage,
    CacheTampered,
    Metadata,
    Limit,
    Integrity,
    Encoding,
    Stage,
}
pub type Result<T> = std::result::Result<T, Error>;
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Cached input verification failed: {self:?}")
    }
}
impl std::error::Error for Error {}
