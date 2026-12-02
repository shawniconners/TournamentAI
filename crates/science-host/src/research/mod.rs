//! Provider-independent application contract. MCP is only one transport adapter.
pub mod contract;
#[cfg(windows)]
mod runtime;
pub mod schema;
pub use contract::*;
