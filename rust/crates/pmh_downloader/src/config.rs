use std::time::Duration;

#[derive(Debug, Clone)]
pub struct DownloadConfig {
    pub max_concurrent: usize,
    /// Automatic retries per run after a retryable failure.
    pub max_retries: u32,
    pub backoff_base: Duration,
    pub backoff_max: Duration,
    pub connect_timeout: Duration,
    /// Max time to wait for the next chunk before treating the connection as stalled.
    pub read_timeout: Duration,
    /// Allow loopback/private-network targets. Must stay `false` in production.
    pub allow_private_hosts: bool,
    /// Global bandwidth cap in bytes/second (None = unlimited).
    pub global_speed_limit_bps: Option<u64>,
    /// Extra free space required beyond the file size.
    pub disk_margin_bytes: u64,
    pub max_redirects: usize,
    pub user_agent: String,
}

impl Default for DownloadConfig {
    fn default() -> Self {
        Self {
            max_concurrent: 3,
            max_retries: 5,
            backoff_base: Duration::from_secs(1),
            backoff_max: Duration::from_secs(60),
            connect_timeout: Duration::from_secs(15),
            read_timeout: Duration::from_secs(30),
            allow_private_hosts: false,
            global_speed_limit_bps: None,
            disk_margin_bytes: 1024 * 1024,
            max_redirects: 10,
            user_agent: format!("PersonalMediaHub/{}", env!("CARGO_PKG_VERSION")),
        }
    }
}

impl DownloadConfig {
    pub fn net(&self) -> pmh_net::NetConfig {
        pmh_net::NetConfig {
            connect_timeout: self.connect_timeout,
            allow_private_hosts: self.allow_private_hosts,
            max_redirects: self.max_redirects,
            user_agent: self.user_agent.clone(),
        }
    }

    pub(crate) fn backoff(&self, attempt: u32, hint_secs: Option<u64>) -> Duration {
        if let Some(s) = hint_secs {
            return Duration::from_secs(s).min(self.backoff_max);
        }
        let factor = 1u32.checked_shl(attempt.min(16)).unwrap_or(u32::MAX);
        let d = self
            .backoff_base
            .saturating_mul(factor)
            .min(self.backoff_max);
        // Light jitter (up to +20%) derived from the clock; avoids a rand dependency.
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or(0);
        let jitter = (d.as_millis() as u64 * (nanos as u64 % 200)) / 1000;
        (d + Duration::from_millis(jitter)).min(self.backoff_max)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_grows_and_is_capped() {
        let c = DownloadConfig {
            backoff_base: Duration::from_millis(100),
            backoff_max: Duration::from_secs(2),
            ..Default::default()
        };
        assert!(c.backoff(0, None) >= Duration::from_millis(100));
        assert!(c.backoff(1, None) >= Duration::from_millis(200));
        assert!(c.backoff(10, None) <= Duration::from_secs(2));
        assert_eq!(c.backoff(0, Some(1)), Duration::from_secs(1));
        assert_eq!(c.backoff(0, Some(999)), Duration::from_secs(2));
    }
}
