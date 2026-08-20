use std::path::Path;

use bitquarry_engine::{
    AggregateStats, DownloadFilePage, DownloadSnapshot, DownloadSourceKind, DownloadStatus,
    EngineSnapshot,
};
use serde::Serialize;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSnapshotDto {
    pub revision: u64,
    pub torrents: Vec<TorrentSummaryDto>,
    pub aggregate: AggregateDto,
    pub settings: SettingsDto,
}

impl AppSnapshotDto {
    pub fn from_engine(snapshot: EngineSnapshot, settings: SettingsDto) -> Self {
        Self {
            revision: snapshot.revision,
            torrents: snapshot
                .downloads
                .into_iter()
                .map(TorrentSummaryDto::from)
                .collect(),
            aggregate: AggregateDto::from(snapshot.aggregate),
            settings,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsDto {
    pub default_download_path: String,
    pub stop_seeding_when_complete: bool,
    pub theme: &'static str,
}

impl SettingsDto {
    pub fn new(default_download_path: &Path, stop_seeding_when_complete: bool) -> Self {
        Self {
            default_download_path: default_download_path.to_string_lossy().into_owned(),
            stop_seeding_when_complete,
            theme: "dark",
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TorrentSummaryDto {
    pub id: String,
    pub name: String,
    pub source: &'static str,
    pub status: &'static str,
    pub progress: f64,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub uploaded_bytes: u64,
    pub download_speed_bps: u64,
    pub upload_speed_bps: u64,
    pub peers_connected: u32,
    pub eta_seconds: Option<u64>,
    pub ratio: f64,
    pub added_at: String,
    pub save_path: String,
    pub info_hash: String,
    pub file_count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
}

impl From<DownloadSnapshot> for TorrentSummaryDto {
    fn from(snapshot: DownloadSnapshot) -> Self {
        let ratio = if snapshot.progress.downloaded_bytes == 0 {
            0.0
        } else {
            snapshot.progress.uploaded_bytes as f64 / snapshot.progress.downloaded_bytes as f64
        };
        Self {
            id: snapshot.id.to_string(),
            name: snapshot.display_name,
            source: source_name(snapshot.source),
            status: status_name(snapshot.status),
            progress: snapshot.progress.fraction,
            downloaded_bytes: snapshot.progress.downloaded_bytes,
            total_bytes: snapshot.progress.total_bytes,
            uploaded_bytes: snapshot.progress.uploaded_bytes,
            download_speed_bps: snapshot.speeds.download_bytes_per_second,
            upload_speed_bps: snapshot.speeds.upload_bytes_per_second,
            peers_connected: snapshot.peers.connected,
            eta_seconds: snapshot.eta.map(|eta| eta.seconds_remaining),
            ratio,
            added_at: format_timestamp(snapshot.added_at_ms),
            save_path: snapshot.save_path.to_string_lossy().into_owned(),
            info_hash: snapshot.info_hash,
            file_count: snapshot.file_count,
            error_message: snapshot.error,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AggregateDto {
    pub download_speed_bps: u64,
    pub upload_speed_bps: u64,
    pub peers_connected: u32,
    pub active_torrents: usize,
}

impl From<AggregateStats> for AggregateDto {
    fn from(stats: AggregateStats) -> Self {
        Self {
            download_speed_bps: stats.download_bytes_per_second,
            upload_speed_bps: stats.upload_bytes_per_second,
            peers_connected: stats.peers_connected,
            active_torrents: stats.active_downloads,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TorrentFilePageDto {
    pub torrent_id: String,
    pub offset: usize,
    pub limit: usize,
    pub total: usize,
    pub files: Vec<TorrentFileDto>,
}

impl TorrentFilePageDto {
    pub fn from_engine(page: DownloadFilePage, requested_limit: usize) -> Self {
        Self {
            torrent_id: page.id.to_string(),
            offset: page.offset,
            limit: requested_limit,
            total: page.total,
            files: page
                .files
                .into_iter()
                .map(|file| TorrentFileDto {
                    index: file.index,
                    name: file.name,
                    path: file.path,
                    size_bytes: file.size_bytes,
                    downloaded_bytes: file.downloaded_bytes,
                    selected: file.selected,
                })
                .collect(),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TorrentFileDto {
    pub index: usize,
    pub name: String,
    pub path: String,
    pub size_bytes: u64,
    pub downloaded_bytes: u64,
    pub selected: bool,
}

fn source_name(source: DownloadSourceKind) -> &'static str {
    match source {
        DownloadSourceKind::TorrentFile => "torrent-file",
        DownloadSourceKind::Magnet => "magnet",
    }
}

fn status_name(status: DownloadStatus) -> &'static str {
    match status {
        DownloadStatus::FetchingMetadata => "fetching-metadata",
        DownloadStatus::Queued => "queued",
        DownloadStatus::Checking => "checking",
        DownloadStatus::Downloading => "downloading",
        DownloadStatus::Paused => "paused",
        DownloadStatus::Completed => "completed",
        DownloadStatus::Seeding => "seeding",
        DownloadStatus::Error => "error",
    }
}

fn format_timestamp(milliseconds: u64) -> String {
    let nanoseconds = i128::from(milliseconds).saturating_mul(1_000_000);
    let Ok(timestamp) = OffsetDateTime::from_unix_timestamp_nanos(nanoseconds) else {
        return "1970-01-01T00:00:00Z".to_owned();
    };
    timestamp
        .format(&Rfc3339)
        .unwrap_or_else(|_| "1970-01-01T00:00:00Z".to_owned())
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::str::FromStr;

    use bitquarry_engine::{
        AggregateStats, DownloadFile, DownloadFilePage, DownloadId, DownloadSnapshot,
        DownloadSourceKind, DownloadStatus, EngineSnapshot, Eta, PeerStats, TransferProgress,
        TransferSpeeds,
    };
    use serde_json::json;

    use super::{
        AggregateDto, AppSnapshotDto, SettingsDto, TorrentFilePageDto, TorrentSummaryDto,
        format_timestamp, source_name, status_name,
    };

    const DOWNLOAD_ID: &str = "0123456789abcdef0123456789abcdef01234567";

    fn sample_download() -> DownloadSnapshot {
        DownloadSnapshot {
            id: DownloadId::from_str(DOWNLOAD_ID).expect("valid test id"),
            display_name: "Public test data".to_owned(),
            source: DownloadSourceKind::Magnet,
            status: DownloadStatus::Downloading,
            progress: TransferProgress {
                downloaded_bytes: 400,
                uploaded_bytes: 100,
                total_bytes: 1_000,
                fraction: 0.4,
            },
            speeds: TransferSpeeds {
                download_bytes_per_second: 80,
                upload_bytes_per_second: 20,
            },
            peers: PeerStats {
                connected: 3,
                seeds_connected: 1,
            },
            eta: Some(Eta {
                seconds_remaining: 8,
            }),
            info_hash: DOWNLOAD_ID.to_owned(),
            save_path: PathBuf::from(r"C:\Downloads\Public test data"),
            file_count: 2,
            added_at_ms: 1_000,
            updated_at_ms: 2_000,
            completed_at_ms: None,
            error: None,
        }
    }

    #[test]
    fn settings_use_the_portable_path_and_safe_defaults() {
        let settings = SettingsDto::new(Path::new(r"C:\Portable\Downloads"), true);
        assert_eq!(settings.default_download_path, r"C:\Portable\Downloads");
        assert!(settings.stop_seeding_when_complete);
        assert_eq!(settings.theme, "dark");
    }

    #[test]
    fn source_names_match_the_frontend_contract() {
        assert_eq!(source_name(DownloadSourceKind::TorrentFile), "torrent-file");
        assert_eq!(source_name(DownloadSourceKind::Magnet), "magnet");
    }

    #[test]
    fn status_names_match_the_frontend_contract() {
        let values = [
            (DownloadStatus::FetchingMetadata, "fetching-metadata"),
            (DownloadStatus::Queued, "queued"),
            (DownloadStatus::Checking, "checking"),
            (DownloadStatus::Downloading, "downloading"),
            (DownloadStatus::Paused, "paused"),
            (DownloadStatus::Completed, "completed"),
            (DownloadStatus::Seeding, "seeding"),
            (DownloadStatus::Error, "error"),
        ];
        for (status, expected) in values {
            assert_eq!(status_name(status), expected);
        }
    }

    #[test]
    fn timestamps_are_rfc3339_and_out_of_range_values_fall_back() {
        assert_eq!(format_timestamp(1_000), "1970-01-01T00:00:01Z");
        assert_eq!(format_timestamp(u64::MAX), "1970-01-01T00:00:00Z");
    }

    #[test]
    fn zero_downloaded_bytes_have_a_zero_ratio() {
        let mut download = sample_download();
        download.progress.downloaded_bytes = 0;
        download.progress.uploaded_bytes = 10;
        assert_eq!(TorrentSummaryDto::from(download).ratio, 0.0);
    }

    #[test]
    fn torrent_summary_maps_transfer_fields() {
        let summary = TorrentSummaryDto::from(sample_download());
        assert_eq!(summary.id, DOWNLOAD_ID);
        assert_eq!(summary.source, "magnet");
        assert_eq!(summary.status, "downloading");
        assert_eq!(summary.progress, 0.4);
        assert_eq!(summary.ratio, 0.25);
        assert_eq!(summary.download_speed_bps, 80);
        assert_eq!(summary.peers_connected, 3);
        assert_eq!(summary.eta_seconds, Some(8));
        assert_eq!(summary.added_at, "1970-01-01T00:00:01Z");
    }

    #[test]
    fn aggregate_uses_frontend_field_names() {
        let aggregate = AggregateDto::from(AggregateStats {
            download_bytes_per_second: 10,
            upload_bytes_per_second: 2,
            peers_connected: 4,
            active_downloads: 1,
        });
        assert_eq!(
            serde_json::to_value(aggregate).expect("serialize aggregate"),
            json!({
                "downloadSpeedBps": 10,
                "uploadSpeedBps": 2,
                "peersConnected": 4,
                "activeTorrents": 1
            })
        );
    }

    #[test]
    fn file_page_preserves_the_requested_limit_and_file_metadata() {
        let page = TorrentFilePageDto::from_engine(
            DownloadFilePage {
                id: DownloadId::from_str(DOWNLOAD_ID).expect("valid test id"),
                offset: 25,
                total: 30,
                files: vec![DownloadFile {
                    index: 25,
                    name: "map.bin".to_owned(),
                    path: "dataset/map.bin".to_owned(),
                    size_bytes: 128,
                    downloaded_bytes: 64,
                    selected: true,
                }],
            },
            25,
        );
        assert_eq!(page.torrent_id, DOWNLOAD_ID);
        assert_eq!(page.offset, 25);
        assert_eq!(page.limit, 25);
        assert_eq!(page.total, 30);
        assert_eq!(page.files[0].path, "dataset/map.bin");
    }

    #[test]
    fn app_snapshot_maps_revision_downloads_and_settings() {
        let settings = SettingsDto::new(Path::new(r"C:\Downloads"), true);
        let snapshot = AppSnapshotDto::from_engine(
            EngineSnapshot {
                revision: 9,
                downloads: vec![sample_download()],
                aggregate: AggregateStats {
                    active_downloads: 1,
                    ..AggregateStats::default()
                },
            },
            settings,
        );
        assert_eq!(snapshot.revision, 9);
        assert_eq!(snapshot.torrents.len(), 1);
        assert_eq!(snapshot.aggregate.active_torrents, 1);
        assert!(snapshot.settings.stop_seeding_when_complete);
    }
}
