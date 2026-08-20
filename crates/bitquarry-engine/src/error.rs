use thiserror::Error;

use crate::{DestinationConflict, DownloadId, DownloadStatus};

#[derive(Debug, Error)]
pub enum EngineError {
    #[error("invalid engine configuration: {0}")]
    InvalidConfig(String),
    #[error("invalid add request: {0}")]
    InvalidRequest(String),
    #[error("download {0} was not found")]
    DownloadNotFound(DownloadId),
    #[error("download {id} cannot perform that action while {status:?}")]
    InvalidState {
        id: DownloadId,
        status: DownloadStatus,
    },
    #[error("that torrent is already managed as download {0}")]
    DuplicateDownload(DownloadId),
    #[error(
        "the destination contains {count} conflicting path(s)",
        count = .0.count
    )]
    DestinationConflict(DestinationConflict),
    #[error("metadata resolution timed out after {timeout_seconds} seconds")]
    MetadataTimeout { timeout_seconds: u64 },
    #[error("torrent backend error: {0}")]
    Backend(String),
    #[error("the download engine is no longer running")]
    EngineStopped,
    #[error("the download engine task failed: {0}")]
    TaskFailed(String),
    #[error("the download engine did not stop within the configured timeout")]
    ShutdownTimeout,
}

impl EngineError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidConfig(_) => "invalid_config",
            Self::InvalidRequest(_) => "invalid_request",
            Self::DownloadNotFound(_) => "download_not_found",
            Self::InvalidState { .. } => "invalid_state",
            Self::DuplicateDownload(_) => "duplicate_download",
            Self::DestinationConflict(_) => "destination_conflict",
            Self::MetadataTimeout { .. } => "metadata_timeout",
            Self::Backend(_) => "backend_error",
            Self::EngineStopped => "engine_stopped",
            Self::TaskFailed(_) => "task_failed",
            Self::ShutdownTimeout => "shutdown_timeout",
        }
    }
}
