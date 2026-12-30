use crate::{error::ErrorKind, state::JobState};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum JobPriority {
    Low = 0,
    Normal = 1,
    High = 2,
}

impl JobPriority {
    pub fn from_i64(v: i64) -> JobPriority {
        match v {
            i if i <= 0 => JobPriority::Low,
            1 => JobPriority::Normal,
            _ => JobPriority::High,
        }
    }
}

/// A persisted download job. Paths are opaque strings so that the same model
/// can carry a Windows path or an Android content URI.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DownloadJob {
    pub id: String,
    pub url: String,
    pub file_name: String,
    pub dest_dir: String,
    /// Final path once published.
    pub final_path: Option<String>,
    /// Temporary `.part` path.
    pub temp_path: Option<String>,
    pub state: JobState,
    pub priority: JobPriority,
    pub total_bytes: Option<u64>,
    pub downloaded_bytes: u64,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub mime_type: Option<String>,
    pub accepts_ranges: Option<bool>,
    pub error_kind: Option<ErrorKind>,
    pub error_message: Option<String>,
    pub attempt_count: u32,
    pub speed_limit_bps: Option<u64>,
    /// True when the caller chose the file name (do not override from headers).
    pub name_locked: bool,
    /// Optional expected SHA-256 (lowercase hex) verified before publishing.
    pub expected_sha256: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    pub completed_at: Option<i64>,
}
