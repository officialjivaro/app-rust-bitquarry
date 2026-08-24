use std::fs;
use std::io;
use std::path::PathBuf;

pub const VENDOR_DIRECTORY_NAME: &str = "Jivaro";
pub const PRODUCT_DIRECTORY_NAME: &str = "BitQuarry";

#[derive(Clone, Debug)]
pub struct AppPaths {
    pub data_dir: PathBuf,
    pub config_dir: PathBuf,
    pub settings_file: PathBuf,
    pub downloads_dir: PathBuf,
    pub state_dir: PathBuf,
    pub update_state_file: PathBuf,
    pub blocklist_cache_file: PathBuf,
    pub engine_state_dir: PathBuf,
    pub metainfo_dir: PathBuf,
    pub logs_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub webview_dir: PathBuf,
    pub lock_file: PathBuf,
}

impl AppPaths {
    pub fn resolve() -> io::Result<Self> {
        let profile = user_profile_directory()?;
        Self::from_profile(profile)
    }

    fn from_profile(profile: PathBuf) -> io::Result<Self> {
        if !profile.is_absolute() {
            return Err(io::Error::other(
                "the current user profile path is not absolute",
            ));
        }
        let data_dir = profile
            .join(VENDOR_DIRECTORY_NAME)
            .join(PRODUCT_DIRECTORY_NAME);
        let config_dir = data_dir.join("config");
        let settings_file = config_dir.join("settings.json");
        let downloads_dir = data_dir.join("downloads");
        let state_dir = data_dir.join("state");
        let update_state_file = state_dir.join("update-state.json");
        let engine_state_dir = state_dir.join("engine");
        let metainfo_dir = data_dir.join("metainfo");
        let logs_dir = data_dir.join("logs");
        let cache_dir = data_dir.join("cache");
        let blocklist_cache_file = cache_dir.join("blocklist").join("last-good.txt");
        let webview_dir = cache_dir.join("webview");
        let lock_file = state_dir.join("BitQuarry.lock");
        Ok(Self {
            data_dir,
            config_dir,
            settings_file,
            downloads_dir,
            state_dir,
            update_state_file,
            blocklist_cache_file,
            engine_state_dir,
            metainfo_dir,
            logs_dir,
            cache_dir,
            webview_dir,
            lock_file,
        })
    }

    pub fn prepare(&self) -> io::Result<()> {
        for path in [
            &self.data_dir,
            &self.config_dir,
            &self.downloads_dir,
            &self.state_dir,
            &self.engine_state_dir,
            &self.metainfo_dir,
            &self.logs_dir,
            &self.cache_dir,
            &self.webview_dir,
        ] {
            fs::create_dir_all(path)?;
        }
        Ok(())
    }

    pub fn log_hint() -> PathBuf {
        user_profile_directory()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(VENDOR_DIRECTORY_NAME)
            .join(PRODUCT_DIRECTORY_NAME)
            .join("logs")
    }
}

fn user_profile_directory() -> io::Result<PathBuf> {
    #[cfg(windows)]
    let variable = "USERPROFILE";
    #[cfg(not(windows))]
    let variable = "HOME";

    std::env::var_os(variable)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| io::Error::other(format!("{variable} is not available")))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::AppPaths;

    #[test]
    fn folder_layout_separates_durable_data_from_cache() {
        let paths = AppPaths::from_profile(PathBuf::from(r"C:\Users\Casey"))
            .expect("absolute test profile");
        assert_eq!(
            paths.data_dir,
            PathBuf::from(r"C:\Users\Casey\Jivaro\BitQuarry")
        );
        assert_eq!(paths.settings_file, paths.config_dir.join("settings.json"));
        assert_eq!(paths.engine_state_dir, paths.state_dir.join("engine"));
        assert_eq!(
            paths.update_state_file,
            paths.state_dir.join("update-state.json")
        );
        assert_eq!(
            paths.blocklist_cache_file,
            paths.cache_dir.join("blocklist").join("last-good.txt")
        );
        assert_eq!(paths.metainfo_dir, paths.data_dir.join("metainfo"));
        assert_eq!(paths.webview_dir, paths.cache_dir.join("webview"));
        assert!(!paths.metainfo_dir.starts_with(&paths.cache_dir));
    }
}
