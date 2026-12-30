//! Download engine: HTTP(S) transfers with resume, queueing and recovery.

pub mod config;
mod http;
pub mod manager;
pub mod rate;
mod transfer;

pub use config::DownloadConfig;
pub use manager::{AddOutcome, AddRequest, DownloadManager, JobEvent, JobSnapshot, RecoveryReport};
pub use transfer::LiveStats;
