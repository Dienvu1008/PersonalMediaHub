//! Flutter-facing API of the download engine.
//!
//! All state lives in a process-wide engine created by [`init_engine`].
//! Everything that can spawn tasks is `async` so it runs inside the bridge's Tokio runtime.

use crate::frb_generated::StreamSink;
use flutter_rust_bridge::frb;
use pmh_domain::{JobPriority, JobState};
use pmh_downloader::{AddOutcome, AddRequest, DownloadConfig, DownloadManager, JobSnapshot};
use pmh_storage::Database;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

fn engine() -> Result<Arc<DownloadManager>, String> {
    Ok(crate::engine::get()?.manager.clone())
}

#[frb(init)]
pub fn init_app() {
    flutter_rust_bridge::setup_default_user_utils();
}

#[derive(Debug, Clone)]
pub struct EngineConfig {
    /// Absolute path of the SQLite database file.
    pub db_path: String,
    pub max_concurrent: u32,
    /// 0 = unlimited.
    pub speed_limit_bps: u64,
    /// Allow downloads from loopback / LAN addresses. Also enabled when the persisted
    /// setting `allow_private_network` is `true`. Off by default (SSRF protection).
    pub allow_private_network: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadState {
    Pending,
    Resolving,
    AwaitingSelection,
    Queued,
    Downloading,
    Paused,
    Interrupted,
    Retrying,
    Verifying,
    Completed,
    Failed,
    Cancelled,
}

impl From<JobState> for DownloadState {
    fn from(s: JobState) -> Self {
        match s {
            JobState::Pending => Self::Pending,
            JobState::Resolving => Self::Resolving,
            JobState::AwaitingSelection => Self::AwaitingSelection,
            JobState::Queued => Self::Queued,
            JobState::Downloading => Self::Downloading,
            JobState::Paused => Self::Paused,
            JobState::Interrupted => Self::Interrupted,
            JobState::Retrying => Self::Retrying,
            JobState::Verifying => Self::Verifying,
            JobState::Completed => Self::Completed,
            JobState::Failed => Self::Failed,
            JobState::Cancelled => Self::Cancelled,
        }
    }
}

#[derive(Debug, Clone)]
pub struct DownloadView {
    pub id: String,
    pub url: String,
    pub file_name: String,
    pub dest_dir: String,
    pub final_path: Option<String>,
    pub state: DownloadState,
    /// 0 = low, 1 = normal, 2 = high.
    pub priority: i32,
    pub total_bytes: Option<u64>,
    pub downloaded_bytes: u64,
    pub speed_bps: f64,
    pub eta_secs: Option<u64>,
    pub mime_type: Option<String>,
    pub accepts_ranges: Option<bool>,
    /// Machine-readable error category (e.g. `network`, `access_denied`).
    pub error_kind: Option<String>,
    pub error_message: Option<String>,
    pub attempt_count: u32,
    pub created_at_ms: i64,
    pub completed_at_ms: Option<i64>,
}

impl From<JobSnapshot> for DownloadView {
    fn from(s: JobSnapshot) -> Self {
        let j = s.job;
        DownloadView {
            id: j.id,
            url: j.url,
            file_name: j.file_name,
            dest_dir: j.dest_dir,
            final_path: j.final_path,
            state: j.state.into(),
            priority: j.priority as i32,
            total_bytes: j.total_bytes,
            downloaded_bytes: j.downloaded_bytes,
            speed_bps: s.speed_bps,
            eta_secs: s.eta_secs,
            mime_type: j.mime_type,
            accepts_ranges: j.accepts_ranges,
            error_kind: j.error_kind.map(|k| k.as_str().to_string()),
            error_message: j.error_message,
            attempt_count: j.attempt_count,
            created_at_ms: j.created_at,
            completed_at_ms: j.completed_at,
        }
    }
}

#[derive(Debug, Clone)]
pub struct AddResult {
    pub download: DownloadView,
    /// True when the URL was already tracked and no new job was created.
    pub duplicate: bool,
}

#[derive(Debug, Clone, Default)]
pub struct RecoveryInfo {
    pub requeued: u32,
    pub completed: u32,
    pub missing_files: u32,
}

/// Open the database, start the engine and recover unfinished downloads.
pub async fn init_engine(config: EngineConfig) -> Result<RecoveryInfo, String> {
    if crate::engine::is_running() {
        // Already running (e.g. Flutter hot restart): keep the engine.
        return Ok(RecoveryInfo::default());
    }
    let path = PathBuf::from(&config.db_path);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("Cannot create data folder: {e}"))?;
    }
    crate::engine::remember_db_path(path.clone());
    // A restore staged by the previous session is applied before the database is opened.
    pmh_storage::apply_pending_restore(&path)
        .map_err(|e| format!("Could not apply the staged backup: {e}"))?;
    let db = Arc::new(Database::open(&path).map_err(|e| e.to_string())?);
    let allow_private = config.allow_private_network
        || db
            .get_setting("allow_private_network")
            .ok()
            .flatten()
            .as_deref()
            == Some("true");
    let cfg = DownloadConfig {
        allow_private_hosts: allow_private,
        max_concurrent: config.max_concurrent.max(1) as usize,
        global_speed_limit_bps: (config.speed_limit_bps > 0).then_some(config.speed_limit_bps),
        ..Default::default()
    };
    let net = cfg.net();
    let resolver = Arc::new(pmh_resolver::Resolver::with_defaults(
        pmh_net::build_client(&net).map_err(|e| e.message)?,
        net,
    ));
    let manager = DownloadManager::new(db, cfg).map_err(|e| e.message)?;
    let report = manager.recover().map_err(|e| e.message)?;
    crate::engine::set(Arc::new(crate::engine::Engine { manager, resolver }))?;
    Ok(RecoveryInfo {
        requeued: report.requeued,
        completed: report.completed,
        missing_files: report.missing_files,
    })
}

/// Stop transfers and keep partial files so they resume on the next start.
pub async fn shutdown_engine() -> Result<(), String> {
    if let Some(e) = crate::engine::take()? {
        e.manager.shutdown().await;
    }
    Ok(())
}

pub async fn add_download(
    url: String,
    dest_dir: String,
    file_name: Option<String>,
    priority: i32,
    allow_duplicate: bool,
) -> Result<AddResult, String> {
    let m = engine()?;
    let mut req = AddRequest::new(url, dest_dir);
    req.file_name = file_name;
    req.priority = JobPriority::from_i64(priority as i64);
    req.allow_duplicate = allow_duplicate;
    let outcome = m.add(req).map_err(|e| e.message)?;
    let (job, duplicate) = match outcome {
        AddOutcome::Added(j) => (j, false),
        AddOutcome::Duplicate(j) => (j, true),
    };
    let snap = m
        .snapshot(&job.id)
        .map_err(|e| e.message)?
        .ok_or_else(|| "download vanished".to_string())?;
    Ok(AddResult {
        download: snap.into(),
        duplicate,
    })
}

pub async fn list_downloads() -> Result<Vec<DownloadView>, String> {
    Ok(engine()?
        .snapshots()
        .map_err(|e| e.message)?
        .into_iter()
        .map(Into::into)
        .collect())
}

pub async fn pause_download(id: String) -> Result<(), String> {
    engine()?.pause(&id).map_err(|e| e.message)
}

pub async fn resume_download(id: String) -> Result<(), String> {
    engine()?.resume(&id).map_err(|e| e.message)
}

pub async fn cancel_download(id: String) -> Result<(), String> {
    engine()?.cancel(&id).map_err(|e| e.message)
}

pub async fn retry_download(id: String) -> Result<(), String> {
    engine()?.retry(&id).map_err(|e| e.message)
}

/// Remove a job from history. When `delete_file` is true the downloaded file is deleted too.
pub async fn remove_download(id: String, delete_file: bool) -> Result<(), String> {
    engine()?.remove(&id, delete_file).map_err(|e| e.message)
}

pub async fn set_download_priority(id: String, priority: i32) -> Result<(), String> {
    engine()?
        .set_priority(&id, JobPriority::from_i64(priority as i64))
        .map_err(|e| e.message)
}

pub async fn set_max_concurrent_downloads(n: u32) -> Result<(), String> {
    engine()?.set_max_concurrent(n as usize);
    Ok(())
}

/// 0 removes the limit.
pub async fn set_global_speed_limit(bps: u64) -> Result<(), String> {
    engine()?.set_global_speed_limit((bps > 0).then_some(bps));
    Ok(())
}

pub async fn get_setting(key: String) -> Result<Option<String>, String> {
    engine()?
        .database()
        .get_setting(&key)
        .map_err(|e| e.to_string())
}

pub async fn set_setting(key: String, value: String) -> Result<(), String> {
    engine()?
        .database()
        .set_setting(&key, &value)
        .map_err(|e| e.to_string())
}

/// Stream of the full download list. Emits every 500 ms while anything is active
/// and otherwise only when something changed.
pub async fn watch_downloads(sink: StreamSink<Vec<DownloadView>>) -> Result<(), String> {
    let m = engine()?;
    let mut events = m.subscribe();
    let mut last: Option<Vec<(String, DownloadState, u64)>> = None;
    loop {
        let snaps = m.snapshots().map_err(|e| e.message)?;
        let active = snaps.iter().any(|s| s.job.state.is_active());
        let fingerprint: Vec<_> = snaps
            .iter()
            .map(|s| {
                (
                    s.job.id.clone(),
                    DownloadState::from(s.job.state),
                    s.job.downloaded_bytes,
                )
            })
            .collect();
        if active || last.as_ref() != Some(&fingerprint) {
            let views: Vec<DownloadView> = snaps.into_iter().map(Into::into).collect();
            if sink.add(views).is_err() {
                return Ok(()); // Dart side cancelled the stream
            }
            last = Some(fingerprint);
        }
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_millis(500)) => {}
            r = events.recv() => {
                if let Err(tokio::sync::broadcast::error::RecvError::Closed) = r { return Ok(()); }
            }
        }
    }
}
