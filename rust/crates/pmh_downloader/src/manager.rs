//! Download queue, scheduling, lifecycle control and startup recovery.

use crate::config::DownloadConfig;
use crate::rate::RateLimiter;
use crate::transfer::{run_transfer, LiveStats, Signal, TransferEnd, TransferEnv};
use pmh_domain::filename::{file_name_from_url, sanitize_file_name};
use pmh_domain::url_policy::parse_download_url;
use pmh_domain::{DownloadJob, ErrorKind, JobPriority, JobState, PmhError};
use pmh_storage::{new_job, Database, StorageError};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use tokio::sync::{broadcast, watch};

#[derive(Debug, Clone)]
pub struct AddRequest {
    pub url: String,
    pub dest_dir: String,
    /// Explicit file name; otherwise derived from headers/URL.
    pub file_name: Option<String>,
    pub priority: JobPriority,
    pub speed_limit_bps: Option<u64>,
    pub expected_sha256: Option<String>,
    /// Create a second job even when the same URL is already tracked.
    pub allow_duplicate: bool,
}

impl AddRequest {
    pub fn new(url: impl Into<String>, dest_dir: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            dest_dir: dest_dir.into(),
            file_name: None,
            priority: JobPriority::Normal,
            speed_limit_bps: None,
            expected_sha256: None,
            allow_duplicate: false,
        }
    }
}

#[derive(Debug, Clone)]
pub enum AddOutcome {
    Added(DownloadJob),
    /// An equivalent job already exists; nothing was created.
    Duplicate(DownloadJob),
}

/// A job plus live transfer figures.
#[derive(Debug, Clone)]
pub struct JobSnapshot {
    pub job: DownloadJob,
    pub speed_bps: f64,
    pub eta_secs: Option<u64>,
}

#[derive(Debug, Clone)]
pub struct JobEvent {
    pub job_id: String,
    pub state: JobState,
}

struct Running {
    ctl: watch::Sender<Signal>,
    stats: Arc<LiveStats>,
}

struct Shared {
    running: HashMap<String, Running>,
    max_concurrent: usize,
    shutting_down: bool,
}

pub struct DownloadManager {
    db: Arc<Database>,
    env: Arc<TransferEnv>,
    shared: Mutex<Shared>,
    events: broadcast::Sender<JobEvent>,
}

fn se(e: StorageError) -> PmhError {
    e.into()
}

impl DownloadManager {
    pub fn new(db: Arc<Database>, cfg: DownloadConfig) -> Result<Arc<Self>, PmhError> {
        let net = cfg.net();
        let client = pmh_net::build_client(&net)?;
        let (events, _) = broadcast::channel(256);
        let max = cfg.max_concurrent.max(1);
        let env = Arc::new(TransferEnv {
            db: db.clone(),
            client,
            global_limit: RateLimiter::new(cfg.global_speed_limit_bps),
            net,
            cfg,
        });
        Ok(Arc::new(Self {
            db,
            env,
            shared: Mutex::new(Shared {
                running: HashMap::new(),
                max_concurrent: max,
                shutting_down: false,
            }),
            events,
        }))
    }

    pub fn database(&self) -> &Arc<Database> {
        &self.db
    }

    pub fn subscribe(&self) -> broadcast::Receiver<JobEvent> {
        self.events.subscribe()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn emit(&self, job: &DownloadJob) {
        let _ = self.events.send(JobEvent {
            job_id: job.id.clone(),
            state: job.state,
        });
    }

    fn set_state(
        &self,
        id: &str,
        to: JobState,
        err: Option<(ErrorKind, &str)>,
    ) -> Result<DownloadJob, PmhError> {
        let j = self.db.transition(id, to, err).map_err(se)?;
        self.emit(&j);
        Ok(j)
    }

    pub fn set_max_concurrent(self: &Arc<Self>, n: usize) {
        self.lock().max_concurrent = n.clamp(1, 16);
        self.schedule();
    }

    pub fn set_global_speed_limit(&self, bps: Option<u64>) {
        self.env.global_limit.set_limit(bps);
    }

    /// Validate and enqueue a download.
    pub fn add(self: &Arc<Self>, req: AddRequest) -> Result<AddOutcome, PmhError> {
        let url = parse_download_url(&req.url)?;
        pmh_net::check_hop(&url, self.env.cfg.allow_private_hosts)?;
        if req.dest_dir.trim().is_empty() {
            return Err(PmhError::new(
                ErrorKind::Storage,
                "No destination folder was provided",
            ));
        }
        if !req.allow_duplicate {
            if let Some(existing) = self.db.find_live_job_by_url(url.as_str()).map_err(se)? {
                return Ok(AddOutcome::Duplicate(existing));
            }
        }
        let (name, locked) = match &req.file_name {
            Some(n) if !n.trim().is_empty() => (sanitize_file_name(n), true),
            _ => (
                sanitize_file_name(&file_name_from_url(&url).unwrap_or_default()),
                false,
            ),
        };
        let mut job = new_job(
            uuid::Uuid::new_v4().to_string(),
            url.to_string(),
            name,
            req.dest_dir.clone(),
        );
        job.priority = req.priority;
        job.speed_limit_bps = req.speed_limit_bps;
        job.name_locked = locked;
        job.expected_sha256 = req.expected_sha256.map(|s| s.to_ascii_lowercase());
        self.db.insert_job(&job).map_err(se)?;
        let job = self.set_state(&job.id, JobState::Queued, None)?;
        self.schedule();
        Ok(AddOutcome::Added(job))
    }

    pub fn pause(self: &Arc<Self>, id: &str) -> Result<(), PmhError> {
        if self.signal(id, Signal::Pause) {
            return Ok(());
        }
        let job = self.require(id)?;
        if matches!(
            job.state,
            JobState::Queued | JobState::Interrupted | JobState::Retrying
        ) {
            // Interrupted -> Paused is not a legal edge; route through Queued.
            if job.state == JobState::Interrupted {
                self.set_state(id, JobState::Queued, None)?;
            }
            self.set_state(id, JobState::Paused, None)?;
        }
        Ok(())
    }

    pub fn resume(self: &Arc<Self>, id: &str) -> Result<(), PmhError> {
        let job = self.require(id)?;
        if matches!(job.state, JobState::Paused | JobState::Interrupted) {
            self.set_state(id, JobState::Queued, None)?;
            self.schedule();
        }
        Ok(())
    }

    /// Re-queue a failed or cancelled job. Partial data is reused only if still valid.
    pub fn retry(self: &Arc<Self>, id: &str) -> Result<(), PmhError> {
        let job = self.require(id)?;
        if matches!(job.state, JobState::Failed | JobState::Cancelled) {
            self.set_state(id, JobState::Queued, None)?;
            self.schedule();
        }
        Ok(())
    }

    pub fn cancel(self: &Arc<Self>, id: &str) -> Result<(), PmhError> {
        if self.signal(id, Signal::Cancel) {
            return Ok(());
        }
        let job = self.require(id)?;
        if !job.state.is_terminal() {
            if job.state.can_transition_to(JobState::Cancelled) {
                self.set_state(id, JobState::Cancelled, None)?;
            }
            remove_partial(&job);
        }
        Ok(())
    }

    /// Remove a job from history. Never deletes the finished media file.
    /// `delete_file` additionally removes the downloaded file when completed.
    pub fn remove(self: &Arc<Self>, id: &str, delete_file: bool) -> Result<(), PmhError> {
        let job = self.require(id)?;
        if self.lock().running.contains_key(id) {
            return Err(PmhError::new(
                ErrorKind::Internal,
                "Cancel the download before removing it",
            ));
        }
        remove_partial(&job);
        if delete_file && job.state == JobState::Completed {
            if let Some(p) = &job.final_path {
                let _ = std::fs::remove_file(p);
            }
        }
        self.db.delete_job(id).map_err(se)?;
        Ok(())
    }

    pub fn set_priority(self: &Arc<Self>, id: &str, p: JobPriority) -> Result<(), PmhError> {
        self.db.set_priority(id, p).map_err(se)?;
        self.schedule();
        Ok(())
    }

    pub fn set_job_speed_limit(&self, id: &str, bps: Option<u64>) -> Result<(), PmhError> {
        // Applies on the next (re)start of the transfer.
        self.db.set_speed_limit(id, bps).map_err(se)
    }

    fn require(&self, id: &str) -> Result<DownloadJob, PmhError> {
        self.db
            .get_job(id)
            .map_err(se)?
            .ok_or_else(|| PmhError::new(ErrorKind::Internal, format!("Unknown download {id}")))
    }

    fn signal(&self, id: &str, s: Signal) -> bool {
        match self.lock().running.get(id) {
            Some(r) => r.ctl.send(s).is_ok(),
            None => false,
        }
    }

    pub fn snapshots(&self) -> Result<Vec<JobSnapshot>, PmhError> {
        let jobs = self.db.list_jobs().map_err(se)?;
        let shared = self.lock();
        Ok(jobs
            .into_iter()
            .map(|mut job| {
                let mut speed = 0.0;
                if let Some(r) = shared.running.get(&job.id) {
                    job.downloaded_bytes = job.downloaded_bytes.max(r.stats.downloaded());
                    speed = r.stats.speed();
                }
                let eta = match (job.total_bytes, speed > 1.0) {
                    (Some(t), true) => {
                        Some((t.saturating_sub(job.downloaded_bytes) as f64 / speed).ceil() as u64)
                    }
                    _ => None,
                };
                JobSnapshot {
                    job,
                    speed_bps: speed,
                    eta_secs: eta,
                }
            })
            .collect())
    }

    pub fn snapshot(&self, id: &str) -> Result<Option<JobSnapshot>, PmhError> {
        Ok(self.snapshots()?.into_iter().find(|s| s.job.id == id))
    }

    /// Start queued jobs up to the concurrency limit (priority, then oldest first).
    pub fn schedule(self: &Arc<Self>) {
        loop {
            let id = {
                let shared = self.lock();
                if shared.shutting_down || shared.running.len() >= shared.max_concurrent {
                    return;
                }
                let mut queued = match self.db.list_jobs_in_states(&[JobState::Queued]) {
                    Ok(q) => q,
                    Err(_) => return,
                };
                queued.retain(|j| !shared.running.contains_key(&j.id));
                queued.sort_by(|a, b| {
                    b.priority
                        .cmp(&a.priority)
                        .then(a.created_at.cmp(&b.created_at))
                });
                match queued.first() {
                    Some(j) => j.id.clone(),
                    None => return,
                }
            };
            if self.start(&id).is_err() {
                // Could not start (e.g. invalid transition); avoid a hot loop.
                return;
            }
        }
    }

    fn start(self: &Arc<Self>, id: &str) -> Result<(), PmhError> {
        let (tx, rx) = watch::channel(Signal::Run);
        let job = self.set_state(id, JobState::Downloading, None)?;
        let stats = LiveStats::new(job.downloaded_bytes);
        self.lock().running.insert(
            id.to_string(),
            Running {
                ctl: tx,
                stats: stats.clone(),
            },
        );
        let me = self.clone();
        let id = id.to_string();
        tokio::spawn(async move {
            me.run_job(&id, rx, stats).await;
            me.lock().running.remove(&id);
            me.schedule();
        });
        Ok(())
    }

    async fn run_job(
        self: &Arc<Self>,
        id: &str,
        mut rx: watch::Receiver<Signal>,
        stats: Arc<LiveStats>,
    ) {
        let mut retries = 0u32;
        loop {
            match run_transfer(&self.env, id, rx.clone(), stats.clone()).await {
                Ok(TransferEnd::Completed) => {
                    let _ = self.set_state(id, JobState::Completed, None);
                    return;
                }
                Ok(TransferEnd::Stopped(sig)) => {
                    self.finish_stopped(id, sig);
                    return;
                }
                Err(e) => {
                    let can_retry = e.kind.is_retryable() && retries < self.env.cfg.max_retries;
                    if !can_retry {
                        tracing::warn!(job = id, kind = ?e.kind, "download failed");
                        let _ = self.set_state(id, JobState::Failed, Some((e.kind, &e.message)));
                        return;
                    }
                    let delay = self.env.cfg.backoff(retries, e.retry_after_secs);
                    retries += 1;
                    if self
                        .set_state(id, JobState::Retrying, Some((e.kind, &e.message)))
                        .is_err()
                    {
                        return;
                    }
                    // Wait for the backoff, but react to pause/cancel immediately.
                    let stop = tokio::select! {
                        _ = tokio::time::sleep(delay) => None,
                        _ = wait_signal(&mut rx) => Some(*rx.borrow()),
                    };
                    if let Some(sig) = stop {
                        self.finish_stopped(id, sig);
                        return;
                    }
                    if self.set_state(id, JobState::Downloading, None).is_err() {
                        return;
                    }
                }
            }
        }
    }

    fn finish_stopped(&self, id: &str, sig: Signal) {
        let job = match self.db.get_job(id) {
            Ok(Some(j)) => j,
            _ => return,
        };
        match sig {
            Signal::Pause => {
                let _ = self.set_state(id, JobState::Paused, None);
            }
            Signal::Shutdown => {
                let _ = self.set_state(id, JobState::Interrupted, None);
            }
            Signal::Cancel | Signal::Run => {
                remove_partial(&job);
                let _ = self.db.reset_for_restart(id);
                let _ = self.set_state(id, JobState::Cancelled, None);
            }
        }
    }

    /// Stop all transfers, keeping partial files so they resume on next start.
    pub async fn shutdown(self: &Arc<Self>) {
        let ids: Vec<String> = {
            let mut s = self.lock();
            s.shutting_down = true;
            s.running.keys().cloned().collect()
        };
        for id in &ids {
            self.signal(id, Signal::Shutdown);
        }
        for _ in 0..200 {
            if self.lock().running.is_empty() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    }

    /// Reconcile persisted jobs with the file system after a restart or crash.
    /// Jobs that were mid-transfer are re-queued and resume from their partial file.
    pub fn recover(self: &Arc<Self>) -> Result<RecoveryReport, PmhError> {
        let mut report = RecoveryReport::default();
        let jobs = self.db.list_jobs().map_err(se)?;
        for job in jobs {
            if self.lock().running.contains_key(&job.id) {
                continue;
            }
            match job.state {
                JobState::Verifying => {
                    // Crash between publishing the file and recording completion?
                    let published = job
                        .final_path
                        .as_deref()
                        .map(Path::new)
                        .and_then(|p| std::fs::metadata(p).ok());
                    let temp_gone = job
                        .temp_path
                        .as_deref()
                        .map(|p| !Path::new(p).exists())
                        .unwrap_or(true);
                    match published {
                        Some(m)
                            if temp_gone
                                && job
                                    .total_bytes
                                    .map(|t| t == m.len())
                                    .unwrap_or(m.len() == job.downloaded_bytes) =>
                        {
                            self.set_state(&job.id, JobState::Completed, None)?;
                            report.completed += 1;
                        }
                        _ => {
                            self.set_state(&job.id, JobState::Interrupted, None)?;
                            self.set_state(&job.id, JobState::Queued, None)?;
                            report.requeued += 1;
                        }
                    }
                }
                JobState::Downloading
                | JobState::Retrying
                | JobState::Interrupted
                | JobState::Resolving => {
                    if job.state == JobState::Downloading || job.state == JobState::Retrying {
                        self.set_state(&job.id, JobState::Interrupted, None)?;
                    }
                    self.set_state(&job.id, JobState::Queued, None)?;
                    // The partial file on disk is the source of truth for progress.
                    if let Some(t) = &job.temp_path {
                        if let Ok(m) = std::fs::metadata(t) {
                            self.db.update_progress(&job.id, m.len()).map_err(se)?;
                        }
                    }
                    report.requeued += 1;
                }
                JobState::Completed => {
                    let missing = job
                        .final_path
                        .as_deref()
                        .map(|p| !Path::new(p).exists())
                        .unwrap_or(true);
                    if missing {
                        report.missing_files += 1;
                    }
                }
                _ => {}
            }
        }
        self.schedule();
        Ok(report)
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct RecoveryReport {
    pub requeued: u32,
    pub completed: u32,
    /// Completed jobs whose file no longer exists (reported, never auto-deleted).
    pub missing_files: u32,
}

async fn wait_signal(rx: &mut watch::Receiver<Signal>) {
    loop {
        if *rx.borrow_and_update() != Signal::Run {
            return;
        }
        if rx.changed().await.is_err() {
            std::future::pending::<()>().await;
        }
    }
}

fn remove_partial(job: &DownloadJob) {
    if let Some(t) = &job.temp_path {
        let _ = std::fs::remove_file(t);
    }
}
