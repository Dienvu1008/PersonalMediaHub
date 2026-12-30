//! Process-wide engine shared by the FFI modules (not exposed to Dart directly).

use pmh_downloader::DownloadManager;
use pmh_resolver::Resolver;
use std::sync::{Arc, OnceLock, RwLock};

pub struct Engine {
    pub manager: Arc<DownloadManager>,
    pub resolver: Arc<Resolver>,
}

static ENGINE: OnceLock<RwLock<Option<Arc<Engine>>>> = OnceLock::new();

fn slot() -> &'static RwLock<Option<Arc<Engine>>> {
    ENGINE.get_or_init(|| RwLock::new(None))
}

pub fn get() -> Result<Arc<Engine>, String> {
    slot()
        .read()
        .map_err(|_| "engine lock poisoned".to_string())?
        .clone()
        .ok_or_else(|| "The download engine is not initialised".to_string())
}

pub fn is_running() -> bool {
    slot().read().map(|g| g.is_some()).unwrap_or(false)
}

pub fn set(e: Arc<Engine>) -> Result<(), String> {
    *slot().write().map_err(|e| e.to_string())? = Some(e);
    Ok(())
}

pub fn take() -> Result<Option<Arc<Engine>>, String> {
    Ok(slot().write().map_err(|e| e.to_string())?.take())
}
