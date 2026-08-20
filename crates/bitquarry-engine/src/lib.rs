//! Tauri-independent BitQuarry download engine.

#![forbid(unsafe_code)]

mod api;
mod backend;
mod config;
mod error;
mod runtime;

pub use api::{
    AddRequest, AggregateStats, CollisionPolicy, DestinationConflict, DownloadFailure,
    DownloadFile, DownloadFilePage, DownloadId, DownloadSnapshot, DownloadSource,
    DownloadSourceKind, DownloadStatus, EngineEvent, EngineSnapshot, Eta, PeerStats, RemoveOptions,
    TransferProgress, TransferSpeeds,
};
pub use config::EngineConfig;
pub use error::EngineError;
pub use runtime::{Engine, EngineHandle};
