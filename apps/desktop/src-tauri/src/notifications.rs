use std::collections::HashMap;

use bitquarry_engine::{DownloadStatus, EngineSnapshot};
use tauri::AppHandle;
use tauri_plugin_notification::NotificationExt;

use crate::settings::NotificationSettings;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotificationMessage {
    pub title: &'static str,
    pub body: String,
}

#[derive(Debug, Default)]
pub struct NotificationController {
    previous: HashMap<String, DownloadStatus>,
    initialized: bool,
    close_hint_shown: bool,
}

impl NotificationController {
    pub fn observe(
        &mut self,
        snapshot: &EngineSnapshot,
        settings: NotificationSettings,
    ) -> Vec<NotificationMessage> {
        let mut messages = Vec::new();
        let mut current = HashMap::with_capacity(snapshot.downloads.len());
        for download in &snapshot.downloads {
            let key = download.id.to_string();
            let previous = self.previous.get(&key);
            if self.initialized && settings.enabled {
                if completed(download.status) && previous.is_none_or(|status| !completed(*status)) {
                    messages.push(NotificationMessage {
                        title: "Download complete",
                        body: if settings.hide_torrent_names {
                            "A download has completed.".to_owned()
                        } else {
                            format!("{} has completed.", download.display_name)
                        },
                    });
                } else if download.status == DownloadStatus::Error
                    && previous != Some(&DownloadStatus::Error)
                {
                    messages.push(NotificationMessage {
                        title: "Download needs attention",
                        body: if settings.hide_torrent_names {
                            "A download encountered an error.".to_owned()
                        } else {
                            format!("{} encountered an error.", download.display_name)
                        },
                    });
                }
            }
            current.insert(key, download.status);
        }
        self.previous = current;
        self.initialized = true;
        messages
    }

    pub fn close_to_tray_hint(
        &mut self,
        settings: NotificationSettings,
    ) -> Option<NotificationMessage> {
        if self.close_hint_shown || !settings.enabled {
            return None;
        }
        self.close_hint_shown = true;
        Some(NotificationMessage {
            title: "BitQuarry is still running",
            body: "Downloads continue in the tray. Use Quit from the tray menu to stop BitQuarry."
                .to_owned(),
        })
    }
}

pub fn show(app: &AppHandle, message: NotificationMessage) {
    if let Err(error) = app
        .notification()
        .builder()
        .title(message.title)
        .body(message.body)
        .show()
    {
        tracing::warn!(
            error = %crate::privacy::redact_for_log(&error.to_string()),
            "native notification could not be delivered"
        );
    }
}

fn completed(status: DownloadStatus) -> bool {
    matches!(status, DownloadStatus::Completed | DownloadStatus::Seeding)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::str::FromStr;

    use bitquarry_engine::{
        AggregateStats, DownloadId, DownloadSnapshot, DownloadSourceKind, DownloadStatus,
        EngineSnapshot, PeerStats, SeedingPolicy, TorrentRateLimits, TransferProgress,
        TransferSpeeds,
    };

    use super::NotificationController;
    use crate::settings::NotificationSettings;

    fn snapshot(status: DownloadStatus, name: &str) -> EngineSnapshot {
        EngineSnapshot {
            revision: 1,
            aggregate: AggregateStats::default(),
            downloads: vec![DownloadSnapshot {
                id: DownloadId::from_str("0123456789abcdef0123456789abcdef01234567")
                    .expect("download id"),
                display_name: name.to_owned(),
                source: DownloadSourceKind::TorrentFile,
                status,
                progress: TransferProgress::default(),
                speeds: TransferSpeeds::default(),
                peers: PeerStats::default(),
                eta: None,
                info_hash: "0123456789abcdef0123456789abcdef01234567".to_owned(),
                save_path: PathBuf::from(r"C:\Downloads\fixture"),
                file_count: 1,
                queue_position: 0,
                rate_limits: TorrentRateLimits::default(),
                seeding_policy: SeedingPolicy::Unlimited,
                uses_default_seeding_policy: true,
                added_at_ms: 0,
                updated_at_ms: 0,
                completed_at_ms: None,
                error: None,
            }],
        }
    }

    #[test]
    fn restored_history_and_duplicate_completion_are_silent() {
        let mut controller = NotificationController::default();
        let settings = NotificationSettings::default();
        assert!(
            controller
                .observe(&snapshot(DownloadStatus::Seeding, "Fixture"), settings)
                .is_empty()
        );
        assert!(
            controller
                .observe(&snapshot(DownloadStatus::Completed, "Fixture"), settings)
                .is_empty()
        );
    }

    #[test]
    fn completion_and_error_transitions_notify_once() {
        let mut controller = NotificationController::default();
        let settings = NotificationSettings::default();
        controller.observe(&snapshot(DownloadStatus::Downloading, "Fixture"), settings);
        let completed =
            controller.observe(&snapshot(DownloadStatus::Completed, "Fixture"), settings);
        assert_eq!(completed.len(), 1);
        assert!(completed[0].body.contains("Fixture"));
        assert!(
            controller
                .observe(&snapshot(DownloadStatus::Seeding, "Fixture"), settings)
                .is_empty()
        );
        let error = controller.observe(&snapshot(DownloadStatus::Error, "Fixture"), settings);
        assert_eq!(error.len(), 1);
        assert!(
            controller
                .observe(&snapshot(DownloadStatus::Error, "Fixture"), settings)
                .is_empty()
        );
    }

    #[test]
    fn privacy_and_disabled_settings_are_applied_before_text_is_built() {
        let mut controller = NotificationController::default();
        controller.observe(
            &snapshot(DownloadStatus::Downloading, "Private filename"),
            NotificationSettings::default(),
        );
        let hidden = controller.observe(
            &snapshot(DownloadStatus::Completed, "Private filename"),
            NotificationSettings {
                enabled: true,
                hide_torrent_names: true,
            },
        );
        assert_eq!(hidden[0].body, "A download has completed.");

        let mut disabled = NotificationController::default();
        disabled.observe(
            &snapshot(DownloadStatus::Downloading, "Fixture"),
            NotificationSettings::default(),
        );
        assert!(
            disabled
                .observe(
                    &snapshot(DownloadStatus::Completed, "Fixture"),
                    NotificationSettings {
                        enabled: false,
                        hide_torrent_names: false,
                    },
                )
                .is_empty()
        );
    }

    #[test]
    fn close_to_tray_hint_is_generic_and_once_only() {
        let mut controller = NotificationController::default();
        let first = controller
            .close_to_tray_hint(NotificationSettings::default())
            .expect("first hint");
        assert!(!first.body.contains("torrent"));
        assert!(
            controller
                .close_to_tray_hint(NotificationSettings::default())
                .is_none()
        );
    }
}
