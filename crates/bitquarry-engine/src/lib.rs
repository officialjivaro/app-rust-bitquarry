//! Tauri-independent BitQuarry download engine.

#![forbid(unsafe_code)]

mod api;
mod backend;
mod config;
mod error;
mod runtime;

pub use api::{
    AddPreview, AddRequest, AggregateStats, CollisionPolicy, DestinationConflict, DownloadFailure,
    DownloadFile, DownloadFilePage, DownloadId, DownloadSnapshot, DownloadSource,
    DownloadSourceKind, DownloadStatus, EngineEvent, EngineRuntimeSettings, EngineSnapshot, Eta,
    PeerStats, QueueMove, RemoveOptions, SeedingPolicy, TorrentRateLimits, TransferProgress,
    TransferSpeeds,
};
pub use config::{EngineConfig, ProtocolEncryptionMode};
pub use error::EngineError;
pub use runtime::{Engine, EngineHandle};
