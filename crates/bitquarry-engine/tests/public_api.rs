use std::str::FromStr;

use bitquarry_engine::{AddRequest, DownloadId, DownloadSource, RemoveOptions};

#[test]
fn download_id_normalizes_and_serializes_as_a_string() {
    let id = DownloadId::from_str("ABCDEF0123456789ABCDEF0123456789ABCDEF01").unwrap();
    assert_eq!(id.as_str(), "abcdef0123456789abcdef0123456789abcdef01");
    assert_eq!(
        serde_json::to_string(&id).unwrap(),
        "\"abcdef0123456789abcdef0123456789abcdef01\""
    );
}

#[test]
fn request_constructors_keep_ipc_facing_data_explicit() {
    let torrent = AddRequest::from_torrent_bytes(vec![1, 2, 3]);
    assert!(matches!(torrent.source, DownloadSource::TorrentBytes(_)));
    let magnet = AddRequest::from_magnet("magnet:?xt=urn:btih:abc").paused();
    assert!(magnet.start_paused);
    assert!(!RemoveOptions::default().delete_data);
}
