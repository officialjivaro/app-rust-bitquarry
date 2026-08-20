use std::fmt;
use std::path::PathBuf;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// Stable application-facing identity for a download.
///
/// BitQuarry uses the lower-case v1 info hash. Keeping it behind this newtype
/// means the storage strategy can change without leaking librqbit identifiers.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(transparent)]
pub struct DownloadId(String);

impl DownloadId {
    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub(crate) fn from_info_hash(info_hash: impl Into<String>) -> Self {
        Self(info_hash.into().to_ascii_lowercase())
    }
}

impl fmt::Display for DownloadId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl FromStr for DownloadId {
    type Err = &'static str;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        if value.len() == 40 && value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            Ok(Self(value.to_ascii_lowercase()))
        } else {
            Err("download id must be a 40-character hexadecimal v1 info hash")
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "kebab-case")]
pub enum DownloadSource {
    TorrentBytes(Vec<u8>),
    Magnet(String),
}

impl DownloadSource {
    pub fn kind(&self) -> DownloadSourceKind {
        match self {
            Self::TorrentBytes(_) => DownloadSourceKind::TorrentFile,
            Self::Magnet(_) => DownloadSourceKind::Magnet,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DownloadSourceKind {
    /// A `.torrent` input. Restored librqbit sessions may initially use this as
    /// a fallback because librqbit does not expose their original magnet-vs-file
    /// source after restart.
    TorrentFile,
    Magnet,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddRequest {
    pub source: DownloadSource,
    /// Preserves whether managed metainfo originated from a magnet.
    #[serde(default)]
    pub source_kind_override: Option<DownloadSourceKind>,
    /// Uses [`crate::EngineConfig::default_download_dir`] when omitted.
    pub download_dir: Option<PathBuf>,
    /// Optional UI-only name override. It never changes paths in the torrent.
    pub display_name: Option<String>,
    pub start_paused: bool,
    /// Existing destination files are rejected unless the caller explicitly
    /// opts into verifying and reusing them.
    #[serde(default)]
    pub collision_policy: CollisionPolicy,
    /// `None` selects every file. An explicit list must contain at least one
    /// valid file index.
    #[serde(default)]
    pub selected_files: Option<Vec<usize>>,
    #[serde(default)]
    pub rate_limits: TorrentRateLimits,
    #[serde(default)]
    pub seeding_policy: Option<SeedingPolicy>,
}

impl AddRequest {
    pub fn from_torrent_bytes(bytes: Vec<u8>) -> Self {
        Self {
            source: DownloadSource::TorrentBytes(bytes),
            source_kind_override: None,
            download_dir: None,
            display_name: None,
            start_paused: false,
            collision_policy: CollisionPolicy::Reject,
            selected_files: None,
            rate_limits: TorrentRateLimits::default(),
            seeding_policy: None,
        }
    }

    pub fn from_magnet(uri: impl Into<String>) -> Self {
        Self {
            source: DownloadSource::Magnet(uri.into()),
            source_kind_override: None,
            download_dir: None,
            display_name: None,
            start_paused: false,
            collision_policy: CollisionPolicy::Reject,
            selected_files: None,
            rate_limits: TorrentRateLimits::default(),
            seeding_policy: None,
        }
    }

    pub fn with_download_dir(mut self, path: impl Into<PathBuf>) -> Self {
        self.download_dir = Some(path.into());
        self
    }

    pub fn with_display_name(mut self, name: impl Into<String>) -> Self {
        self.display_name = Some(name.into());
        self
    }

    pub fn paused(mut self) -> Self {
        self.start_paused = true;
        self
    }

    pub fn reuse_existing(mut self) -> Self {
        self.collision_policy = CollisionPolicy::ReuseAndVerify;
        self
    }

    pub fn with_source_kind(mut self, source_kind: DownloadSourceKind) -> Self {
        self.source_kind_override = Some(source_kind);
        self
    }

    pub fn select_files(mut self, selected_files: Vec<usize>) -> Self {
        self.selected_files = Some(selected_files);
        self
    }

    pub fn with_rate_limits(mut self, rate_limits: TorrentRateLimits) -> Self {
        self.rate_limits = rate_limits;
        self
    }

    pub fn with_seeding_policy(mut self, seeding_policy: SeedingPolicy) -> Self {
        self.seeding_policy = Some(seeding_policy);
        self
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TorrentRateLimits {
    /// Decimal kilobits per second. `None` inherits the global limit.
    pub download_limit_kbps: Option<u32>,
    /// Decimal kilobits per second. `None` inherits the global limit.
    pub upload_limit_kbps: Option<u32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "kebab-case")]
pub enum SeedingPolicy {
    Disabled,
    #[default]
    Unlimited,
    Ratio {
        ratio: f64,
    },
    Time {
        minutes: u32,
    },
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CollisionPolicy {
    #[default]
    Reject,
    /// Open existing regular files without truncating them, hash-check their
    /// contents, and download only missing or invalid pieces.
    ReuseAndVerify,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoveOptions {
    pub delete_data: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DownloadStatus {
    FetchingMetadata,
    Queued,
    Checking,
    Downloading,
    Paused,
    Completed,
    Seeding,
    Error,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferProgress {
    pub downloaded_bytes: u64,
    pub uploaded_bytes: u64,
    pub total_bytes: u64,
    /// A finite value in the inclusive range `0.0..=1.0`.
    pub fraction: f64,
}

impl Default for TransferProgress {
    fn default() -> Self {
        Self {
            downloaded_bytes: 0,
            uploaded_bytes: 0,
            total_bytes: 0,
            fraction: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferSpeeds {
    pub download_bytes_per_second: u64,
    pub upload_bytes_per_second: u64,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerStats {
    pub connected: u32,
    pub seeds_connected: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Eta {
    pub seconds_remaining: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadFile {
    pub index: usize,
    pub name: String,
    pub path: String,
    pub size_bytes: u64,
    pub downloaded_bytes: u64,
    pub selected: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadSnapshot {
    pub id: DownloadId,
    pub display_name: String,
    pub source: DownloadSourceKind,
    pub status: DownloadStatus,
    pub progress: TransferProgress,
    pub speeds: TransferSpeeds,
    pub peers: PeerStats,
    pub eta: Option<Eta>,
    pub info_hash: String,
    pub save_path: PathBuf,
    pub file_count: usize,
    pub queue_position: usize,
    pub rate_limits: TorrentRateLimits,
    pub seeding_policy: SeedingPolicy,
    pub uses_default_seeding_policy: bool,
    /// Milliseconds since the Unix epoch.
    pub added_at_ms: u64,
    /// Milliseconds since the Unix epoch.
    pub updated_at_ms: u64,
    /// Milliseconds since the Unix epoch.
    pub completed_at_ms: Option<u64>,
    pub error: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineRuntimeSettings {
    pub global_rate_limits: TorrentRateLimits,
    pub max_active_downloads: usize,
    pub max_active_seeds: usize,
    pub default_seeding_policy: SeedingPolicy,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum QueueMove {
    Up,
    Down,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadFilePage {
    pub id: DownloadId,
    pub offset: usize,
    pub total: usize,
    pub files: Vec<DownloadFile>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AddPreview {
    pub info_hash: String,
    pub name: String,
    pub source_kind: DownloadSourceKind,
    pub files: Vec<DownloadFile>,
    pub total_bytes: u64,
    /// Bounded, credential-free tracker origins suitable for display.
    pub trackers: Vec<String>,
    /// Validated v1 metainfo suitable for the managed metainfo store.
    pub metainfo_bytes: Vec<u8>,
}

/// A bounded, serializable description of destination paths that made an add
/// unsafe. `count` may exceed `paths.len()` when the torrent has many clashes.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DestinationConflict {
    pub count: usize,
    pub paths: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum DownloadFailure {
    MetadataTimeout { timeout_seconds: u64 },
    DestinationConflict { conflict: DestinationConflict },
    Backend { message: String },
}

impl DownloadFailure {
    pub fn code(&self) -> &'static str {
        match self {
            Self::MetadataTimeout { .. } => "metadata_timeout",
            Self::DestinationConflict { .. } => "destination_conflict",
            Self::Backend { .. } => "backend_error",
        }
    }

    pub fn message(&self) -> String {
        match self {
            Self::MetadataTimeout { timeout_seconds } => {
                format!("metadata could not be resolved within {timeout_seconds} seconds")
            }
            Self::DestinationConflict { conflict } => format!(
                "the destination contains {} conflicting path{}",
                conflict.count,
                if conflict.count == 1 { "" } else { "s" }
            ),
            Self::Backend { message } => message.clone(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AggregateStats {
    pub download_bytes_per_second: u64,
    pub upload_bytes_per_second: u64,
    pub peers_connected: u32,
    pub active_downloads: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineSnapshot {
    /// Monotonically increases whenever authoritative engine state changes.
    pub revision: u64,
    pub downloads: Vec<DownloadSnapshot>,
    pub aggregate: AggregateStats,
}

impl EngineSnapshot {
    pub fn get(&self, id: &DownloadId) -> Option<&DownloadSnapshot> {
        self.downloads.iter().find(|download| &download.id == id)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "kebab-case")]
pub enum EngineEvent {
    Snapshot(EngineSnapshot),
    DownloadAdded(DownloadSnapshot),
    DownloadUpdated(DownloadSnapshot),
    DownloadFailed {
        id: DownloadId,
        failure: DownloadFailure,
    },
    DownloadRemoved {
        id: DownloadId,
    },
    EngineStopped,
}
