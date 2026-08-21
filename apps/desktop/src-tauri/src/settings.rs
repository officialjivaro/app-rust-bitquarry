use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use bitquarry_engine::{EngineRuntimeSettings, SeedingPolicy, TorrentRateLimits};

pub const SETTINGS_VERSION: u32 = 2;
pub const DEFAULT_UPLOAD_LIMIT_KBPS: u32 = 100;
pub const DEFAULT_MAX_ACTIVE_DOWNLOADS: u16 = 3;
pub const DEFAULT_MAX_ACTIVE_SEEDS: u16 = 5;
const MAX_RATE_LIMIT_KBPS: u32 = 34_000_000;
const MAX_QUEUE_LIMIT: u16 = 1_000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    #[serde(default = "settings_version")]
    pub version: u32,
    pub downloads: DownloadSettings,
    #[serde(default)]
    pub bandwidth: BandwidthSettings,
    #[serde(default)]
    pub queue: QueueSettings,
    #[serde(default)]
    pub seeding: SeedingSettings,
    #[serde(default)]
    pub appearance: AppearanceSettings,
    #[serde(default)]
    pub desktop: DesktopSettings,
    #[serde(default)]
    pub notifications: NotificationSettings,
    #[serde(default)]
    pub updates: UpdateSettings,
}

impl AppSettings {
    pub fn defaults(default_download_path: PathBuf) -> Self {
        Self {
            version: SETTINGS_VERSION,
            downloads: DownloadSettings {
                default_path: default_download_path,
            },
            bandwidth: BandwidthSettings::default(),
            queue: QueueSettings::default(),
            seeding: SeedingSettings::default(),
            appearance: AppearanceSettings::default(),
            desktop: DesktopSettings::default(),
            notifications: NotificationSettings::default(),
            updates: UpdateSettings::default(),
        }
    }

    pub fn validate(&self) -> Result<(), SettingsError> {
        if self.version != SETTINGS_VERSION {
            return Err(SettingsError::UnsupportedVersion(self.version));
        }
        if self.downloads.default_path.as_os_str().is_empty()
            || !self.downloads.default_path.is_absolute()
        {
            return Err(SettingsError::Invalid(
                "the default download path must be absolute".into(),
            ));
        }
        validate_rate("download limit", self.bandwidth.download_limit_kbps)?;
        validate_rate("upload limit", self.bandwidth.upload_limit_kbps)?;
        if self.queue.max_active_downloads == 0 || self.queue.max_active_downloads > MAX_QUEUE_LIMIT
        {
            return Err(SettingsError::Invalid(format!(
                "maximum active downloads must be between 1 and {MAX_QUEUE_LIMIT}"
            )));
        }
        if self.queue.max_active_seeds == 0 || self.queue.max_active_seeds > MAX_QUEUE_LIMIT {
            return Err(SettingsError::Invalid(format!(
                "maximum active seeds must be between 1 and {MAX_QUEUE_LIMIT}"
            )));
        }
        if !self.seeding.ratio_limit.is_finite()
            || !(0.1..=1000.0).contains(&self.seeding.ratio_limit)
        {
            return Err(SettingsError::Invalid(
                "the seeding ratio must be between 0.1 and 1000".into(),
            ));
        }
        if !(1..=525_600).contains(&self.seeding.time_limit_minutes) {
            return Err(SettingsError::Invalid(
                "the seeding time limit must be between 1 minute and 1 year".into(),
            ));
        }
        Ok(())
    }

    pub fn engine_runtime_settings(&self) -> EngineRuntimeSettings {
        EngineRuntimeSettings {
            global_rate_limits: TorrentRateLimits {
                download_limit_kbps: self.bandwidth.download_limit_kbps,
                upload_limit_kbps: self.bandwidth.upload_limit_kbps,
            },
            max_active_downloads: usize::from(self.queue.max_active_downloads),
            max_active_seeds: usize::from(self.queue.max_active_seeds),
            default_seeding_policy: self.seeding.engine_policy(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadSettings {
    pub default_path: PathBuf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BandwidthSettings {
    /// Decimal kilobits per second. `None` means unlimited.
    pub download_limit_kbps: Option<u32>,
    /// Decimal kilobits per second. `None` means unlimited.
    pub upload_limit_kbps: Option<u32>,
}

impl Default for BandwidthSettings {
    fn default() -> Self {
        Self {
            download_limit_kbps: None,
            upload_limit_kbps: Some(DEFAULT_UPLOAD_LIMIT_KBPS),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueSettings {
    pub max_active_downloads: u16,
    pub max_active_seeds: u16,
}

impl Default for QueueSettings {
    fn default() -> Self {
        Self {
            max_active_downloads: DEFAULT_MAX_ACTIVE_DOWNLOADS,
            max_active_seeds: DEFAULT_MAX_ACTIVE_SEEDS,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SeedingMode {
    Disabled,
    #[default]
    Unlimited,
    Ratio,
    Time,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeedingSettings {
    pub mode: SeedingMode,
    pub ratio_limit: f64,
    pub time_limit_minutes: u32,
}

impl Default for SeedingSettings {
    fn default() -> Self {
        Self {
            mode: SeedingMode::Unlimited,
            ratio_limit: 2.0,
            time_limit_minutes: 60,
        }
    }
}

impl SeedingSettings {
    pub fn engine_policy(self) -> SeedingPolicy {
        match self.mode {
            SeedingMode::Disabled => SeedingPolicy::Disabled,
            SeedingMode::Unlimited => SeedingPolicy::Unlimited,
            SeedingMode::Ratio => SeedingPolicy::Ratio {
                ratio: self.ratio_limit,
            },
            SeedingMode::Time => SeedingPolicy::Time {
                minutes: self.time_limit_minutes,
            },
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Theme {
    #[default]
    Dark,
    Light,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppearanceSettings {
    pub theme: Theme,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CloseBehavior {
    #[default]
    Tray,
    Quit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopSettings {
    pub close_behavior: CloseBehavior,
    pub start_with_windows: bool,
    pub start_minimized: bool,
}

impl Default for DesktopSettings {
    fn default() -> Self {
        Self {
            close_behavior: CloseBehavior::Tray,
            start_with_windows: false,
            start_minimized: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotificationSettings {
    pub enabled: bool,
    pub hide_torrent_names: bool,
}

impl Default for NotificationSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            hide_torrent_names: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateSettings {
    pub automatic_checks: bool,
}

impl Default for UpdateSettings {
    fn default() -> Self {
        Self {
            automatic_checks: true,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SettingsError {
    #[error("settings I/O failed: {0}")]
    Io(#[from] io::Error),
    #[error("settings JSON is invalid: {0}")]
    Json(#[from] serde_json::Error),
    #[error("settings version {0} is newer than this BitQuarry build supports")]
    UnsupportedVersion(u32),
    #[error("settings are invalid: {0}")]
    Invalid(String),
}

pub fn load_or_create(path: &Path, defaults: AppSettings) -> Result<AppSettings, SettingsError> {
    let settings = match fs::read(path) {
        Ok(bytes) => decode_and_migrate(&bytes, &defaults)?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => defaults,
        Err(error) => return Err(error.into()),
    };
    settings.validate()?;
    write_atomic(path, &settings)?;
    Ok(settings)
}

pub fn save(path: &Path, settings: &AppSettings) -> Result<(), SettingsError> {
    settings.validate()?;
    write_atomic(path, settings)
}

fn decode_and_migrate(bytes: &[u8], defaults: &AppSettings) -> Result<AppSettings, SettingsError> {
    let mut value: serde_json::Value = serde_json::from_slice(bytes)?;
    match value.get("version").and_then(serde_json::Value::as_u64) {
        Some(version) if version == u64::from(SETTINGS_VERSION) => {
            Ok(serde_json::from_value(value)?)
        }
        Some(1) => {
            value["version"] = serde_json::Value::from(SETTINGS_VERSION);
            Ok(serde_json::from_value(value)?)
        }
        Some(version) => Err(SettingsError::UnsupportedVersion(
            version.try_into().unwrap_or(u32::MAX),
        )),
        None => migrate_v0(value, defaults),
    }
}

fn migrate_v0(
    value: serde_json::Value,
    defaults: &AppSettings,
) -> Result<AppSettings, SettingsError> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct LegacySettings {
        default_download_path: Option<PathBuf>,
        stop_seeding_when_complete: Option<bool>,
        theme: Option<Theme>,
    }

    let legacy: LegacySettings = serde_json::from_value(value)?;
    let mut migrated = defaults.clone();
    if let Some(path) = legacy.default_download_path {
        migrated.downloads.default_path = path;
    }
    if legacy.stop_seeding_when_complete == Some(true) {
        migrated.seeding.mode = SeedingMode::Disabled;
    }
    if let Some(theme) = legacy.theme {
        migrated.appearance.theme = theme;
    }
    Ok(migrated)
}

fn write_atomic(path: &Path, settings: &AppSettings) -> Result<(), SettingsError> {
    let parent = path
        .parent()
        .ok_or_else(|| SettingsError::Invalid("settings path has no parent".into()))?;
    fs::create_dir_all(parent)?;
    let temporary = path.with_extension("json.tmp");
    let backup = path.with_extension("json.bak");
    let bytes = serde_json::to_vec_pretty(settings)?;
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

fn validate_rate(label: &str, value: Option<u32>) -> Result<(), SettingsError> {
    if value.is_some_and(|rate| rate == 0 || rate > MAX_RATE_LIMIT_KBPS) {
        return Err(SettingsError::Invalid(format!(
            "{label} must be between 1 and {MAX_RATE_LIMIT_KBPS} kbps, or unlimited"
        )));
    }
    Ok(())
}

const fn settings_version() -> u32 {
    SETTINGS_VERSION
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use tempfile::tempdir;

    use super::{
        AppSettings, CloseBehavior, DEFAULT_MAX_ACTIVE_DOWNLOADS, DEFAULT_MAX_ACTIVE_SEEDS,
        DEFAULT_UPLOAD_LIMIT_KBPS, SETTINGS_VERSION, SeedingMode, Theme, load_or_create, save,
    };

    #[test]
    fn defaults_match_the_accepted_v03_policy() {
        let settings =
            AppSettings::defaults(PathBuf::from(r"C:\Users\Casey\Jivaro\BitQuarry\downloads"));
        assert_eq!(settings.version, SETTINGS_VERSION);
        assert_eq!(settings.bandwidth.download_limit_kbps, None);
        assert_eq!(
            settings.bandwidth.upload_limit_kbps,
            Some(DEFAULT_UPLOAD_LIMIT_KBPS)
        );
        assert_eq!(
            settings.queue.max_active_downloads,
            DEFAULT_MAX_ACTIVE_DOWNLOADS
        );
        assert_eq!(settings.queue.max_active_seeds, DEFAULT_MAX_ACTIVE_SEEDS);
        assert_eq!(settings.seeding.mode, SeedingMode::Unlimited);
        assert_eq!(settings.desktop.close_behavior, CloseBehavior::Tray);
        assert!(!settings.desktop.start_with_windows);
        assert!(settings.desktop.start_minimized);
        assert!(settings.notifications.enabled);
        assert!(!settings.notifications.hide_torrent_names);
        assert!(settings.updates.automatic_checks);

        let runtime = settings.engine_runtime_settings();
        assert_eq!(runtime.global_rate_limits.download_limit_kbps, None);
        assert_eq!(runtime.global_rate_limits.upload_limit_kbps, Some(100));
        assert_eq!(runtime.max_active_downloads, 3);
        assert_eq!(runtime.max_active_seeds, 5);
        assert_eq!(
            runtime.default_seeding_policy,
            bitquarry_engine::SeedingPolicy::Unlimited
        );
    }

    #[test]
    fn missing_settings_are_created_and_round_trip() {
        let temp = tempdir().expect("tempdir");
        let path = temp.path().join("config").join("settings.json");
        let defaults = AppSettings::defaults(temp.path().join("downloads"));
        let loaded = load_or_create(&path, defaults.clone()).expect("create settings");
        assert_eq!(loaded, defaults);
        let decoded: AppSettings =
            serde_json::from_slice(&fs::read(path).expect("read settings")).expect("decode");
        assert_eq!(decoded, defaults);
    }

    #[test]
    fn legacy_settings_migrate_without_losing_user_choices() {
        let temp = tempdir().expect("tempdir");
        let path = temp.path().join("settings.json");
        let legacy_downloads = temp.path().join("old-downloads");
        let legacy = serde_json::json!({
            "defaultDownloadPath": legacy_downloads,
            "stopSeedingWhenComplete": true,
            "theme": "light"
        });
        fs::write(&path, serde_json::to_vec(&legacy).expect("encode legacy"))
            .expect("write legacy");
        let migrated = load_or_create(&path, AppSettings::defaults(temp.path().join("downloads")))
            .expect("migrate settings");
        assert_eq!(migrated.version, SETTINGS_VERSION);
        assert_eq!(migrated.downloads.default_path, legacy_downloads);
        assert_eq!(migrated.seeding.mode, SeedingMode::Disabled);
        assert_eq!(migrated.appearance.theme, Theme::Light);
    }

    #[test]
    fn version_one_settings_migrate_losslessly_with_v04_defaults() {
        let temp = tempdir().expect("tempdir");
        let path = temp.path().join("settings.json");
        let downloads = temp.path().join("custom-downloads");
        let value = serde_json::json!({
            "version": 1,
            "downloads": { "defaultPath": downloads },
            "bandwidth": { "downloadLimitKbps": 250, "uploadLimitKbps": 75 },
            "queue": { "maxActiveDownloads": 4, "maxActiveSeeds": 6 },
            "seeding": { "mode": "ratio", "ratioLimit": 3.5, "timeLimitMinutes": 90 },
            "appearance": { "theme": "light" }
        });
        fs::write(&path, serde_json::to_vec(&value).expect("encode v1")).expect("write v1");

        let migrated = load_or_create(&path, AppSettings::defaults(temp.path().join("downloads")))
            .expect("migrate v1");

        assert_eq!(migrated.version, SETTINGS_VERSION);
        assert_eq!(migrated.downloads.default_path, downloads);
        assert_eq!(migrated.bandwidth.download_limit_kbps, Some(250));
        assert_eq!(migrated.bandwidth.upload_limit_kbps, Some(75));
        assert_eq!(migrated.queue.max_active_downloads, 4);
        assert_eq!(migrated.queue.max_active_seeds, 6);
        assert_eq!(migrated.seeding.mode, SeedingMode::Ratio);
        assert_eq!(migrated.seeding.ratio_limit, 3.5);
        assert_eq!(migrated.seeding.time_limit_minutes, 90);
        assert_eq!(migrated.appearance.theme, Theme::Light);
        assert_eq!(migrated.desktop.close_behavior, CloseBehavior::Tray);
        assert!(!migrated.desktop.start_with_windows);
        assert!(migrated.desktop.start_minimized);
        assert!(migrated.notifications.enabled);
        assert!(!migrated.notifications.hide_torrent_names);
        assert!(migrated.updates.automatic_checks);
    }

    #[test]
    fn invalid_updates_do_not_replace_the_last_good_file() {
        let temp = tempdir().expect("tempdir");
        let path = temp.path().join("settings.json");
        let valid = AppSettings::defaults(temp.path().join("downloads"));
        save(&path, &valid).expect("save valid settings");
        let before = fs::read(&path).expect("read valid settings");
        let mut invalid = valid;
        invalid.bandwidth.upload_limit_kbps = Some(0);
        assert!(save(&path, &invalid).is_err());
        assert_eq!(fs::read(path).expect("read preserved settings"), before);
    }
}
