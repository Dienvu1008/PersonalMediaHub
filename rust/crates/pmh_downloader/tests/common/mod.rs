//! Local HTTP server that simulates the failure modes the downloader must survive.
#![allow(dead_code)]

use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use pmh_domain::{DownloadJob, JobState};
use pmh_downloader::{DownloadConfig, DownloadManager};
use pmh_storage::Database;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

#[derive(Default)]
pub struct ServerState {
    /// Bumping this changes the ETag and the content bytes of /file.
    pub version: AtomicU32,
    pub hits: AtomicUsize,
    pub range_hits: AtomicUsize,
    pub flaky_calls: AtomicUsize,
}

pub fn byte_at(i: u64, version: u32) -> u8 {
    ((i.wrapping_mul(31) + 7 + version as u64) % 251) as u8
}

pub fn content(size: u64, version: u32) -> Vec<u8> {
    (0..size).map(|i| byte_at(i, version)).collect()
}

pub struct TestServer {
    pub base: String,
    pub state: Arc<ServerState>,
}

impl TestServer {
    pub fn url(&self, path: &str) -> String {
        format!("{}{}", self.base, path)
    }
}

pub async fn start_server() -> TestServer {
    let state = Arc::new(ServerState::default());
    let app = Router::new()
        .route("/file/:size", get(file))
        .route("/norange/:size", get(norange))
        .route("/flaky/:size", get(flaky))
        .route("/slow/:size", get(slow))
        .route("/status/:code", get(status))
        .route("/redirect/:size", get(redirect))
        .route("/loop", get(redirect_loop))
        .route("/badrange/:size", get(badrange))
        .route("/lying/:size", get(lying_length))
        .route("/html/page.mp3", get(html))
        .route("/cd/:size", get(content_disposition))
        .route("/bump", get(bump))
        .with_state(state.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    TestServer {
        base: format!("http://{addr}"),
        state,
    }
}

fn etag(v: u32) -> String {
    format!("\"v{v}\"")
}

/// Parse `bytes=N-` (open ended) from the request.
fn range_start(h: &HeaderMap) -> Option<u64> {
    let v = h.get(header::RANGE)?.to_str().ok()?;
    v.strip_prefix("bytes=")?.strip_suffix('-')?.parse().ok()
}

fn body_of(size: u64, from: u64, version: u32) -> Body {
    Body::from(
        (from..size)
            .map(|i| byte_at(i, version))
            .collect::<Vec<u8>>(),
    )
}

async fn file(State(st): State<Arc<ServerState>>, Path(size): Path<u64>, h: HeaderMap) -> Response {
    st.hits.fetch_add(1, Ordering::SeqCst);
    let v = st.version.load(Ordering::SeqCst);
    let tag = etag(v);
    let mut start = range_start(&h).unwrap_or(0);
    let mut partial = h.get(header::RANGE).is_some();
    if let Some(ifr) = h.get(header::IF_RANGE).and_then(|v| v.to_str().ok()) {
        if ifr != tag {
            // Validator mismatch: ignore the range and send the full new representation.
            partial = false;
            start = 0;
        }
    }
    if partial {
        st.range_hits.fetch_add(1, Ordering::SeqCst);
        if start >= size {
            return (
                StatusCode::RANGE_NOT_SATISFIABLE,
                [(header::CONTENT_RANGE, format!("bytes */{size}"))],
            )
                .into_response();
        }
        return Response::builder()
            .status(StatusCode::PARTIAL_CONTENT)
            .header(header::ETAG, tag)
            .header(header::ACCEPT_RANGES, "bytes")
            .header(header::CONTENT_TYPE, "application/octet-stream")
            .header(
                header::CONTENT_RANGE,
                format!("bytes {start}-{}/{size}", size - 1),
            )
            .header(header::CONTENT_LENGTH, size - start)
            .body(body_of(size, start, v))
            .unwrap();
    }
    Response::builder()
        .status(200)
        .header(header::ETAG, tag)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .header(header::CONTENT_LENGTH, size)
        .body(body_of(size, 0, v))
        .unwrap()
}

/// No Range support and no validators at all.
async fn norange(State(st): State<Arc<ServerState>>, Path(size): Path<u64>) -> Response {
    st.hits.fetch_add(1, Ordering::SeqCst);
    Response::builder()
        .status(200)
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .header(header::CONTENT_LENGTH, size)
        .body(body_of(size, 0, 0))
        .unwrap()
}

/// Sends `fail_after` bytes and then drops the connection, for the first `times` calls.
async fn flaky(
    State(st): State<Arc<ServerState>>,
    Path(size): Path<u64>,
    Query(q): Query<HashMap<String, String>>,
    h: HeaderMap,
) -> Response {
    let fail_after: u64 = q
        .get("fail_after")
        .and_then(|v| v.parse().ok())
        .unwrap_or(size / 2);
    let times: usize = q.get("times").and_then(|v| v.parse().ok()).unwrap_or(1);
    let call = st.flaky_calls.fetch_add(1, Ordering::SeqCst);
    let start = range_start(&h).unwrap_or(0);
    let partial = h.get(header::RANGE).is_some() && start < size;
    let remaining = size - start;
    let tag = etag(0);

    let mut b = Response::builder()
        .header(header::ETAG, tag)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .header(header::CONTENT_LENGTH, remaining);
    b = if partial {
        b.status(206).header(
            header::CONTENT_RANGE,
            format!("bytes {start}-{}/{size}", size - 1),
        )
    } else {
        b.status(200)
    };
    if call < times {
        let n = fail_after.min(remaining);
        let stream = async_stream::stream! {
            yield Ok::<_, std::io::Error>(axum::body::Bytes::from((start..start + n).map(|i| byte_at(i, 0)).collect::<Vec<u8>>()));
            tokio::time::sleep(Duration::from_millis(50)).await;
            yield Err(std::io::Error::new(std::io::ErrorKind::ConnectionReset, "simulated reset"));
        };
        return b.body(Body::from_stream(stream)).unwrap();
    }
    b.body(body_of(size, start, 0)).unwrap()
}

/// Streams `size` bytes in 1 KiB chunks with a delay between chunks (`delay_ms`, default 20).
async fn slow(
    State(st): State<Arc<ServerState>>,
    Path(size): Path<u64>,
    Query(q): Query<HashMap<String, String>>,
    h: HeaderMap,
) -> Response {
    if h.get(header::RANGE).is_some() {
        st.range_hits.fetch_add(1, Ordering::SeqCst);
    }
    let delay: u64 = q.get("delay_ms").and_then(|v| v.parse().ok()).unwrap_or(20);
    let start = range_start(&h).unwrap_or(0).min(size);
    let partial = h.get(header::RANGE).is_some();
    let mut b = Response::builder()
        .header(header::ETAG, etag(0))
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .header(header::CONTENT_LENGTH, size - start);
    b = if partial {
        b.status(206).header(
            header::CONTENT_RANGE,
            format!("bytes {start}-{}/{size}", size - 1),
        )
    } else {
        b.status(200)
    };
    let stream = async_stream::stream! {
        let mut pos = start;
        while pos < size {
            let end = (pos + 1024).min(size);
            yield Ok::<_, std::io::Error>(axum::body::Bytes::from((pos..end).map(|i| byte_at(i, 0)).collect::<Vec<u8>>()));
            pos = end;
            tokio::time::sleep(Duration::from_millis(delay)).await;
        }
    };
    b.body(Body::from_stream(stream)).unwrap()
}

async fn status(Path(code): Path<u16>) -> Response {
    let mut r = Response::builder().status(code);
    if code == 429 {
        r = r.header(header::RETRY_AFTER, "0");
    }
    r.body(Body::from("nope")).unwrap()
}

async fn redirect(Path(size): Path<u64>) -> Response {
    Response::builder()
        .status(302)
        .header(
            header::LOCATION,
            HeaderValue::from_str(&format!("/file/{size}")).unwrap(),
        )
        .body(Body::empty())
        .unwrap()
}

async fn redirect_loop() -> Response {
    Response::builder()
        .status(302)
        .header(header::LOCATION, "/loop")
        .body(Body::empty())
        .unwrap()
}

/// Always answers range requests with a Content-Range that starts at the wrong offset.
async fn badrange(
    State(st): State<Arc<ServerState>>,
    Path(size): Path<u64>,
    h: HeaderMap,
) -> Response {
    let tag = etag(0);
    if h.get(header::RANGE).is_some() {
        return Response::builder()
            .status(206)
            .header(header::ETAG, tag)
            .header(
                header::CONTENT_RANGE,
                format!("bytes 0-{}/{size}", size - 1),
            )
            .header(header::CONTENT_LENGTH, size)
            .body(body_of(size, 0, 0))
            .unwrap();
    }
    if st.flaky_calls.fetch_add(1, Ordering::SeqCst) > 0 {
        return Response::builder()
            .status(200)
            .header(header::ETAG, tag)
            .header(header::ACCEPT_RANGES, "bytes")
            .header(header::CONTENT_LENGTH, size)
            .body(body_of(size, 0, 0))
            .unwrap();
    }
    // First request: connection dies midway so the client has a partial file.
    let n = size / 2;
    let stream = async_stream::stream! {
        yield Ok::<_, std::io::Error>(axum::body::Bytes::from((0..n).map(|i| byte_at(i, 0)).collect::<Vec<u8>>()));
        tokio::time::sleep(Duration::from_millis(50)).await;
        yield Err(std::io::Error::new(std::io::ErrorKind::ConnectionReset, "reset"));
    };
    Response::builder()
        .status(200)
        .header(header::ETAG, tag)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_LENGTH, size)
        .body(Body::from_stream(stream))
        .unwrap()
}

/// Declares a larger Content-Length than it sends, then closes cleanly.
async fn lying_length(Path(size): Path<u64>) -> Response {
    let stream = async_stream::stream! {
        yield Ok::<_, std::io::Error>(axum::body::Bytes::from(vec![1u8; (size / 2) as usize]));
    };
    Response::builder()
        .status(200)
        .header(header::CONTENT_LENGTH, size)
        .body(Body::from_stream(stream))
        .unwrap()
}

async fn html() -> Response {
    Response::builder()
        .status(200)
        .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
        .body(Body::from("<html>please sign in</html>"))
        .unwrap()
}

async fn content_disposition(Path(size): Path<u64>) -> Response {
    Response::builder()
        .status(200)
        .header(header::CONTENT_TYPE, "audio/mpeg")
        .header(
            header::CONTENT_DISPOSITION,
            "attachment; filename=\"../evil/Real Name.mp3\"",
        )
        .header(header::CONTENT_LENGTH, size)
        .body(body_of(size, 0, 0))
        .unwrap()
}

async fn bump(State(st): State<Arc<ServerState>>) -> &'static str {
    st.version.fetch_add(1, Ordering::SeqCst);
    "ok"
}

pub fn fast_config() -> DownloadConfig {
    DownloadConfig {
        allow_private_hosts: true,
        backoff_base: Duration::from_millis(20),
        backoff_max: Duration::from_millis(200),
        read_timeout: Duration::from_secs(5),
        max_retries: 3,
        disk_margin_bytes: 0,
        ..Default::default()
    }
}

pub fn manager(cfg: DownloadConfig) -> (Arc<DownloadManager>, Arc<Database>) {
    let db = Arc::new(Database::open_in_memory().unwrap());
    (DownloadManager::new(db.clone(), cfg).unwrap(), db)
}

pub async fn wait_for<F: Fn(&DownloadJob) -> bool>(
    db: &Database,
    id: &str,
    what: &str,
    f: F,
) -> DownloadJob {
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    loop {
        let j = db.get_job(id).unwrap().unwrap();
        if f(&j) {
            return j;
        }
        if std::time::Instant::now() > deadline {
            panic!("timed out waiting for {what}; job = {j:?}");
        }
        tokio::time::sleep(Duration::from_millis(15)).await;
    }
}

pub async fn wait_state(db: &Database, id: &str, s: JobState) -> DownloadJob {
    wait_for(db, id, &format!("{s:?}"), |j| j.state == s).await
}
