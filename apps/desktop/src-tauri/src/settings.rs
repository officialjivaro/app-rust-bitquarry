use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use bitquarry_engine::{
    EngineRuntimeSettings, ProtocolEncryptionMode, SeedingPolicy, TorrentRateLimits,
};

pub const SETTINGS_VERSION: u32 = 4;
pub const DEFAULT_UPLOAD_LIMIT_KBPS: u32 = 100;
pub const DEFAULT_MAX_ACTIVE_DOWNLOADS: u16 = 3;
pub const DEFAULT_MAX_ACTIVE_SEEDS: u16 = 5;
const MAX_RATE_LIMIT_KBPS: u32 = 34_000_000;
const MAX_QUEUE_LIMIT: u16 = 1_000;
const MIN_LISTEN_PORT: u16 = 1_024;
const MAX_PEER_LIMIT: u16 = 5_000;
pub const DEFAULT_PEERS_PER_TORRENT: u16 = 80;
pub const DEFAULT_TOTAL_PEERS: u16 = 200;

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
    #[serde(default)]
    pub network: NetworkSettings,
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
            network: NetworkSettings::default(),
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
        self.network.validate()?;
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkSettings {
    #[serde(default = "disabled_protocol_encryption")]
    pub protocol_encryption: ProtocolEncryptionMode,
    pub incoming_connections: bool,
    pub listen_port: u16,
    pub dht: bool,
    pub pex: bool,
    pub lsd: bool,
    pub upnp: bool,
    pub nat_pmp: bool,
    pub peer_limit_per_torrent: u16,
    pub peer_limit_total: u16,
    #[serde(default)]
    pub proxy: ProxySettings,
    #[serde(default)]
    pub blocklist: BlocklistSettings,
}

impl Default for NetworkSettings {
    fn default() -> Self {
        Self {
            protocol_encryption: ProtocolEncryptionMode::Prefer,
            incoming_connections: true,
            listen_port: random_listen_port(),
            dht: true,
            pex: true,
            lsd: false,
            upnp: false,
            nat_pmp: false,
            peer_limit_per_torrent: DEFAULT_PEERS_PER_TORRENT,
            peer_limit_total: DEFAULT_TOTAL_PEERS,
            proxy: ProxySettings::default(),
            blocklist: BlocklistSettings::default(),
        }
    }
}

impl NetworkSettings {
    fn validate(&self) -> Result<(), SettingsError> {
        if self.listen_port < MIN_LISTEN_PORT {
            return Err(SettingsError::Invalid(format!(
                "the listen port must be between {MIN_LISTEN_PORT} and {}",
                u16::MAX
            )));
        }
        if self.peer_limit_per_torrent == 0 || self.peer_limit_per_torrent > MAX_PEER_LIMIT {
            return Err(SettingsError::Invalid(format!(
                "the per-torrent peer limit must be between 1 and {MAX_PEER_LIMIT}"
            )));
        }
        if self.peer_limit_total < self.peer_limit_per_torrent
            || self.peer_limit_total > MAX_PEER_LIMIT
        {
            return Err(SettingsError::Invalid(format!(
                "the total peer limit must be between the per-torrent limit and {MAX_PEER_LIMIT}"
            )));
        }
        self.proxy.validate()?;
        self.blocklist.validate()?;
        Ok(())
    }

    pub fn effective(
        &self,
        password: Option<&str>,
    ) -> Result<EffectiveNetworkSettings, SettingsError> {
        self.validate()?;
        let strict_proxy = self.proxy.enabled && self.proxy.strict;
        Ok(EffectiveNetworkSettings {
            protocol_encryption: self.protocol_encryption,
            incoming_connections: self.incoming_connections && !strict_proxy,
            listen_port: self.listen_port,
            dht: self.dht && !strict_proxy,
            pex: self.pex,
            lsd: self.lsd && !strict_proxy,
            upnp: self.upnp && self.incoming_connections && !strict_proxy,
            nat_pmp: self.nat_pmp && self.incoming_connections && !strict_proxy,
            udp_trackers: !strict_proxy,
            peer_limit_per_torrent: usize::from(self.peer_limit_per_torrent),
            peer_limit_total: usize::from(self.peer_limit_total),
            proxy_url: self.proxy.url(password)?,
            strict_proxy,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxySettings {
    pub enabled: bool,
    pub strict: bool,
    pub host: String,
    pub port: u16,
    pub username: String,
}

impl Default for ProxySettings {
    fn default() -> Self {
        Self {
            enabled: false,
            strict: true,
            host: String::new(),
            port: 1080,
            username: String::new(),
        }
    }
}

impl ProxySettings {
    fn validate(&self) -> Result<(), SettingsError> {
        if self.host.len() > 253
            || self.username.len() > 255
            || self.host.chars().any(char::is_control)
            || self.username.chars().any(char::is_control)
        {
            return Err(SettingsError::Invalid(
                "proxy host or username is too long or contains control characters".into(),
            ));
        }
        if self.enabled && (self.host.trim().is_empty() || self.port == 0) {
            return Err(SettingsError::Invalid(
                "an enabled proxy requires a host and port".into(),
            ));
        }
        if self.enabled {
            let _ = self.url(None)?;
        }
        Ok(())
    }

    fn url(&self, password: Option<&str>) -> Result<Option<String>, SettingsError> {
        if !self.enabled {
            return Ok(None);
        }
        let mut url = url::Url::parse("socks5h://127.0.0.1:1080")
            .map_err(|error| SettingsError::Invalid(format!("proxy URL failed: {error}")))?;
        url.set_host(Some(self.host.trim())).map_err(|_| {
            SettingsError::Invalid("the proxy host is not a valid hostname or IP address".into())
        })?;
        url.set_port(Some(self.port))
            .map_err(|_| SettingsError::Invalid("the proxy port is invalid".into()))?;
        if !self.username.is_empty() || password.is_some() {
            url.set_username(&self.username)
                .map_err(|_| SettingsError::Invalid("the proxy username is invalid".into()))?;
            url.set_password(password)
                .map_err(|_| SettingsError::Invalid("the proxy password is invalid".into()))?;
        }
        Ok(Some(url.into()))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlocklistSettings {
    pub enabled: bool,
    pub source: String,
}

impl BlocklistSettings {
    fn validate(&self) -> Result<(), SettingsError> {
        if self.source.len() > 2_048 || self.source.chars().any(char::is_control) {
            return Err(SettingsError::Invalid(
                "the blocklist source is too long or contains control characters".into(),
            ));
        }
        if !self.enabled {
            return Ok(());
        }
        let source = self.source.trim();
        if source.is_empty() {
            return Err(SettingsError::Invalid(
                "an enabled blocklist requires a local path or HTTPS URL".into(),
            ));
        }
        if Path::new(source).is_absolute() {
            return Ok(());
        }
        let url = url::Url::parse(source)
            .map_err(|_| SettingsError::Invalid("the blocklist source is invalid".into()))?;
        if url.scheme() != "https"
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err(SettingsError::Invalid(
                "remote blocklists must use a credential-free HTTPS URL without a query or fragment"
                    .into(),
            ));
        }
        Ok(())
    }
}

/// Effective startup-only network policy. Deliberately does not implement
/// `Debug` or serialization because `proxy_url` may contain a password.
#[derive(Clone, PartialEq, Eq)]
pub struct EffectiveNetworkSettings {
    pub protocol_encryption: ProtocolEncryptionMode,
    pub incoming_connections: bool,
    pub listen_port: u16,
    pub dht: bool,
    pub pex: bool,
    pub lsd: bool,
    pub upnp: bool,
    pub nat_pmp: bool,
    pub udp_trackers: bool,
    pub peer_limit_per_torrent: usize,
    pub peer_limit_total: usize,
    pub proxy_url: Option<String>,
    pub strict_proxy: bool,
}

fn random_listen_port() -> u16 {
    const FIRST_DYNAMIC_PORT: u16 = 49_152;
    const DYNAMIC_PORT_COUNT: u16 = u16::MAX - FIRST_DYNAMIC_PORT + 1;
    let mut random = [0_u8; 2];
    if getrandom::fill(&mut random).is_ok() {
        return FIRST_DYNAMIC_PORT + u16::from_le_bytes(random) % DYNAMIC_PORT_COUNT;
    }
    let fallback = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.subsec_nanos())
        .unwrap_or_default()
        ^ std::process::id();
    FIRST_DYNAMIC_PORT + (fallback as u16) % DYNAMIC_PORT_COUNT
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
        Some(1..=3) => {
            value["version"] = serde_json::Value::from(SETTINGS_VERSION);
            let mut migrated: AppSettings = serde_json::from_value(value)?;
            // Existing installs keep their historical plaintext behavior.
            migrated.network.protocol_encryption = ProtocolEncryptionMode::Disabled;
            Ok(migrated)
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
    migrated.network.protocol_encryption = ProtocolEncryptionMode::Disabled;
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

const fn disabled_protocol_encryption() -> ProtocolEncryptionMode {
    ProtocolEncryptionMode::Disabled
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
    use bitquarry_engine::ProtocolEncryptionMode;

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
        assert_eq!(
            settings.network.protocol_encryption,
            ProtocolEncryptionMode::Prefer
        );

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
        assert_eq!(
            migrated.network.protocol_encryption,
            ProtocolEncryptionMode::Disabled
        );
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
    fn version_two_settings_gain_v05_network_defaults() {
        let temp = tempdir().expect("tempdir");
        let path = temp.path().join("settings.json");
        let downloads = temp.path().join("downloads");
        let value = serde_json::json!({
            "version": 2,
            "downloads": { "defaultPath": downloads },
            "bandwidth": { "downloadLimitKbps": null, "uploadLimitKbps": 100 },
            "queue": { "maxActiveDownloads": 3, "maxActiveSeeds": 5 },
            "seeding": { "mode": "unlimited", "ratioLimit": 2.0, "timeLimitMinutes": 60 },
            "appearance": { "theme": "dark" },
            "desktop": { "closeBehavior": "tray", "startWithWindows": false, "startMinimized": true },
            "notifications": { "enabled": true, "hideTorrentNames": false },
            "updates": { "automaticChecks": true }
        });
        fs::write(&path, serde_json::to_vec(&value).expect("encode v2")).expect("write v2");

        let migrated =
            load_or_create(&path, AppSettings::defaults(downloads.clone())).expect("migrate v2");

        assert_eq!(migrated.version, SETTINGS_VERSION);
        assert_eq!(migrated.downloads.default_path, downloads);
        assert!(migrated.network.incoming_connections);
        assert!(migrated.network.dht);
        assert!(migrated.network.pex);
        assert!(!migrated.network.lsd);
        assert_eq!(migrated.network.peer_limit_per_torrent, 80);
        assert_eq!(migrated.network.peer_limit_total, 200);
        assert!((49152..=65535).contains(&migrated.network.listen_port));
        assert_eq!(
            migrated.network.protocol_encryption,
            ProtocolEncryptionMode::Disabled
        );
    }

    #[test]
    fn version_three_settings_preserve_plaintext_protocol_behavior() {
        let temp = tempdir().expect("tempdir");
        let path = temp.path().join("settings.json");
        let mut value = serde_json::to_value(AppSettings::defaults(temp.path().join("downloads")))
            .expect("serialize defaults");
        value["version"] = serde_json::Value::from(3);
        value["network"]
            .as_object_mut()
            .expect("network object")
            .remove("protocolEncryption");
        fs::write(&path, serde_json::to_vec(&value).expect("encode v3")).expect("write v3");

        let migrated = load_or_create(&path, AppSettings::defaults(temp.path().join("downloads")))
            .expect("migrate v3");

        assert_eq!(migrated.version, SETTINGS_VERSION);
        assert_eq!(
            migrated.network.protocol_encryption,
            ProtocolEncryptionMode::Disabled
        );
    }

    #[test]
    fn strict_proxy_is_fail_closed_and_settings_never_serialize_a_password() {
        let mut settings =
            AppSettings::defaults(PathBuf::from(r"C:\Users\Casey\Jivaro\BitQuarry\downloads"));
        settings.network.lsd = true;
        settings.network.upnp = true;
        settings.network.nat_pmp = true;
        settings.network.proxy.enabled = true;
        settings.network.proxy.strict = true;
        settings.network.proxy.host = "proxy.example".into();
        settings.network.proxy.username = "casey".into();

        let effective = settings
            .network
            .effective(Some("fixture secret"))
            .expect("effective network");

        assert!(effective.strict_proxy);
        assert!(!effective.incoming_connections);
        assert!(!effective.dht);
        assert!(!effective.lsd);
        assert!(!effective.upnp);
        assert!(!effective.nat_pmp);
        assert!(!effective.udp_trackers);
        assert!(effective.pex);
        let proxy_url = effective.proxy_url.as_deref().expect("proxy URL");
        let parsed = url::Url::parse(proxy_url).expect("parse effective proxy URL");
        assert_eq!(parsed.scheme(), "socks5h");
        assert_eq!(parsed.host_str(), Some("proxy.example"));
        assert_eq!(parsed.port(), Some(1080));
        assert_eq!(parsed.username(), "casey");
        assert!(parsed.password().is_some());

        let persisted = serde_json::to_string(&settings).expect("serialize settings");
        assert!(!persisted.to_ascii_lowercase().contains("password"));
        assert!(!persisted.contains("fixture secret"));
    }

    #[test]
    fn non_strict_proxy_keeps_explicit_direct_services_without_peer_fallback() {
        let mut settings =
            AppSettings::defaults(PathBuf::from(r"C:\Users\Casey\Jivaro\BitQuarry\downloads"));
        settings.network.lsd = true;
        settings.network.upnp = true;
        settings.network.nat_pmp = true;
        settings.network.proxy.enabled = true;
        settings.network.proxy.strict = false;
        settings.network.proxy.host = "127.0.0.1".into();

        let effective = settings.network.effective(None).expect("effective network");

        assert!(!effective.strict_proxy);
        assert!(effective.incoming_connections);
        assert!(effective.dht);
        assert!(effective.pex);
        assert!(effective.lsd);
        assert!(effective.upnp);
        assert!(effective.nat_pmp);
        assert!(effective.udp_trackers);
        assert_eq!(
            effective.proxy_url.as_deref(),
            Some("socks5h://127.0.0.1:1080")
        );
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
