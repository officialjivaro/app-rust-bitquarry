use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub const DATA_DIRECTORY_NAME: &str = "BitQuarry-data";

#[derive(Clone, Debug)]
pub struct PortablePaths {
    pub data_dir: PathBuf,
    pub downloads_dir: PathBuf,
    pub state_dir: PathBuf,
    pub logs_dir: PathBuf,
    pub webview_dir: PathBuf,
    pub lock_file: PathBuf,
}

impl PortablePaths {
    pub fn resolve() -> io::Result<Self> {
        let executable = dunce::canonicalize(std::env::current_exe()?)?;
        let executable_dir = executable
            .parent()
            .ok_or_else(|| io::Error::other("the executable has no parent directory"))?
            .to_path_buf();
        let data_dir = executable_dir.join(DATA_DIRECTORY_NAME);
        let downloads_dir = data_dir.join("Downloads");
        let state_dir = data_dir.join("state");
        let logs_dir = data_dir.join("logs");
        let webview_dir = data_dir.join("cache").join("webview");
        let lock_file = state_dir.join("BitQuarry.lock");
        Ok(Self {
            data_dir,
            downloads_dir,
            state_dir,
            logs_dir,
            webview_dir,
            lock_file,
        })
    }

    pub fn prepare(&self) -> io::Result<()> {
        for path in [
            &self.data_dir,
            &self.downloads_dir,
            &self.state_dir,
            &self.logs_dir,
            &self.webview_dir,
        ] {
            fs::create_dir_all(path)?;
        }
        Ok(())
    }

    pub fn log_hint() -> PathBuf {
        std::env::current_exe()
            .ok()
            .and_then(|path| path.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| PathBuf::from("."))
            .join(DATA_DIRECTORY_NAME)
            .join("logs")
    }
}
