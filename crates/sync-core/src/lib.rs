//! Sync engine core. Pause / resume / stop is part of every transfer,
//! not bolted on: transfers move in chunks, check the control gate between
//! chunks, and abort the in-flight chunk the moment a pause or stop arrives.

pub mod control;
pub mod icloud;
pub mod limit;
pub mod local;
pub mod ondemand;
pub mod onedrive;
pub mod sync;
pub mod transfer;

pub use control::{Gate, RunState, Stopped, SyncControl};
pub use transfer::{ChunkTarget, Outcome, run_transfer};

/// HTTP client for every cloud call. A connection that goes silent fails
/// after two minutes instead of holding the account's sync forever; pause
/// drops connections on purpose, so long pauses are not cut by this.
pub(crate) fn http() -> reqwest::ClientBuilder {
    reqwest::Client::builder().connect_timeout(std::time::Duration::from_secs(30)).read_timeout(std::time::Duration::from_secs(120))
}
