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

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddRequest {
    pub source: DownloadSource,
    /// Uses [`crate::EngineConfig::default_download_dir`] when omitted.
    pub download_dir: Option<PathBuf>,
    /// Optional UI-only name override. It never changes paths in the torrent.
    pub display_name: Option<String>,
    pub start_paused: bool,
    /// Existing destination files are rejected unless the caller explicitly
    /// opts into verifying and reusing them.
    #[serde(default)]
    pub collision_policy: CollisionPolicy,
}

impl AddRequest {
    pub fn from_torrent_bytes(bytes: Vec<u8>) -> Self {
        Self {
            source: DownloadSource::TorrentBytes(bytes),
            download_dir: None,
            display_name: None,
            start_paused: false,
            collision_policy: CollisionPolicy::Reject,
        }
    }

    pub fn from_magnet(uri: impl Into<String>) -> Self {
        Self {
            source: DownloadSource::Magnet(uri.into()),
            download_dir: None,
            display_name: None,
            start_paused: false,
            collision_policy: CollisionPolicy::Reject,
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
    /// Milliseconds since the Unix epoch.
    pub added_at_ms: u64,
    /// Milliseconds since the Unix epoch.
    pub updated_at_ms: u64,
    /// Milliseconds since the Unix epoch.
    pub completed_at_ms: Option<u64>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadFilePage {
    pub id: DownloadId,
    pub offset: usize,
    pub total: usize,
    pub files: Vec<DownloadFile>,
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
