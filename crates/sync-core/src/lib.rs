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
