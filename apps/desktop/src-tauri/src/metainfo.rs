use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use bitquarry_engine::{AddPreview, DownloadId};

#[derive(Clone, Debug)]
pub struct ManagedMetainfoStore {
    root: PathBuf,
}

impl ManagedMetainfoStore {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    pub fn write(&self, preview: &AddPreview) -> io::Result<PathBuf> {
        validate_info_hash(&preview.info_hash)?;
        fs::create_dir_all(&self.root)?;
        reject_link(&self.root)?;
        let path = self.root.join(format!("{}.torrent", preview.info_hash));
        let temporary = self.root.join(format!("{}.torrent.tmp", preview.info_hash));
        let mut file = OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .open(&temporary)?;
        file.write_all(&preview.metainfo_bytes)?;
        file.sync_all()?;
        drop(file);
        replace_file(&temporary, &path)?;
        Ok(path)
    }

    pub fn delete(&self, id: &DownloadId) -> io::Result<bool> {
        let path = self.root.join(format!("{}.torrent", id.as_str()));
        match fs::remove_file(path) {
            Ok(()) => Ok(true),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error),
        }
    }

    #[cfg(test)]
    fn path_for_hash(&self, info_hash: &str) -> PathBuf {
        self.root.join(format!("{info_hash}.torrent"))
    }
}

fn validate_info_hash(value: &str) -> io::Result<()> {
    if value.len() != 40 || !value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(io::Error::other("managed metainfo requires a v1 info hash"));
    }
    Ok(())
}

fn reject_link(path: &Path) -> io::Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    if metadata.file_type().is_symlink() || metadata_is_reparse_point(&metadata) {
        return Err(io::Error::other(
            "managed metainfo directory cannot be a link or reparse point",
        ));
    }
    if !metadata.is_dir() {
        return Err(io::Error::other("managed metainfo path is not a directory"));
    }
    Ok(())
}

#[cfg(windows)]
fn metadata_is_reparse_point(metadata: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;

    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
    metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(not(windows))]
fn metadata_is_reparse_point(_metadata: &fs::Metadata) -> bool {
    false
}

fn replace_file(temporary: &Path, destination: &Path) -> io::Result<()> {
    let backup = destination.with_extension("torrent.bak");
    if backup.exists() {
        fs::remove_file(&backup)?;
    }
    if destination.exists() {
        fs::rename(destination, &backup)?;
    }
    if let Err(error) = fs::rename(temporary, destination) {
        if backup.exists() {
            let _ = fs::rename(&backup, destination);
        }
        return Err(error);
    }
    if backup.exists() {
        fs::remove_file(backup)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use bitquarry_engine::{AddPreview, DownloadId, DownloadSourceKind};
    use tempfile::tempdir;

    use super::ManagedMetainfoStore;

    const HASH: &str = "0123456789abcdef0123456789abcdef01234567";

    fn preview(bytes: &[u8]) -> AddPreview {
        AddPreview {
            info_hash: HASH.into(),
            name: "test".into(),
            source_kind: DownloadSourceKind::TorrentFile,
            files: Vec::new(),
            total_bytes: 0,
            trackers: Vec::new(),
            metainfo_bytes: bytes.to_vec(),
        }
    }

    #[test]
    fn managed_copy_is_replaced_and_deleted_by_info_hash_only() {
        let temp = tempdir().expect("tempdir");
        let store = ManagedMetainfoStore::new(temp.path().join("metainfo"));
        store.write(&preview(b"first")).expect("write first");
        store.write(&preview(b"second")).expect("replace");
        assert_eq!(
            std::fs::read(store.path_for_hash(HASH)).expect("read managed copy"),
            b"second"
        );
        let id = DownloadId::from_str(HASH).expect("valid id");
        assert!(store.delete(&id).expect("delete"));
        assert!(!store.delete(&id).expect("already absent"));
    }

    #[test]
    fn invalid_hash_never_becomes_a_path() {
        let temp = tempdir().expect("tempdir");
        let store = ManagedMetainfoStore::new(temp.path().join("metainfo"));
        let mut invalid = preview(b"data");
        invalid.info_hash = "../escape".into();
        assert!(store.write(&invalid).is_err());
    }
}
