use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::AppHandle;
use tauri_plugin_updater::{Update, UpdaterExt};
use tokio::sync::Mutex;

use crate::distribution::{self, DistributionKind};

const UPDATE_STATE_VERSION: u32 = 1;
const AUTOMATIC_CHECK_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);
const CHECK_TIMEOUT: Duration = Duration::from_secs(12);
const MAX_STATE_BYTES: u64 = 16 * 1024;
const MAX_UPDATE_BYTES: u64 = 256 * 1024 * 1024;
const MAX_RELEASE_NOTES_CHARS: usize = 2_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum UpdateCheckStatus {
    Available,
    UpToDate,
    Busy,
    Throttled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum UpdateAction {
    Install,
    OpenDownloads,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheckResult {
    pub status: UpdateCheckStatus,
    pub current_version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub published_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action: Option<UpdateAction>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadedUpdateResult {
    pub version: String,
    pub bytes: u64,
}

#[derive(Debug, thiserror::Error)]
pub enum UpdateServiceError {
    #[error("update state could not be read or written")]
    Io(#[from] std::io::Error),
    #[error("update state is malformed")]
    Json(#[from] serde_json::Error),
    #[error("the update service is unavailable")]
    Updater(#[from] tauri_plugin_updater::Error),
    #[error("the update feed is missing required bounded metadata")]
    InvalidFeed,
    #[error("the requested update is no longer pending")]
    NoPendingUpdate,
    #[error("this update action is not supported by the portable build")]
    PortableInstall,
    #[error("updates are disabled while strict proxy mode is active")]
    NetworkPolicy,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct UpdateState {
    #[serde(default = "update_state_version")]
    version: u32,
    last_automatic_attempt_at: Option<u64>,
}

struct DownloadedUpdate {
    update: Update,
    bytes: Vec<u8>,
}

#[derive(Default)]
pub struct UpdateController {
    operation_in_flight: AtomicBool,
    pending: Mutex<Option<Update>>,
    downloaded: Mutex<Option<DownloadedUpdate>>,
}

struct OperationGuard<'a>(&'a AtomicBool);

impl Drop for OperationGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

impl UpdateController {
    pub async fn check(
        &self,
        app: &AppHandle,
        state_path: &Path,
        manual: bool,
    ) -> Result<UpdateCheckResult, UpdateServiceError> {
        let current_version = app.package_info().version.to_string();
        let Some(_guard) = self.begin_operation() else {
            return Ok(empty_result(UpdateCheckStatus::Busy, current_version));
        };

        if !manual && !record_automatic_attempt(state_path, unix_timestamp()?)? {
            return Ok(empty_result(UpdateCheckStatus::Throttled, current_version));
        }

        let updater = app.updater_builder().timeout(CHECK_TIMEOUT).build()?;
        let Some(update) = updater.check().await? else {
            *self.pending.lock().await = None;
            *self.downloaded.lock().await = None;
            return Ok(empty_result(UpdateCheckStatus::UpToDate, current_version));
        };
        validate_package_size(&update)?;

        let result = UpdateCheckResult {
            status: UpdateCheckStatus::Available,
            current_version,
            version: Some(update.version.clone()),
            notes: update.body.as_deref().map(bounded_release_notes),
            published_at: update.date.and_then(|date| {
                date.format(&time::format_description::well_known::Rfc3339)
                    .ok()
            }),
            action: Some(match distribution::current() {
                DistributionKind::Installed => UpdateAction::Install,
                DistributionKind::Portable => UpdateAction::OpenDownloads,
            }),
        };
        *self.pending.lock().await = Some(update);
        *self.downloaded.lock().await = None;
        Ok(result)
    }

    pub async fn download(
        &self,
        expected_version: &str,
    ) -> Result<DownloadedUpdateResult, UpdateServiceError> {
        if distribution::current() != DistributionKind::Installed {
            return Err(UpdateServiceError::PortableInstall);
        }
        let Some(_guard) = self.begin_operation() else {
            return Err(UpdateServiceError::NoPendingUpdate);
        };
        let update = self
            .pending
            .lock()
            .await
            .as_ref()
            .filter(|update| update.version == expected_version)
            .cloned()
            .ok_or(UpdateServiceError::NoPendingUpdate)?;
        validate_package_size(&update)?;
        let bytes = update.download(|_, _| {}, || {}).await?;
        if bytes.len() as u64 > MAX_UPDATE_BYTES {
            return Err(UpdateServiceError::InvalidFeed);
        }
        let result = DownloadedUpdateResult {
            version: update.version.clone(),
            bytes: bytes.len() as u64,
        };
        *self.downloaded.lock().await = Some(DownloadedUpdate { update, bytes });
        Ok(result)
    }

    pub async fn take_downloaded(
        &self,
        expected_version: &str,
    ) -> Result<(Update, Vec<u8>), UpdateServiceError> {
        if distribution::current() != DistributionKind::Installed {
            return Err(UpdateServiceError::PortableInstall);
        }
        let downloaded = self
            .downloaded
            .lock()
            .await
            .take()
            .filter(|downloaded| downloaded.update.version == expected_version)
            .ok_or(UpdateServiceError::NoPendingUpdate)?;
        Ok((downloaded.update, downloaded.bytes))
    }

    fn begin_operation(&self) -> Option<OperationGuard<'_>> {
        self.operation_in_flight
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .ok()
            .map(|_| OperationGuard(&self.operation_in_flight))
    }
}

fn validate_package_size(update: &Update) -> Result<u64, UpdateServiceError> {
    update
        .raw_json
        .get("size")
        .and_then(serde_json::Value::as_u64)
        .filter(|size| *size > 0 && *size <= MAX_UPDATE_BYTES)
        .ok_or(UpdateServiceError::InvalidFeed)
}

fn empty_result(status: UpdateCheckStatus, current_version: String) -> UpdateCheckResult {
    UpdateCheckResult {
        status,
        current_version,
        version: None,
        notes: None,
        published_at: None,
        action: None,
    }
}

fn bounded_release_notes(notes: &str) -> String {
    notes
        .chars()
        .filter(|character| !character.is_control() || matches!(character, '\n' | '\t'))
        .take(MAX_RELEASE_NOTES_CHARS)
        .collect()
}

fn unix_timestamp() -> Result<u64, std::io::Error> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .map_err(|_| std::io::Error::other("system clock predates the Unix epoch"))
}

fn record_automatic_attempt(path: &Path, now: u64) -> Result<bool, UpdateServiceError> {
    let mut state = load_update_state(path)?;
    if state.version != UPDATE_STATE_VERSION {
        return Err(UpdateServiceError::InvalidFeed);
    }
    if state
        .last_automatic_attempt_at
        .is_some_and(|last| last <= now && now - last < AUTOMATIC_CHECK_INTERVAL.as_secs())
    {
        return Ok(false);
    }
    state.last_automatic_attempt_at = Some(now);
    write_update_state(path, &state)?;
    Ok(true)
}

fn load_update_state(path: &Path) -> Result<UpdateState, UpdateServiceError> {
    if !path.exists() {
        return Ok(UpdateState {
            version: UPDATE_STATE_VERSION,
            last_automatic_attempt_at: None,
        });
    }
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.file_type().is_file() || metadata.file_type().is_symlink() {
        return Err(UpdateServiceError::Io(std::io::Error::other(
            "update state is not a regular file",
        )));
    }
    if metadata.len() > MAX_STATE_BYTES {
        return Err(UpdateServiceError::Io(std::io::Error::other(
            "update state exceeds its size limit",
        )));
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    OpenOptions::new()
        .read(true)
        .open(path)?
        .take(MAX_STATE_BYTES + 1)
        .read_to_end(&mut bytes)?;
    Ok(serde_json::from_slice(&bytes)?)
}

fn write_update_state(path: &Path, state: &UpdateState) -> Result<(), UpdateServiceError> {
    let parent = path
        .parent()
        .ok_or_else(|| std::io::Error::other("update state path has no parent"))?;
    fs::create_dir_all(parent)?;
    let temporary = path.with_extension("json.tmp");
    let backup = path.with_extension("json.bak");
    let bytes = serde_json::to_vec_pretty(state)?;
    let mut file = OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(&temporary)?;
    file.write_all(&bytes)?;
    file.write_all(b"\n")?;
    file.sync_all()?;
    drop(file);
    if backup.exists() {
        fs::remove_file(&backup)?;
    }
    if path.exists() {
        fs::rename(path, &backup)?;
    }
    if let Err(error) = fs::rename(&temporary, path) {
        if backup.exists() {
            let _ = fs::rename(&backup, path);
        }
        return Err(error.into());
    }
    if backup.exists() {
        fs::remove_file(backup)?;
    }
    Ok(())
}

const fn update_state_version() -> u32 {
    UPDATE_STATE_VERSION
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::tempdir;

    use super::{
        AUTOMATIC_CHECK_INTERVAL, MAX_RELEASE_NOTES_CHARS, bounded_release_notes,
        load_update_state, record_automatic_attempt,
    };

    #[test]
    fn automatic_checks_are_persistently_throttled_for_twenty_four_hours() {
        let directory = tempdir().expect("tempdir");
        let path = directory.path().join("state").join("update-state.json");
        assert!(record_automatic_attempt(&path, 10_000).expect("first attempt"));
        assert!(!record_automatic_attempt(&path, 10_001).expect("throttled"));
        assert!(
            record_automatic_attempt(&path, 10_000 + AUTOMATIC_CHECK_INTERVAL.as_secs())
                .expect("next day")
        );
        assert_eq!(
            load_update_state(&path)
                .expect("load state")
                .last_automatic_attempt_at,
            Some(10_000 + AUTOMATIC_CHECK_INTERVAL.as_secs())
        );
    }

    #[test]
    fn future_timestamps_do_not_suppress_checks_indefinitely() {
        let directory = tempdir().expect("tempdir");
        let path = directory.path().join("update-state.json");
        fs::write(&path, br#"{"version":1,"lastAutomaticAttemptAt":999999}"#).expect("write state");
        assert!(record_automatic_attempt(&path, 100).expect("clock recovery"));
    }

    #[test]
    fn malformed_and_oversized_state_fail_closed() {
        let directory = tempdir().expect("tempdir");
        let path = directory.path().join("update-state.json");
        fs::write(&path, b"not json").expect("write malformed");
        assert!(record_automatic_attempt(&path, 100).is_err());
        fs::write(&path, vec![b'x'; 16 * 1024 + 1]).expect("write oversized");
        assert!(record_automatic_attempt(&path, 100).is_err());
    }

    #[test]
    fn release_notes_are_control_filtered_and_bounded() {
        let notes = format!(
            "safe\u{0000} text {}",
            "x".repeat(MAX_RELEASE_NOTES_CHARS + 10)
        );
        let bounded = bounded_release_notes(&notes);
        assert!(!bounded.contains('\u{0000}'));
        assert_eq!(bounded.chars().count(), MAX_RELEASE_NOTES_CHARS);
    }
}
