//! Single-job transfer: ranged resume, streaming to a `.part` file,
//! verification and atomic publication.

use crate::config::DownloadConfig;
use crate::rate::RateLimiter;
use futures_util::StreamExt;
use pmh_domain::filename::{
    extension_for_mime, file_name_from_content_disposition, sanitize_file_name,
};
use pmh_domain::url_policy::parse_download_url;
use pmh_domain::{DownloadJob, ErrorKind, JobState, PmhError};
use pmh_net::*;
use pmh_storage::{Database, JobMeta};
use reqwest::header::{
    HeaderMap, ACCEPT_RANGES, CONTENT_DISPOSITION, CONTENT_ENCODING, CONTENT_LENGTH, CONTENT_RANGE,
    CONTENT_TYPE, ETAG, IF_RANGE, LAST_MODIFIED, RANGE,
};
use reqwest::StatusCode;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncSeekExt, AsyncWriteExt, BufWriter};
use tokio::sync::watch;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Signal {
    Run,
    Pause,
    Cancel,
    /// Application is closing; keep the partial file and mark Interrupted.
    Shutdown,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum TransferEnd {
    Completed,
    Stopped(Signal),
}

pub(crate) struct TransferEnv {
    pub db: Arc<Database>,
    pub client: reqwest::Client,
    pub cfg: DownloadConfig,
    pub net: pmh_net::NetConfig,
    pub global_limit: Arc<RateLimiter>,
}

/// Live, in-memory progress used for speed/ETA (not persisted).
#[derive(Debug)]
pub struct LiveStats {
    downloaded: AtomicU64,
    sample: Mutex<Sample>,
}

#[derive(Debug)]
struct Sample {
    at: Instant,
    bytes: u64,
    speed: f64,
}

impl LiveStats {
    pub fn new(initial: u64) -> Arc<Self> {
        Arc::new(Self {
            downloaded: AtomicU64::new(initial),
            sample: Mutex::new(Sample {
                at: Instant::now(),
                bytes: initial,
                speed: 0.0,
            }),
        })
    }

    pub fn downloaded(&self) -> u64 {
        self.downloaded.load(Ordering::Relaxed)
    }

    pub(crate) fn set(&self, n: u64) {
        self.downloaded.store(n, Ordering::Relaxed);
        let mut s = self.sample.lock().unwrap_or_else(|p| p.into_inner());
        let dt = s.at.elapsed().as_secs_f64();
        if dt >= 0.5 {
            let inst = n.saturating_sub(s.bytes) as f64 / dt;
            s.speed = if s.speed == 0.0 {
                inst
            } else {
                0.7 * s.speed + 0.3 * inst
            };
            s.at = Instant::now();
            s.bytes = n;
        }
    }

    /// Bytes/second, decaying to zero when no data has arrived recently.
    pub fn speed(&self) -> f64 {
        let s = self.sample.lock().unwrap_or_else(|p| p.into_inner());
        if s.at.elapsed() > Duration::from_secs(3) {
            0.0
        } else {
            s.speed
        }
    }
}

pub(crate) fn temp_path_for(job: &DownloadJob) -> PathBuf {
    match &job.temp_path {
        Some(p) => PathBuf::from(p),
        None => {
            let short: String = job.id.chars().take(8).collect();
            Path::new(&job.dest_dir).join(format!(
                "{}.{}.part",
                sanitize_file_name(&job.file_name),
                short
            ))
        }
    }
}

fn io_err(e: std::io::Error, what: &str) -> PmhError {
    let kind = match e.kind() {
        std::io::ErrorKind::StorageFull | std::io::ErrorKind::QuotaExceeded => {
            ErrorKind::InsufficientStorage
        }
        std::io::ErrorKind::PermissionDenied => ErrorKind::PlatformRestriction,
        _ => ErrorKind::Storage,
    };
    PmhError::new(kind, format!("{what}: {e}"))
}

fn validator(job: &DownloadJob) -> Option<String> {
    match &job.etag {
        Some(e) if !e.starts_with("W/") => Some(e.clone()),
        _ => job.last_modified.clone(),
    }
}

fn db_err(e: pmh_storage::StorageError) -> PmhError {
    e.into()
}

fn current_signal(rx: &watch::Receiver<Signal>) -> Signal {
    *rx.borrow()
}

pub(crate) async fn run_transfer(
    env: &TransferEnv,
    job_id: &str,
    mut ctl: watch::Receiver<Signal>,
    stats: Arc<LiveStats>,
) -> Result<TransferEnd, PmhError> {
    let mut job = env
        .db
        .get_job(job_id)
        .map_err(db_err)?
        .ok_or_else(|| PmhError::new(ErrorKind::Internal, "job disappeared"))?;
    let url = parse_download_url(&job.url)?;
    check_hop(&url, env.cfg.allow_private_hosts)?;

    tokio::fs::create_dir_all(&job.dest_dir)
        .await
        .map_err(|e| io_err(e, "Cannot create the download folder"))?;
    let temp = temp_path_for(&job);
    if job.temp_path.is_none() {
        env.db
            .update_meta(
                &job.id,
                &JobMeta {
                    temp_path: Some(Some(temp.to_string_lossy().into())),
                    ..Default::default()
                },
            )
            .map_err(db_err)?;
        job.temp_path = Some(temp.to_string_lossy().into());
    }

    let mut part_len = tokio::fs::metadata(&temp)
        .await
        .map(|m| m.len())
        .unwrap_or(0);

    // A complete partial file left by a crash right before verification.
    if let Some(total) = job.total_bytes {
        if part_len == total && total > 0 {
            stats.set(part_len);
            return finalize(env, &job, &temp, part_len)
                .await
                .map(|_| TransferEnd::Completed);
        }
        if part_len > total {
            part_len = 0; // corrupt, restart
        }
    }

    // Round 0 tries to resume; round 1 is a clean restart if that is unsafe.
    let mut allow_resume =
        part_len > 0 && job.accepts_ranges != Some(false) && validator(&job).is_some();
    for round in 0..2 {
        let mut headers = HeaderMap::new();
        let mut start = 0u64;
        if allow_resume {
            if let (Some(v), Some(rv)) = (validator(&job), hv(&format!("bytes={part_len}-"))) {
                if let Some(ifr) = hv(&v) {
                    headers.insert(RANGE, rv);
                    headers.insert(IF_RANGE, ifr);
                    start = part_len;
                }
            }
        }

        let attempt = env.db.begin_attempt(&job.id, start).map_err(db_err)?;

        // Connect (cancellable).
        let sent = tokio::select! {
            biased;
            _ = wait_for_stop(&mut ctl) => {
                let _ = env.db.end_attempt(attempt, start, None, "stopped", None);
                return Ok(TransferEnd::Stopped(current_signal(&ctl)));
            }
            r = get_following_redirects(&env.client, &url, &headers, &env.net) => r,
        };
        let (resp, _final_url) = match sent {
            Ok(v) => v,
            Err(e) => {
                let _ = env
                    .db
                    .end_attempt(attempt, start, None, "error", Some(&e.message));
                return Err(e);
            }
        };
        let status = resp.status();
        let rh = resp.headers().clone();

        if status == StatusCode::RANGE_NOT_SATISFIABLE {
            let _ = env
                .db
                .end_attempt(attempt, start, Some(416), "range_not_satisfiable", None);
            if round == 0 && allow_resume {
                allow_resume = false;
                continue;
            }
            return Err(status_to_error(status, &rh));
        }
        if !(status == StatusCode::OK || status == StatusCode::PARTIAL_CONTENT) {
            let e = status_to_error(status, &rh);
            let _ = env.db.end_attempt(
                attempt,
                start,
                Some(status.as_u16()),
                "http_error",
                Some(&e.message),
            );
            return Err(e);
        }

        // Decide where the body starts and validate the server's answer.
        let mut write_from = 0u64;
        let mut total: Option<u64> = None;
        if status == StatusCode::PARTIAL_CONTENT {
            let cr = header_str(&rh, CONTENT_RANGE).and_then(|v| parse_content_range(&v));
            match cr {
                Some(cr) if start > 0 && cr.start == start => {
                    write_from = start;
                    total = cr.total;
                    if let (Some(t), Some(expected)) = (cr.total, job.total_bytes) {
                        if t != expected {
                            // Source changed size: do not splice two versions.
                            let _ = env.db.end_attempt(
                                attempt,
                                start,
                                Some(206),
                                "source_changed",
                                None,
                            );
                            if round == 0 {
                                allow_resume = false;
                                continue;
                            }
                        }
                    }
                }
                _ => {
                    let _ =
                        env.db
                            .end_attempt(attempt, start, Some(206), "bad_content_range", None);
                    if round == 0 && allow_resume {
                        allow_resume = false;
                        continue;
                    }
                    return Err(PmhError::new(
                        ErrorKind::ResumeUnavailable,
                        "The server sent an invalid Content-Range response",
                    ));
                }
            }
        } else if let Some(len) =
            header_str(&rh, CONTENT_LENGTH).and_then(|v| v.parse::<u64>().ok())
        {
            // 200: full body (also when a resume attempt was ignored or the source changed).
            total = Some(len);
        }

        // Content-Encoding makes Content-Length unreliable for the decoded body.
        let encoded = header_str(&rh, CONTENT_ENCODING)
            .map(|v| !v.eq_ignore_ascii_case("identity"))
            .unwrap_or(false);
        if encoded {
            total = None;
        }

        let mime = header_str(&rh, CONTENT_TYPE).map(|v| {
            v.split(';')
                .next()
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase()
        });
        if let Some(m) = &mime {
            if m == "text/html" && looks_like_binary_name(&job.file_name, &job.url) {
                let _ = env.db.end_attempt(
                    attempt,
                    start,
                    Some(status.as_u16()),
                    "html_instead_of_file",
                    None,
                );
                return Err(PmhError::new(
                    ErrorKind::InvalidMedia,
                    "The server returned a web page instead of a file. The link may require sign-in or have expired.",
                ));
            }
        }

        let accepts = status == StatusCode::PARTIAL_CONTENT
            || header_str(&rh, ACCEPT_RANGES)
                .map(|v| v.eq_ignore_ascii_case("bytes"))
                .unwrap_or(false);
        let mut meta = JobMeta {
            total_bytes: Some(total),
            etag: Some(header_str(&rh, ETAG)),
            last_modified: Some(header_str(&rh, LAST_MODIFIED)),
            mime_type: Some(mime.clone()),
            accepts_ranges: Some(Some(accepts)),
            ..Default::default()
        };
        if !job.name_locked && write_from == 0 {
            if let Some(n) = header_str(&rh, CONTENT_DISPOSITION)
                .and_then(|v| file_name_from_content_disposition(&v))
            {
                let n = sanitize_file_name(&n);
                meta.file_name = Some(n.clone());
                job.file_name = n;
            } else if !job.file_name.contains('.') {
                if let Some(ext) = mime.as_deref().and_then(extension_for_mime) {
                    let n = format!("{}.{}", job.file_name, ext);
                    meta.file_name = Some(n.clone());
                    job.file_name = n;
                }
            }
        }
        env.db.update_meta(&job.id, &meta).map_err(db_err)?;
        job.total_bytes = total;
        job.etag = header_str(&rh, ETAG);
        job.last_modified = header_str(&rh, LAST_MODIFIED);
        job.accepts_ranges = Some(accepts);

        // Disk space.
        if let Some(t) = total {
            let need = t.saturating_sub(write_from);
            let dir = PathBuf::from(&job.dest_dir);
            if let Ok(avail) = fs4::available_space(&dir) {
                if need.saturating_add(env.cfg.disk_margin_bytes) > avail {
                    let _ = env.db.end_attempt(
                        attempt,
                        write_from,
                        Some(status.as_u16()),
                        "no_space",
                        None,
                    );
                    return Err(PmhError::new(
                        ErrorKind::InsufficientStorage,
                        format!(
                            "Not enough free space: {} MB needed, {} MB available",
                            need / 1_048_576,
                            avail / 1_048_576
                        ),
                    ));
                }
            }
        }

        // Open the partial file positioned at `write_from`.
        let mut file = tokio::fs::OpenOptions::new()
            .create(true)
            // Existing bytes are kept; set_len below trims to the resume offset.
            .truncate(false)
            .write(true)
            .open(&temp)
            .await
            .map_err(|e| io_err(e, "Cannot open the temporary file"))?;
        file.set_len(write_from)
            .await
            .map_err(|e| io_err(e, "Cannot prepare the temporary file"))?;
        file.seek(std::io::SeekFrom::Start(write_from))
            .await
            .map_err(|e| io_err(e, "Cannot seek"))?;
        let mut writer = BufWriter::with_capacity(256 * 1024, file);

        let job_limit = RateLimiter::new(job.speed_limit_bps);
        let mut done = write_from;
        stats.set(done);
        let mut last_persist = Instant::now();
        let mut stream = resp.bytes_stream();
        let mut stopped: Option<Signal> = None;
        let mut failure: Option<PmhError> = None;

        loop {
            tokio::select! {
                biased;
                _ = wait_for_stop(&mut ctl) => { stopped = Some(current_signal(&ctl)); break; }
                next = tokio::time::timeout(env.cfg.read_timeout, stream.next()) => {
                    match next {
                        Err(_) => { failure = Some(PmhError::new(ErrorKind::Network, "The connection stalled (no data received)")); break; }
                        Ok(None) => break,
                        Ok(Some(Err(e))) => { failure = Some(map_reqwest_err(e)); break; }
                        Ok(Some(Ok(chunk))) => {
                            let n = chunk.len() as u64;
                            env.global_limit.acquire(n).await;
                            job_limit.acquire(n).await;
                            if let Err(e) = writer.write_all(&chunk).await {
                                failure = Some(io_err(e, "Cannot write to disk"));
                                break;
                            }
                            done += n;
                            stats.set(done);
                            if last_persist.elapsed() >= Duration::from_secs(1) {
                                last_persist = Instant::now();
                                // Only persist bytes that are really on disk.
                                if writer.flush().await.is_ok() {
                                    let _ = env.db.update_progress(&job.id, done);
                                }
                            }
                        }
                    }
                }
            }
        }

        // Always make the partial data durable so a later resume can use it.
        let flushed = writer.flush().await;
        let synced = match flushed {
            Ok(()) => writer.get_ref().sync_data().await,
            Err(e) => Err(e),
        };
        drop(writer);
        let _ = env.db.update_progress(&job.id, done);

        if let Some(sig) = stopped {
            let _ = env
                .db
                .end_attempt(attempt, done, Some(status.as_u16()), "stopped", None);
            return Ok(TransferEnd::Stopped(sig));
        }
        if let Some(e) = failure {
            let _ = env.db.end_attempt(
                attempt,
                done,
                Some(status.as_u16()),
                "error",
                Some(&e.message),
            );
            return Err(e);
        }
        if let Err(e) = synced {
            return Err(io_err(e, "Cannot flush to disk"));
        }

        // Size validation.
        if let Some(t) = total {
            if done != t {
                let _ =
                    env.db
                        .end_attempt(attempt, done, Some(status.as_u16()), "size_mismatch", None);
                if done > t {
                    let _ = tokio::fs::remove_file(&temp).await;
                    let _ = env.db.reset_for_restart(&job.id);
                }
                return Err(PmhError::new(
                    ErrorKind::Network,
                    format!(
                        "The download ended early or with the wrong size ({done} of {t} bytes)"
                    ),
                ));
            }
        }
        let _ = env
            .db
            .end_attempt(attempt, done, Some(status.as_u16()), "ok", None);
        return finalize(env, &job, &temp, done)
            .await
            .map(|_| TransferEnd::Completed);
    }
    Err(PmhError::new(
        ErrorKind::ResumeUnavailable,
        "Could not resume or restart the download",
    ))
}

async fn wait_for_stop(ctl: &mut watch::Receiver<Signal>) {
    loop {
        if *ctl.borrow_and_update() != Signal::Run {
            return;
        }
        if ctl.changed().await.is_err() {
            // Sender dropped: treat as shutdown.
            std::future::pending::<()>().await;
        }
    }
}

fn looks_like_binary_name(file_name: &str, url: &str) -> bool {
    let name = file_name
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    let from_url = url
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    const EXT: [&str; 20] = [
        "mp3", "m4a", "flac", "wav", "ogg", "mp4", "mkv", "webm", "avi", "mov", "jpg", "jpeg",
        "png", "gif", "webp", "zip", "7z", "rar", "pdf", "exe",
    ];
    EXT.contains(&name.as_str()) || EXT.contains(&from_url.as_str())
}

/// Verify and atomically publish the finished temp file.
async fn finalize(
    env: &TransferEnv,
    job: &DownloadJob,
    temp: &Path,
    size: u64,
) -> Result<(), PmhError> {
    env.db
        .transition(&job.id, JobState::Verifying, None)
        .map_err(db_err)?;

    let actual = tokio::fs::metadata(temp)
        .await
        .map_err(|e| io_err(e, "Cannot read the downloaded file"))?
        .len();
    if actual != size {
        return Err(PmhError::new(
            ErrorKind::InvalidMedia,
            "The downloaded file size does not match",
        ));
    }
    if let Some(expected) = &job.expected_sha256 {
        let got = sha256_file(temp)
            .await
            .map_err(|e| io_err(e, "Cannot hash the downloaded file"))?;
        if !got.eq_ignore_ascii_case(expected) {
            let _ = tokio::fs::remove_file(temp).await;
            let _ = env.db.reset_for_restart(&job.id);
            return Err(PmhError::new(
                ErrorKind::InvalidMedia,
                "The downloaded file failed its SHA-256 integrity check and was discarded",
            ));
        }
    }

    // Reserve a unique final name atomically (create_new), record it, then rename over the reservation.
    let dir = PathBuf::from(&job.dest_dir);
    let target = reserve_unique(&dir, &sanitize_file_name(&job.file_name))
        .await
        .map_err(|e| io_err(e, "Cannot create the destination file"))?;
    env.db
        .update_meta(
            &job.id,
            &JobMeta {
                final_path: Some(Some(target.to_string_lossy().into())),
                ..Default::default()
            },
        )
        .map_err(db_err)?;
    tokio::fs::rename(temp, &target)
        .await
        .map_err(|e| io_err(e, "Cannot publish the downloaded file"))?;
    Ok(())
}

async fn sha256_file(p: &Path) -> std::io::Result<String> {
    use tokio::io::AsyncReadExt;
    let mut f = tokio::fs::File::open(p).await?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = f.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

async fn reserve_unique(dir: &Path, name: &str) -> std::io::Result<PathBuf> {
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    for n in 0..10_000u32 {
        let candidate = if n == 0 {
            name.to_string()
        } else {
            format!("{stem} ({n}){ext}")
        };
        let path = dir.join(&candidate);
        match tokio::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .await
        {
            Ok(_) => return Ok(path),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "too many files with the same name",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn unique_names_never_overwrite() {
        let d = tempfile::tempdir().unwrap();
        let a = reserve_unique(d.path(), "song.mp3").await.unwrap();
        let b = reserve_unique(d.path(), "song.mp3").await.unwrap();
        let c = reserve_unique(d.path(), "noext").await.unwrap();
        let c2 = reserve_unique(d.path(), "noext").await.unwrap();
        assert_eq!(a.file_name().unwrap(), "song.mp3");
        assert_eq!(b.file_name().unwrap(), "song (1).mp3");
        assert_eq!(c.file_name().unwrap(), "noext");
        assert_eq!(c2.file_name().unwrap(), "noext (1)");
    }

    #[test]
    fn html_guard_only_for_binary_names() {
        assert!(looks_like_binary_name("a.mp3", "https://x/a"));
        assert!(looks_like_binary_name("download", "https://x/a.zip?x=1"));
        assert!(!looks_like_binary_name("page", "https://x/page"));
    }
}
