mod common;
use common::*;
use pmh_domain::{ErrorKind, JobState};
use pmh_downloader::{AddOutcome, AddRequest, DownloadConfig, DownloadManager};
use pmh_storage::Database;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

fn added(o: AddOutcome) -> pmh_domain::DownloadJob {
    match o {
        AddOutcome::Added(j) => j,
        AddOutcome::Duplicate(_) => panic!("unexpected duplicate"),
    }
}

fn dest(dir: &tempfile::TempDir) -> String {
    dir.path().join("dl").to_string_lossy().into()
}

fn assert_file(path: &str, size: u64, version: u32) {
    let data = std::fs::read(path).unwrap();
    assert_eq!(data.len() as u64, size);
    assert_eq!(data, content(size, version), "file content differs");
}

#[tokio::test]
async fn downloads_a_file_end_to_end() {
    let srv = start_server().await;
    let dir = tempfile::tempdir().unwrap();
    let (m, db) = manager(fast_config());
    let job = added(
        m.add(AddRequest::new(srv.url("/file/300000"), dest(&dir)))
            .unwrap(),
    );
    let done = wait_state(&db, &job.id, JobState::Completed).await;
    assert_eq!(done.total_bytes, Some(300_000));
    assert_eq!(done.downloaded_bytes, 300_000);
    assert_file(done.final_path.as_deref().unwrap(), 300_000, 0);
    assert!(done.completed_at.is_some());
    // no .part left behind
    let leftovers: Vec<_> = std::fs::read_dir(dir.path().join("dl"))
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().ends_with(".part"))
        .collect();
    assert!(leftovers.is_empty());
}

#[tokio::test]
async fn follows_redirects() {
    let srv = start_server().await;
    let dir = tempfile::tempdir().unwrap();
    let (m, db) = manager(fast_config());
    let job = added(
        m.add(AddRequest::new(srv.url("/redirect/5000"), dest(&dir)))
            .unwrap(),
    );
    let done = wait_state(&db, &job.id, JobState::Completed).await;
    assert_file(done.final_path.as_deref().unwrap(), 5000, 0);
}

#[tokio::test]
async fn redirect_loop_fails_cleanly() {
    let srv = start_server().await;
    let dir = tempfile::tempdir().unwrap();
    let (m, db) = manager(fast_config());
    let job = added(
        m.add(AddRequest::new(srv.url("/loop"), dest(&dir)))
            .unwrap(),
    );
    let j = wait_state(&db, &job.id, JobState::Failed).await;
    assert!(j.error_message.unwrap().contains("redirect"));
}

#[tokio::test]
async fn http_errors_map_to_error_kinds() {
    let srv = start_server().await;
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = fast_config();
    cfg.max_retries = 1;
    let (m, db) = manager(cfg);
    for (code, kind) in [
        (403, ErrorKind::AccessDenied),
        (404, ErrorKind::NotFound),
        (429, ErrorKind::RateLimited),
        (500, ErrorKind::Server),
    ] {
        let job = added(
            m.add(AddRequest::new(
                srv.url(&format!("/status/{code}")),
                dest(&dir),
            ))
            .unwrap(),
        );
        let j = wait_state(&db, &job.id, JobState::Failed).await;
        assert_eq!(j.error_kind, Some(kind), "HTTP {code}");
    }
}

#[tokio::test]
async fn non_retryable_errors_do_not_retry() {
    let srv = start_server().await;
    let dir = tempfile::tempdir().unwrap();
    let (m, db) = manager(fast_config());
    let job = added(
        m.add(AddRequest::new(srv.url("/status/404"), dest(&dir)))
            .unwrap(),
    );
    wait_state(&db, &job.id, JobState::Failed).await;
    assert_eq!(db.count_attempts(&job.id).unwrap(), 1);
}

#[tokio::test]
async fn server_errors_are_retried_with_backoff_then_fail() {
    let srv = start_server().await;
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = fast_config();
    cfg.max_retries = 2;
    let (m, db) = manager(cfg);
    let job = added(
        m.add(AddRequest::new(srv.url("/status/500"), dest(&dir)))
            .unwrap(),
    );
    let j = wait_state(&db, &job.id, JobState::Failed).await;
    assert_eq!(j.error_kind, Some(ErrorKind::Server));
    assert_eq!(db.count_attempts(&job.id).unwrap(), 3, "1 try + 2 retries");
}

#[tokio::test]
async fn resumes_after_interrupted_connection_using_range() {
    let srv = start_server().await;
    let dir = tempfile::tempdir().unwrap();
    let (m, db) = manager(fast_config());
    // first call dies after 100k bytes, retry must resume with a Range request
    let job = added(
        m.add(AddRequest::new(
            srv.url("/flaky/400000?fail_after=100000&times=1"),
            dest(&dir),
        ))
        .unwrap(),
    );
    let done = wait_state(&db, &job.id, JobState::Completed).await;
    assert_file(done.final_path.as_deref().unwrap(), 400_000, 0);
    assert!(done.attempt_count >= 2);
}

#[tokio::test]
async fn server_without_range_is_reported_honestly() {
    let srv = start_server().await;
    let dir = tempfile::tempdir().unwrap();
    let (m, db) = manager(fast_config());
    let job = added(
        m.add(AddRequest::new(srv.url("/norange/120000"), dest(&dir)))
            .unwrap(),
    );
    let done = wait_state(&db, &job.id, JobState::Completed).await;
    assert_file(done.final_path.as_deref().unwrap(), 120_000, 0);
    assert_eq!(
        done.accepts_ranges,
        Some(false),
        "must not claim resume support"
    );
}
/// Seed a job that looks like it was interrupted: partial file from `version` already on disk.
#[allow(clippy::too_many_arguments)] // test fixture, every argument is a scenario knob
fn seed_partial(
    db: &Database,
    dir: &tempfile::TempDir,
    id: &str,
    url: String,
    total: u64,
    part: u64,
    version: u32,
    etag: &str,
    state: JobState,
) -> String {
    let dl = dir.path().join("dl");
    std::fs::create_dir_all(&dl).unwrap();
    let part_path = dl.join(format!("{id}.part"));
    std::fs::write(&part_path, content(part, version)).unwrap();
    let mut j = pmh_storage::new_job(
        id.into(),
        url,
        "seeded.bin".into(),
        dl.to_string_lossy().into(),
    );
    j.etag = Some(etag.into());
    j.accepts_ranges = Some(true);
    j.total_bytes = Some(total);
    j.downloaded_bytes = part;
    j.temp_path = Some(part_path.to_string_lossy().into());
    db.insert_job(&j).unwrap();
    db.transition(id, JobState::Queued, None).unwrap();
    if state != JobState::Queued {
        db.transition(id, JobState::Downloading, None).unwrap();
    }
    part_path.to_string_lossy().into()
}

#[tokio::test]
async fn resumes_with_if_range_when_source_unchanged() {
    let srv = start_server().await;
    let dir = tempfile::tempdir().unwrap();
    let (m, db) = manager(fast_config());
    seed_partial(
        &db,
        &dir,
        "r1",
        srv.url("/file/200000"),
        200_000,
        80_000,
        0,
        "\"v0\"",
        JobState::Queued,
    );
    m.schedule();
    let done = wait_state(&db, "r1", JobState::Completed).await;
    assert_file(done.final_path.as_deref().unwrap(), 200_000, 0);
    assert_eq!(
        srv.state
            .range_hits
            .load(std::sync::atomic::Ordering::SeqCst),
        1,
        "resumed with a Range request"
    );
}

#[tokio::test]
async fn changed_source_restarts_instead_of_corrupting() {
    let srv = start_server().await;
    let dir = tempfile::tempdir().unwrap();
    let (m, db) = manager(fast_config());
    srv.state
        .version
        .store(1, std::sync::atomic::Ordering::SeqCst); // server content + ETag changed
    seed_partial(
        &db,
        &dir,
        "c1",
        srv.url("/file/200000"),
        200_000,
        80_000,
        0,
        "\"v0\"",
        JobState::Queued,
    );
    m.schedule();
    let done = wait_state(&db, "c1", JobState::Completed).await;
    // Must be a clean copy of the NEW version, not old bytes spliced with new bytes.
    assert_file(done.final_path.as_deref().unwrap(), 200_000, 1);
}

#[tokio::test]
async fn partial_without_validator_is_never_resumed() {
    let srv = start_server().await;
    let dir = tempfile::tempdir().unwrap();
    let (m, db) = manager(fast_config());
    let dl = dir.path().join("dl");
    std::fs::create_dir_all(&dl).unwrap();
    let part = dl.join("nv.part");
    std::fs::write(&part, vec![0xAAu8; 5000]).unwrap(); // garbage, unknown origin
    let mut j = pmh_storage::new_job(
        "nv".into(),
        srv.url("/file/20000"),
        "nv.bin".into(),
        dl.to_string_lossy().into(),
    );
    j.temp_path = Some(part.to_string_lossy().into());
    j.downloaded_bytes = 5000;
    db.insert_job(&j).unwrap();
    db.transition("nv", JobState::Queued, None).unwrap();
    m.schedule();
    let done = wait_state(&db, "nv", JobState::Completed).await;
    assert_file(done.final_path.as_deref().unwrap(), 20_000, 0);
    assert_eq!(
        srv.state
            .range_hits
            .load(std::sync::atomic::Ordering::SeqCst),
        0
    );
}
#[tokio::test]
async fn invalid_content_range_never_appends() {
    let srv = start_server().await;
    let dir = tempfile::tempdir().unwrap();
    let (m, db) = manager(fast_config());
    let job = added(
        m.add(AddRequest::new(srv.url("/badrange/100000"), dest(&dir)))
            .unwrap(),
    );
    let done = wait_state(&db, &job.id, JobState::Completed).await;
    assert_file(done.final_path.as_deref().unwrap(), 100_000, 0);
}

#[tokio::test]
async fn short_body_with_larger_content_length_is_not_completed() {
    let srv = start_server().await;
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = fast_config();
    cfg.max_retries = 0;
    let (m, db) = manager(cfg);
    let job = added(
        m.add(AddRequest::new(srv.url("/lying/50000"), dest(&dir)))
            .unwrap(),
    );
    let j = wait_state(&db, &job.id, JobState::Failed).await;
    assert_eq!(j.error_kind, Some(ErrorKind::Network));
    assert!(j.final_path.is_none());
}

#[tokio::test]
async fn pause_resume_and_cancel() {
    let srv = start_server().await;
    let dir = tempfile::tempdir().unwrap();
    let (m, db) = manager(fast_config());
    let job = added(
        m.add(AddRequest::new(
            srv.url("/slow/300000?delay_ms=20"),
            dest(&dir),
        ))
        .unwrap(),
    );
    wait_for(&db, &job.id, "downloading", |j| {
        j.state == JobState::Downloading
    })
    .await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    m.pause(&job.id).unwrap();
    let paused = wait_state(&db, &job.id, JobState::Paused).await;
    assert!(paused.downloaded_bytes > 0);
    assert!(paused.downloaded_bytes < 300_000);
    let part_len = std::fs::metadata(paused.temp_path.as_ref().unwrap())
        .unwrap()
        .len();
    assert_eq!(
        part_len, paused.downloaded_bytes,
        "persisted progress equals bytes on disk"
    );

    m.resume(&job.id).unwrap();
    let done = wait_state(&db, &job.id, JobState::Completed).await;
    assert_file(done.final_path.as_deref().unwrap(), 300_000, 0);

    // Cancel path
    let job2 = added(
        m.add(AddRequest::new(
            srv.url("/slow/300000?delay_ms=20&x=2"),
            dest(&dir),
        ))
        .unwrap(),
    );
    wait_for(&db, &job2.id, "downloading", |j| {
        j.state == JobState::Downloading
    })
    .await;
    tokio::time::sleep(Duration::from_millis(150)).await;
    m.cancel(&job2.id).unwrap();
    let c = wait_state(&db, &job2.id, JobState::Cancelled).await;
    assert!(c.final_path.is_none());
    assert!(
        !Path::new(c.temp_path.as_ref().unwrap()).exists(),
        "partial file removed on cancel"
    );
    // retry after cancel starts fresh and completes
    m.retry(&job2.id).unwrap();
    wait_state(&db, &job2.id, JobState::Completed).await;
}

#[tokio::test]
async fn respects_concurrency_limit_and_priority() {
    let srv = start_server().await;
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = fast_config();
    cfg.max_concurrent = 1;
    let (m, db) = manager(cfg);
    let a = added(
        m.add(AddRequest::new(
            srv.url("/slow/100000?delay_ms=20&n=a"),
            dest(&dir),
        ))
        .unwrap(),
    );
    let mut low = AddRequest::new(srv.url("/file/1000?n=low"), dest(&dir));
    low.priority = pmh_domain::JobPriority::Low;
    let low = added(m.add(low).unwrap());
    let mut high = AddRequest::new(srv.url("/file/1000?n=high"), dest(&dir));
    high.priority = pmh_domain::JobPriority::High;
    let high = added(m.add(high).unwrap());

    wait_for(&db, &a.id, "a downloading", |j| {
        j.state == JobState::Downloading
    })
    .await;
    // while A runs, the others must still be queued
    for j in m.snapshots().unwrap() {
        if j.job.id != a.id {
            assert_eq!(j.job.state, JobState::Queued);
        }
    }
    wait_state(&db, &high.id, JobState::Completed).await;
    wait_state(&db, &low.id, JobState::Completed).await;
    let h = db.get_job(&high.id).unwrap().unwrap();
    let l = db.get_job(&low.id).unwrap().unwrap();
    assert!(
        h.completed_at <= l.completed_at,
        "high priority finishes before low"
    );
}

#[tokio::test]
async fn detects_duplicates() {
    let srv = start_server().await;
    let dir = tempfile::tempdir().unwrap();
    let (m, db) = manager(fast_config());
    let url = srv.url("/file/2000");
    let a = added(m.add(AddRequest::new(url.clone(), dest(&dir))).unwrap());
    assert!(matches!(
        m.add(AddRequest::new(url.clone(), dest(&dir))).unwrap(),
        AddOutcome::Duplicate(_)
    ));
    wait_state(&db, &a.id, JobState::Completed).await;
    // Same URL after completion is still reported as a duplicate; explicit opt-in creates a new file.
    let mut again = AddRequest::new(url, dest(&dir));
    again.allow_duplicate = true;
    let b = added(m.add(again).unwrap());
    let done = wait_state(&db, &b.id, JobState::Completed).await;
    assert!(done.final_path.unwrap().ends_with("2000 (1)"));
}

#[tokio::test]
async fn sanitizes_server_supplied_names() {
    let srv = start_server().await;
    let dir = tempfile::tempdir().unwrap();
    let (m, db) = manager(fast_config());
    let job = added(
        m.add(AddRequest::new(srv.url("/cd/3000"), dest(&dir)))
            .unwrap(),
    );
    let done = wait_state(&db, &job.id, JobState::Completed).await;
    let p = done.final_path.unwrap();
    assert_eq!(Path::new(&p).file_name().unwrap(), "Real Name.mp3");
    assert_eq!(Path::new(&p).parent().unwrap(), dir.path().join("dl"));
    assert_eq!(done.mime_type.as_deref(), Some("audio/mpeg"));
}

#[tokio::test]
async fn html_instead_of_media_is_rejected() {
    let srv = start_server().await;
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = fast_config();
    cfg.max_retries = 0;
    let (m, db) = manager(cfg);
    let job = added(
        m.add(AddRequest::new(srv.url("/html/page.mp3"), dest(&dir)))
            .unwrap(),
    );
    let j = wait_state(&db, &job.id, JobState::Failed).await;
    assert_eq!(j.error_kind, Some(ErrorKind::InvalidMedia));
}

#[tokio::test]
async fn sha256_mismatch_discards_file() {
    let srv = start_server().await;
    let dir = tempfile::tempdir().unwrap();
    let (m, db) = manager(fast_config());
    let mut req = AddRequest::new(srv.url("/file/1000"), dest(&dir));
    req.expected_sha256 = Some("00".repeat(32));
    let job = added(m.add(req).unwrap());
    let j = wait_state(&db, &job.id, JobState::Failed).await;
    assert_eq!(j.error_kind, Some(ErrorKind::InvalidMedia));
    let files: Vec<_> = std::fs::read_dir(dir.path().join("dl")).unwrap().collect();
    assert!(
        files.is_empty(),
        "no file published after a failed integrity check"
    );
}

#[tokio::test]
async fn rejects_private_targets_when_policy_is_strict() {
    let srv = start_server().await; // listens on 127.0.0.1
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = fast_config();
    cfg.allow_private_hosts = false;
    let (m, _db) = manager(cfg);
    let err = m
        .add(AddRequest::new(srv.url("/file/10"), dest(&dir)))
        .unwrap_err();
    assert_eq!(err.kind, ErrorKind::AccessDenied);
    assert!(m
        .add(AddRequest::new("file:///etc/passwd", dest(&dir)))
        .is_err());
}

#[tokio::test]
async fn bandwidth_limit_slows_transfer() {
    let srv = start_server().await;
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = fast_config();
    cfg.global_speed_limit_bps = Some(200_000);
    let (m, db) = manager(cfg);
    let t = std::time::Instant::now();
    let job = added(
        m.add(AddRequest::new(srv.url("/file/400000"), dest(&dir)))
            .unwrap(),
    );
    wait_state(&db, &job.id, JobState::Completed).await;
    assert!(
        t.elapsed() >= Duration::from_millis(1500),
        "took {:?}",
        t.elapsed()
    );
}

#[tokio::test]
async fn speed_and_eta_are_reported_while_downloading() {
    let srv = start_server().await;
    let dir = tempfile::tempdir().unwrap();
    let (m, db) = manager(fast_config());
    let job = added(
        m.add(AddRequest::new(
            srv.url("/slow/400000?delay_ms=20"),
            dest(&dir),
        ))
        .unwrap(),
    );
    wait_for(&db, &job.id, "downloading", |j| {
        j.state == JobState::Downloading
    })
    .await;
    let mut saw = false;
    for _ in 0..100 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        let s = m.snapshot(&job.id).unwrap().unwrap();
        if s.speed_bps > 0.0 && s.eta_secs.is_some() {
            saw = true;
            break;
        }
    }
    m.cancel(&job.id).unwrap();
    assert!(saw, "speed and ETA should be available during a transfer");
}

// ---- recovery -------------------------------------------------------------

#[tokio::test]
async fn recovers_after_restart_and_resumes_partial_file() {
    let srv = start_server().await;
    let dir = tempfile::tempdir().unwrap();
    let dbfile = dir.path().join("pmh.db");
    let id;
    {
        let db = Arc::new(Database::open(&dbfile).unwrap());
        let m = DownloadManager::new(db.clone(), fast_config()).unwrap();
        let job = added(
            m.add(AddRequest::new(
                srv.url("/slow/300000?delay_ms=20"),
                dest(&dir),
            ))
            .unwrap(),
        );
        id = job.id.clone();
        wait_for(&db, &id, "downloading", |j| {
            j.state == JobState::Downloading
        })
        .await;
        tokio::time::sleep(Duration::from_millis(1400)).await;
        // Simulate a clean app exit.
        m.shutdown().await;
        let j = db.get_job(&id).unwrap().unwrap();
        assert_eq!(j.state, JobState::Interrupted);
        assert!(j.downloaded_bytes > 0);
    }
    // "Restart": new manager, same database.
    let db = Arc::new(Database::open(&dbfile).unwrap());
    let m = DownloadManager::new(db.clone(), fast_config()).unwrap();
    let report = m.recover().unwrap();
    assert_eq!(report.requeued, 1);
    let done = wait_state(&db, &id, JobState::Completed).await;
    assert_file(done.final_path.as_deref().unwrap(), 300_000, 0);
    assert_eq!(
        srv.state
            .range_hits
            .load(std::sync::atomic::Ordering::SeqCst),
        1,
        "resumed via Range after restart"
    );
}

#[tokio::test]
async fn recovers_from_crash_while_downloading() {
    let srv = start_server().await;
    let dir = tempfile::tempdir().unwrap();
    let dbfile = dir.path().join("pmh.db");
    {
        // Process "dies" while the DB says Downloading with a partial file on disk.
        let db = Database::open(&dbfile).unwrap();
        seed_partial(
            &db,
            &dir,
            "x1",
            srv.url("/file/300000"),
            300_000,
            120_000,
            0,
            "\"v0\"",
            JobState::Downloading,
        );
        assert_eq!(
            db.get_job("x1").unwrap().unwrap().state,
            JobState::Downloading
        );
    }
    let db = Arc::new(Database::open(&dbfile).unwrap());
    let m = DownloadManager::new(db.clone(), fast_config()).unwrap();
    let report = m.recover().unwrap();
    assert_eq!(report.requeued, 1);
    let done = wait_state(&db, "x1", JobState::Completed).await;
    assert_file(done.final_path.as_deref().unwrap(), 300_000, 0);
    assert_eq!(
        srv.state
            .range_hits
            .load(std::sync::atomic::Ordering::SeqCst),
        1
    );
}
#[tokio::test]
async fn recovery_completes_job_when_crash_happened_after_publish() {
    let dir = tempfile::tempdir().unwrap();
    let dl = dir.path().join("dl");
    std::fs::create_dir_all(&dl).unwrap();
    let final_path = dl.join("song.mp3");
    std::fs::write(&final_path, vec![7u8; 1234]).unwrap();

    let db = Arc::new(Database::open_in_memory().unwrap());
    let mut j = pmh_storage::new_job(
        "v1".into(),
        "http://127.0.0.1:9/song.mp3".into(),
        "song.mp3".into(),
        dl.to_string_lossy().into(),
    );
    j.total_bytes = Some(1234);
    j.downloaded_bytes = 1234;
    j.final_path = Some(final_path.to_string_lossy().into());
    j.temp_path = Some(dl.join("song.mp3.v1.part").to_string_lossy().into());
    db.insert_job(&j).unwrap();
    db.transition("v1", JobState::Queued, None).unwrap();
    db.transition("v1", JobState::Downloading, None).unwrap();
    db.transition("v1", JobState::Verifying, None).unwrap();

    let m = DownloadManager::new(db.clone(), fast_config()).unwrap();
    let report = m.recover().unwrap();
    assert_eq!(report.completed, 1);
    assert_eq!(
        db.get_job("v1").unwrap().unwrap().state,
        JobState::Completed
    );
    assert!(final_path.exists());
}

#[tokio::test]
async fn recovery_reports_missing_files_without_deleting_anything() {
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open_in_memory().unwrap());
    let mut j = pmh_storage::new_job(
        "m1".into(),
        "http://127.0.0.1:9/x.bin".into(),
        "x.bin".into(),
        dir.path().to_string_lossy().into(),
    );
    j.final_path = Some(dir.path().join("gone.bin").to_string_lossy().into());
    db.insert_job(&j).unwrap();
    db.transition("m1", JobState::Queued, None).unwrap();
    db.transition("m1", JobState::Downloading, None).unwrap();
    db.transition("m1", JobState::Verifying, None).unwrap();
    db.transition("m1", JobState::Completed, None).unwrap();
    let m = DownloadManager::new(
        db.clone(),
        DownloadConfig {
            allow_private_hosts: true,
            ..Default::default()
        },
    )
    .unwrap();
    let report = m.recover().unwrap();
    assert_eq!(report.missing_files, 1);
    assert_eq!(
        db.get_job("m1").unwrap().unwrap().state,
        JobState::Completed
    );
}
