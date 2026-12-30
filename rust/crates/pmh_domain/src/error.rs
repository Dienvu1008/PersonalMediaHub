use serde::{Deserialize, Serialize};

/// User-facing failure categories (see spec section 16).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ErrorKind {
    Network,
    Server,
    AccessDenied,
    NotFound,
    RateLimited,
    UnsupportedSource,
    ResumeUnavailable,
    InsufficientStorage,
    InvalidMedia,
    Cancelled,
    PlatformRestriction,
    Storage,
    Internal,
}

impl ErrorKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            ErrorKind::Network => "network",
            ErrorKind::Server => "server",
            ErrorKind::AccessDenied => "access_denied",
            ErrorKind::NotFound => "not_found",
            ErrorKind::RateLimited => "rate_limited",
            ErrorKind::UnsupportedSource => "unsupported_source",
            ErrorKind::ResumeUnavailable => "resume_unavailable",
            ErrorKind::InsufficientStorage => "insufficient_storage",
            ErrorKind::InvalidMedia => "invalid_media",
            ErrorKind::Cancelled => "cancelled",
            ErrorKind::PlatformRestriction => "platform_restriction",
            ErrorKind::Storage => "storage",
            ErrorKind::Internal => "internal",
        }
    }

    pub fn parse(s: &str) -> ErrorKind {
        match s {
            "network" => ErrorKind::Network,
            "server" => ErrorKind::Server,
            "access_denied" => ErrorKind::AccessDenied,
            "not_found" => ErrorKind::NotFound,
            "rate_limited" => ErrorKind::RateLimited,
            "unsupported_source" => ErrorKind::UnsupportedSource,
            "resume_unavailable" => ErrorKind::ResumeUnavailable,
            "insufficient_storage" => ErrorKind::InsufficientStorage,
            "invalid_media" => ErrorKind::InvalidMedia,
            "cancelled" => ErrorKind::Cancelled,
            "platform_restriction" => ErrorKind::PlatformRestriction,
            "storage" => ErrorKind::Storage,
            _ => ErrorKind::Internal,
        }
    }

    /// Whether an automatic retry has a reasonable chance of succeeding.
    pub fn is_retryable(&self) -> bool {
        matches!(
            self,
            ErrorKind::Network | ErrorKind::Server | ErrorKind::RateLimited
        )
    }
}

#[derive(Debug, Clone, thiserror::Error)]
#[error("{kind:?}: {message}")]
pub struct PmhError {
    pub kind: ErrorKind,
    pub message: String,
    /// Server-suggested delay before retrying (e.g. Retry-After).
    pub retry_after_secs: Option<u64>,
}

impl PmhError {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            retry_after_secs: None,
        }
    }

    pub fn with_retry_after(mut self, secs: Option<u64>) -> Self {
        self.retry_after_secs = secs;
        self
    }
}
