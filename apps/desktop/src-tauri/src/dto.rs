use bitquarry_engine::{
    AddPreview, AggregateStats, DownloadFile, DownloadFilePage, DownloadSnapshot,
    DownloadSourceKind, DownloadStatus, EngineSnapshot, SeedingPolicy, TorrentRateLimits,
};
use serde::{Deserialize, Serialize};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::proxy_health::ProxyHealthStatus;
use crate::settings::AppSettings;
use crate::{blocklist::BlocklistStatus, port_mapping::PortMappingStatus};

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSnapshotDto {
    pub revision: u64,
    pub torrents: Vec<TorrentSummaryDto>,
    pub aggregate: AggregateDto,
    pub settings: AppSettings,
    pub network: NetworkStatusDto,
    pub distribution: crate::distribution::DistributionKind,
}

impl AppSnapshotDto {
    pub fn from_engine(
        snapshot: EngineSnapshot,
        settings: AppSettings,
        network: NetworkStatusDto,
    ) -> Self {
        Self {
            revision: snapshot.revision,
            torrents: snapshot
                .downloads
                .into_iter()
                .map(TorrentSummaryDto::from)
                .collect(),
            aggregate: AggregateDto::from(snapshot.aggregate),
            settings,
            network,
            distribution: crate::distribution::current(),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkStatusDto {
    pub restart_required: bool,
    pub proxy_password_saved: bool,
    pub proxy: ProxyHealthStatus,
    pub strict_proxy_active: bool,
    pub incoming_connections_active: bool,
    pub listen_port: Option<u16>,
    pub dht_active: bool,
    pub pex_active: bool,
    pub lsd_active: bool,
    pub udp_trackers_active: bool,
    pub blocklist: BlocklistStatus,
    pub port_mapping: PortMappingStatus,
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
    pub queue_position: usize,
    pub rate_limits: TorrentRateLimits,
    pub seeding_policy: SeedingPolicy,
    pub uses_default_seeding_policy: bool,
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
            queue_position: snapshot.queue_position,
            rate_limits: snapshot.rate_limits,
            seeding_policy: snapshot.seeding_policy,
            uses_default_seeding_policy: snapshot.uses_default_seeding_policy,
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

impl From<DownloadFile> for TorrentFileDto {
    fn from(file: DownloadFile) -> Self {
        Self {
            index: file.index,
            name: file.name,
            path: file.path,
            size_bytes: file.size_bytes,
            downloaded_bytes: file.downloaded_bytes,
            selected: file.selected,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AddPreviewDto {
    pub token: String,
    pub info_hash: String,
    pub name: String,
    pub source: &'static str,
    pub total_bytes: u64,
    pub file_count: usize,
    pub trackers: Vec<String>,
    pub files: Vec<TorrentFileDto>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivationPreviewDto {
    pub preview: Option<AddPreviewDto>,
    pub pending: usize,
}

impl AddPreviewDto {
    pub fn from_engine(token: String, preview: AddPreview) -> Self {
        Self {
            token,
            info_hash: preview.info_hash,
            name: preview.name,
            source: source_name(preview.source_kind),
            total_bytes: preview.total_bytes,
            file_count: preview.files.len(),
            trackers: preview.trackers,
            files: preview
                .files
                .into_iter()
                .take(100)
                .map(TorrentFileDto::from)
                .collect(),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewFilePageDto {
    pub token: String,
    pub offset: usize,
    pub limit: usize,
    pub total: usize,
    pub files: Vec<TorrentFileDto>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "mode", rename_all = "kebab-case")]
pub enum FileSelectionDto {
    AllExcept { except: Vec<usize> },
    Only { include: Vec<usize> },
}

impl FileSelectionDto {
    pub fn selected_indices(&self, preview: &AddPreview) -> Result<Vec<usize>, &'static str> {
        let candidates: std::collections::HashSet<usize> = preview
            .files
            .iter()
            .filter(|file| file.selected)
            .map(|file| file.index)
            .collect();
        let selected = match self {
            Self::AllExcept { except } => {
                if except.len() > preview.files.len()
                    || except.iter().any(|index| !candidates.contains(index))
                {
                    return Err("file selection contains an invalid excluded index");
                }
                let excluded: std::collections::HashSet<usize> = except.iter().copied().collect();
                if excluded.len() != except.len() {
                    return Err("file selection contains duplicate excluded indices");
                }
                candidates
                    .into_iter()
                    .filter(|index| !excluded.contains(index))
                    .collect()
            }
            Self::Only { include } => {
                if include.len() > preview.files.len()
                    || include.iter().any(|index| !candidates.contains(index))
                {
                    return Err("file selection contains an invalid included index");
                }
                let selected: std::collections::HashSet<usize> = include.iter().copied().collect();
                if selected.len() != include.len() {
                    return Err("file selection contains duplicate included indices");
                }
                selected.into_iter().collect()
            }
        };
        let mut selected: Vec<usize> = selected;
        selected.sort_unstable();
        if selected.is_empty() {
            return Err("at least one torrent file must be selected");
        }
        Ok(selected)
    }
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
    use std::path::PathBuf;
    use std::str::FromStr;

    use bitquarry_engine::{
        AggregateStats, DownloadFile, DownloadFilePage, DownloadId, DownloadSnapshot,
        DownloadSourceKind, DownloadStatus, EngineSnapshot, Eta, PeerStats, SeedingPolicy,
        TorrentRateLimits, TransferProgress, TransferSpeeds,
    };
    use serde_json::json;

    use crate::settings::AppSettings;

    use super::{
        AggregateDto, AppSnapshotDto, NetworkStatusDto, TorrentFilePageDto, TorrentSummaryDto,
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
            queue_position: 0,
            rate_limits: TorrentRateLimits::default(),
            seeding_policy: SeedingPolicy::Unlimited,
            uses_default_seeding_policy: true,
            added_at_ms: 1_000,
            updated_at_ms: 2_000,
            completed_at_ms: None,
            error: None,
        }
    }

    #[test]
    fn settings_use_the_per_user_path_and_safe_defaults() {
        let settings =
            AppSettings::defaults(PathBuf::from(r"C:\Users\Casey\Jivaro\BitQuarry\downloads"));
        assert_eq!(
            settings.downloads.default_path,
            PathBuf::from(r"C:\Users\Casey\Jivaro\BitQuarry\downloads")
        );
        assert_eq!(settings.bandwidth.upload_limit_kbps, Some(100));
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
        let settings = AppSettings::defaults(PathBuf::from(r"C:\Downloads"));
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
            NetworkStatusDto::default(),
        );
        assert_eq!(snapshot.revision, 9);
        assert_eq!(snapshot.torrents.len(), 1);
        assert_eq!(snapshot.aggregate.active_torrents, 1);
        assert_eq!(snapshot.settings.bandwidth.upload_limit_kbps, Some(100));
    }
}
