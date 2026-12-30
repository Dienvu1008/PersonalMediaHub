//! Source resolver: turns a URL into a [`MediaCandidate`] describing what PMH can do with it.
//!
//! Adapters are independent: each can be registered, disabled or replaced without touching
//! the downloader. A failing site-specific adapter never prevents the generic HTTP adapter
//! from describing a plain file link.

mod generic;
mod html;
mod restricted;

pub use generic::GenericHttpAdapter;
pub use restricted::{default_rules as default_site_rules, RestrictedSiteAdapter, SiteRule};

use async_trait::async_trait;
use pmh_domain::media::MediaCandidate;
use pmh_domain::{ErrorKind, PmhError};
use pmh_net::NetConfig;
use std::collections::HashSet;
use std::sync::{Arc, RwLock};
use std::time::Duration;
use url::Url;

/// Shared network access for adapters.
#[derive(Clone)]
pub struct ResolveContext {
    pub client: reqwest::Client,
    pub net: NetConfig,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdapterInfo {
    pub id: String,
    pub name: String,
    pub enabled: bool,
}

#[async_trait]
pub trait SourceAdapter: Send + Sync {
    fn id(&self) -> &'static str;
    fn name(&self) -> &'static str;
    /// Cheap, offline check: does this adapter recognise the URL?
    fn can_handle(&self, url: &Url) -> bool;
    async fn inspect(&self, ctx: &ResolveContext, url: &Url) -> Result<MediaCandidate, PmhError>;
}

pub struct Resolver {
    ctx: ResolveContext,
    adapters: RwLock<Vec<Arc<dyn SourceAdapter>>>,
    disabled: RwLock<HashSet<String>>,
}

pub const ADAPTER_TIMEOUT: Duration = Duration::from_secs(25);

impl Resolver {
    /// Resolver with the built-in adapters: restricted-site rules first, generic HTTP last.
    pub fn with_defaults(client: reqwest::Client, net: NetConfig) -> Self {
        let r = Self::empty(client, net);
        for rule in restricted::default_rules() {
            r.register(Arc::new(RestrictedSiteAdapter::new(rule)));
        }
        r.register(Arc::new(GenericHttpAdapter));
        r
    }

    pub fn empty(client: reqwest::Client, net: NetConfig) -> Self {
        Self {
            ctx: ResolveContext { client, net },
            adapters: RwLock::new(Vec::new()),
            disabled: RwLock::new(HashSet::new()),
        }
    }

    /// Adapters are consulted in registration order.
    pub fn register(&self, a: Arc<dyn SourceAdapter>) {
        self.adapters
            .write()
            .unwrap_or_else(|p| p.into_inner())
            .push(a);
    }

    pub fn set_enabled(&self, id: &str, enabled: bool) {
        let mut d = self.disabled.write().unwrap_or_else(|p| p.into_inner());
        if enabled {
            d.remove(id);
        } else {
            d.insert(id.to_string());
        }
    }

    pub fn adapters(&self) -> Vec<AdapterInfo> {
        let d = self.disabled.read().unwrap_or_else(|p| p.into_inner());
        self.adapters
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .iter()
            .map(|a| AdapterInfo {
                id: a.id().into(),
                name: a.name().into(),
                enabled: !d.contains(a.id()),
            })
            .collect()
    }

    /// Inspect a URL with the first enabled adapter that accepts it. If a specific adapter
    /// fails, the generic adapter is tried so that plain file links keep working.
    pub async fn inspect(&self, raw_url: &str) -> Result<MediaCandidate, PmhError> {
        let url = pmh_domain::url_policy::parse_download_url(raw_url)?;
        pmh_net::check_hop(&url, self.ctx.net.allow_private_hosts)?;

        let candidates: Vec<Arc<dyn SourceAdapter>> = {
            let d = self.disabled.read().unwrap_or_else(|p| p.into_inner());
            self.adapters
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .iter()
                .filter(|a| !d.contains(a.id()) && a.can_handle(&url))
                .cloned()
                .collect()
        };
        if candidates.is_empty() {
            return Err(PmhError::new(
                ErrorKind::UnsupportedSource,
                "No source adapter is available for this link",
            ));
        }

        let mut last_err = None;
        for a in candidates {
            match tokio::time::timeout(ADAPTER_TIMEOUT, a.inspect(&self.ctx, &url)).await {
                Ok(Ok(c)) => return Ok(c),
                Ok(Err(e)) => {
                    tracing::warn!(adapter = a.id(), kind = ?e.kind, "adapter failed");
                    last_err = Some(e);
                }
                Err(_) => {
                    last_err = Some(PmhError::new(
                        ErrorKind::Network,
                        format!("{} did not answer in time", a.name()),
                    ));
                }
            }
        }
        Err(last_err.unwrap_or_else(|| PmhError::new(ErrorKind::Internal, "no adapter result")))
    }
}
