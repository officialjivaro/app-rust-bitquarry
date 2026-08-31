use std::path::PathBuf;
use std::time::Duration;

use crate::{EngineError, SeedingPolicy, TorrentRateLimits};

pub use librqbit::ProtocolEncryptionMode;

pub const MAX_RATE_LIMIT_KBPS: u32 = 34_000_000;

#[derive(Clone, Debug)]
pub struct EngineConfig {
    pub default_download_dir: PathBuf,
    /// Reserved for librqbit resume state, DHT state, and later BitQuarry data.
    pub state_dir: PathBuf,
    /// Optional BitQuarry-managed metainfo directory used to restore
    /// per-torrent controls that librqbit does not persist itself.
    pub managed_metainfo_dir: Option<PathBuf>,
    pub command_buffer: usize,
    pub event_buffer: usize,
    pub stats_poll_interval: Duration,
    /// Maximum time spent resolving magnet metadata and adding a torrent.
    pub metadata_timeout: Duration,
    /// Upper bound used by the engine's graceful shutdown path.
    pub shutdown_timeout: Duration,
    pub max_torrent_bytes: usize,
    pub enable_dht: bool,
    pub enable_pex: bool,
    pub enable_lsd: bool,
    /// Exact TCP listen port. `None` disables incoming peer connections;
    /// outbound downloads still work.
    pub listen_port: Option<u16>,
    /// SOCKS5h URL used for peers and HTTP(S) trackers. When present, direct
    /// outgoing peer TCP is disabled so connection failures cannot fall back.
    pub socks_proxy_url: Option<String>,
    /// Ignore UDP trackers, which cannot be carried by the SOCKS TCP path.
    pub disable_udp_trackers: bool,
    /// BitTorrent MSE/PE policy. This obfuscates peer traffic but is not a VPN.
    pub protocol_encryption: ProtocolEncryptionMode,
    /// Local file URL containing the validated last-known-good IP blocklist.
    pub blocklist_url: Option<String>,
    pub peer_limit_per_torrent: usize,
    pub peer_limit_total: usize,
    pub stop_seeding_when_complete: bool,
    /// Global decimal-kilobit rate limits. Per-torrent limits are additional.
    pub global_rate_limits: TorrentRateLimits,
    pub max_active_downloads: usize,
    pub max_active_seeds: usize,
    pub default_seeding_policy: SeedingPolicy,
    /// Enables librqbit JSON session persistence and fast-resume data.
    pub resume_on_start: bool,
}

impl EngineConfig {
    pub fn new(default_download_dir: impl Into<PathBuf>, state_dir: impl Into<PathBuf>) -> Self {
        Self {
            default_download_dir: default_download_dir.into(),
            state_dir: state_dir.into(),
            managed_metainfo_dir: None,
            command_buffer: 64,
            event_buffer: 256,
            stats_poll_interval: Duration::from_millis(500),
            metadata_timeout: Duration::from_secs(120),
            shutdown_timeout: Duration::from_secs(5),
            max_torrent_bytes: 16 * 1024 * 1024,
            enable_dht: true,
            enable_pex: true,
            enable_lsd: false,
            listen_port: None,
            socks_proxy_url: None,
            disable_udp_trackers: false,
            protocol_encryption: ProtocolEncryptionMode::Disabled,
            blocklist_url: None,
            peer_limit_per_torrent: 80,
            peer_limit_total: 200,
            stop_seeding_when_complete: true,
            global_rate_limits: TorrentRateLimits::default(),
            max_active_downloads: 3,
            max_active_seeds: 5,
            default_seeding_policy: SeedingPolicy::Unlimited,
            resume_on_start: true,
        }
    }

    pub(crate) fn validate(&self) -> Result<(), EngineError> {
        if self.default_download_dir.as_os_str().is_empty() {
            return Err(EngineError::InvalidConfig(
                "default_download_dir cannot be empty".into(),
            ));
        }
        if self.state_dir.as_os_str().is_empty() {
            return Err(EngineError::InvalidConfig(
                "state_dir cannot be empty".into(),
            ));
        }
        if self
            .managed_metainfo_dir
            .as_ref()
            .is_some_and(|path| path.as_os_str().is_empty() || !path.is_absolute())
        {
            return Err(EngineError::InvalidConfig(
                "managed_metainfo_dir must be an absolute path when configured".into(),
            ));
        }
        if self.command_buffer == 0 {
            return Err(EngineError::InvalidConfig(
                "command_buffer must be greater than zero".into(),
            ));
        }
        if self.event_buffer == 0 {
            return Err(EngineError::InvalidConfig(
                "event_buffer must be greater than zero".into(),
            ));
        }
        if self.stats_poll_interval.is_zero() {
            return Err(EngineError::InvalidConfig(
                "stats_poll_interval must be greater than zero".into(),
            ));
        }
        if self.metadata_timeout.is_zero() {
            return Err(EngineError::InvalidConfig(
                "metadata_timeout must be greater than zero".into(),
            ));
        }
        if self.shutdown_timeout.is_zero() {
            return Err(EngineError::InvalidConfig(
                "shutdown_timeout must be greater than zero".into(),
            ));
        }
        if self.max_torrent_bytes == 0 {
            return Err(EngineError::InvalidConfig(
                "max_torrent_bytes must be greater than zero".into(),
            ));
        }
        if let Some(proxy) = self.socks_proxy_url.as_deref() {
            let parsed = url::Url::parse(proxy).map_err(|error| {
                EngineError::InvalidConfig(format!("invalid SOCKS proxy URL: {error}"))
            })?;
            if parsed.scheme() != "socks5h"
                || parsed.host_str().is_none()
                || parsed.port().is_none()
            {
                return Err(EngineError::InvalidConfig(
                    "SOCKS proxy URL must use socks5h with a host and port".into(),
                ));
            }
        }
        if self.peer_limit_per_torrent == 0 {
            return Err(EngineError::InvalidConfig(
                "peer_limit_per_torrent must be greater than zero".into(),
            ));
        }
        if self.peer_limit_total < self.peer_limit_per_torrent {
            return Err(EngineError::InvalidConfig(
                "peer_limit_total must be at least peer_limit_per_torrent".into(),
            ));
        }
        validate_rate_limit(
            "global download limit",
            self.global_rate_limits.download_limit_kbps,
        )?;
        validate_rate_limit(
            "global upload limit",
            self.global_rate_limits.upload_limit_kbps,
        )?;
        if self.max_active_downloads == 0 {
            return Err(EngineError::InvalidConfig(
                "max_active_downloads must be greater than zero".into(),
            ));
        }
        if self.max_active_seeds == 0 {
            return Err(EngineError::InvalidConfig(
                "max_active_seeds must be greater than zero".into(),
            ));
        }
        Ok(())
    }
}

fn validate_rate_limit(label: &str, value: Option<u32>) -> Result<(), EngineError> {
    if value.is_some_and(|rate| rate == 0 || rate > MAX_RATE_LIMIT_KBPS) {
        return Err(EngineError::InvalidConfig(format!(
            "{label} must be between 1 and {MAX_RATE_LIMIT_KBPS} kbps, or unlimited"
        )));
    }
    Ok(())
}
