#![forbid(unsafe_code)]

//! Small, bounded BitTorrent protocol primitives used by BitQuarry.
//!
//! This crate deliberately contains no networking, filesystem access, or UI
//! code. Inputs from torrent files, magnets, trackers, and peers are untrusted;
//! the parsers here therefore reject malformed and resource-abusive data before
//! it reaches the download engine.

pub mod bencode;
pub mod magnet;
pub mod metainfo;

pub use magnet::{Magnet, MagnetError, MagnetPeer};
pub use metainfo::{
    Metainfo, MetainfoError, MetainfoKind, PathComponentError, TorrentFile,
    validate_windows_path_component,
};
