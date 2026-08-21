use std::collections::{HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};

use bitquarry_protocol::Magnet;

pub const MAX_ACTIVATIONS: usize = 32;
pub const MAX_MAGNET_BYTES: usize = 16 * 1024;

#[derive(Clone, Debug)]
pub enum Activation {
    TorrentFile(PathBuf),
    Magnet(String),
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
enum ActivationKey {
    TorrentFile(String),
    Magnet([u8; 20]),
}

#[derive(Clone, Debug)]
struct QueueItem {
    key: ActivationKey,
    activation: Activation,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EnqueueSummary {
    pub pending: usize,
    pub accepted: usize,
    pub rejected: usize,
}

#[derive(Debug, Default)]
pub struct ActivationQueue {
    pending: VecDeque<QueueItem>,
    keys: HashSet<ActivationKey>,
}

impl ActivationQueue {
    pub fn enqueue_arguments(&mut self, arguments: &[String], cwd: &Path) -> EnqueueSummary {
        let mut summary = EnqueueSummary::default();
        for argument in arguments {
            if argument.eq_ignore_ascii_case("--autostart")
                || argument.eq_ignore_ascii_case("--verify-signed-update")
                || looks_like_executable(argument)
            {
                continue;
            }
            let candidate = if starts_with_magnet(argument) {
                validate_magnet(argument).map(|(activation, key)| QueueItem { activation, key })
            } else {
                let path = Path::new(argument);
                let path = if path.is_absolute() {
                    path.to_path_buf()
                } else {
                    cwd.join(path)
                };
                validate_torrent_path(&path).map(|(activation, key)| QueueItem { activation, key })
            };
            self.enqueue_candidate(candidate, &mut summary);
        }
        summary.pending = self.pending.len();
        summary
    }

    pub fn enqueue_paths<I>(&mut self, paths: I) -> EnqueueSummary
    where
        I: IntoIterator<Item = PathBuf>,
    {
        let mut summary = EnqueueSummary::default();
        for path in paths {
            let candidate =
                validate_torrent_path(&path).map(|(activation, key)| QueueItem { activation, key });
            self.enqueue_candidate(candidate, &mut summary);
        }
        summary.pending = self.pending.len();
        summary
    }

    pub fn pop(&mut self) -> Option<Activation> {
        let item = self.pending.pop_front()?;
        self.keys.remove(&item.key);
        Some(item.activation)
    }

    pub fn len(&self) -> usize {
        self.pending.len()
    }

    fn enqueue_candidate(
        &mut self,
        candidate: Result<QueueItem, ActivationError>,
        summary: &mut EnqueueSummary,
    ) {
        let Ok(item) = candidate else {
            summary.rejected += 1;
            return;
        };
        if self.pending.len() >= MAX_ACTIVATIONS || self.keys.contains(&item.key) {
            summary.rejected += 1;
            return;
        }
        self.keys.insert(item.key.clone());
        self.pending.push_back(item);
        summary.accepted += 1;
    }
}

#[derive(Debug, thiserror::Error)]
enum ActivationError {
    #[error("invalid torrent activation")]
    InvalidTorrent,
    #[error("invalid magnet activation")]
    InvalidMagnet,
}

fn validate_magnet(value: &str) -> Result<(Activation, ActivationKey), ActivationError> {
    if value.len() > MAX_MAGNET_BYTES || value.chars().any(char::is_control) {
        return Err(ActivationError::InvalidMagnet);
    }
    let magnet = Magnet::parse(value).map_err(|_| ActivationError::InvalidMagnet)?;
    Ok((
        Activation::Magnet(value.to_owned()),
        ActivationKey::Magnet(magnet.info_hash),
    ))
}

fn validate_torrent_path(value: &Path) -> Result<(Activation, ActivationKey), ActivationError> {
    if !value
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("torrent"))
    {
        return Err(ActivationError::InvalidTorrent);
    }
    let metadata = fs::symlink_metadata(value).map_err(|_| ActivationError::InvalidTorrent)?;
    if !metadata.file_type().is_file()
        || metadata.file_type().is_symlink()
        || metadata_is_reparse_point(&metadata)
    {
        return Err(ActivationError::InvalidTorrent);
    }
    let canonical = dunce::canonicalize(value).map_err(|_| ActivationError::InvalidTorrent)?;
    let key = path_key(&canonical);
    Ok((
        Activation::TorrentFile(canonical),
        ActivationKey::TorrentFile(key),
    ))
}

#[cfg(windows)]
fn metadata_is_reparse_point(metadata: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;

    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(not(windows))]
fn metadata_is_reparse_point(_metadata: &fs::Metadata) -> bool {
    false
}

fn path_key(path: &Path) -> String {
    let value = path.to_string_lossy().into_owned();
    if cfg!(windows) {
        value.to_lowercase()
    } else {
        value
    }
}

fn starts_with_magnet(value: &str) -> bool {
    value
        .get(..7)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("magnet:"))
}

fn looks_like_executable(value: &str) -> bool {
    Path::new(value)
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("exe"))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::tempdir;

    use super::{Activation, ActivationQueue, MAX_ACTIVATIONS, MAX_MAGNET_BYTES};

    const MAGNET: &str =
        "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567&dn=Public%20data";

    #[test]
    fn arguments_keep_valid_order_and_deduplicate_by_identity() {
        let directory = tempdir().expect("tempdir");
        let torrent = directory.path().join("sample.torrent");
        fs::write(&torrent, b"metadata").expect("torrent fixture");
        let mut queue = ActivationQueue::default();
        let summary = queue.enqueue_arguments(
            &[
                "BitQuarry.exe".to_owned(),
                torrent.display().to_string(),
                MAGNET.to_owned(),
                MAGNET.replace("Public%20data", "Same%20hash"),
            ],
            directory.path(),
        );
        assert_eq!(summary.accepted, 2);
        assert_eq!(summary.rejected, 1);
        assert_eq!(summary.pending, 2);
        assert!(matches!(queue.pop(), Some(Activation::TorrentFile(_))));
        assert!(matches!(queue.pop(), Some(Activation::Magnet(_))));
    }

    #[test]
    fn relative_paths_resolve_against_the_supplied_working_directory() {
        let directory = tempdir().expect("tempdir");
        fs::write(directory.path().join("sample.torrent"), b"metadata").expect("fixture");
        let mut queue = ActivationQueue::default();
        let summary = queue.enqueue_arguments(&["sample.torrent".to_owned()], directory.path());
        assert_eq!(summary.accepted, 1);
        let Some(Activation::TorrentFile(path)) = queue.pop() else {
            panic!("expected torrent activation");
        };
        assert!(path.is_absolute());
    }

    #[test]
    fn invalid_inputs_are_rejected_without_becoming_queue_data() {
        let directory = tempdir().expect("tempdir");
        let wrong = directory.path().join("sample.txt");
        fs::write(&wrong, b"not torrent metadata").expect("fixture");
        let mut queue = ActivationQueue::default();
        let summary = queue.enqueue_arguments(
            &[
                wrong.display().to_string(),
                "magnet:?xt=urn:btih:not-a-hash".to_owned(),
                format!("magnet:{}", "x".repeat(MAX_MAGNET_BYTES)),
                "--unknown".to_owned(),
            ],
            directory.path(),
        );
        assert_eq!(summary.accepted, 0);
        assert_eq!(summary.rejected, 4);
        assert_eq!(queue.len(), 0);
    }

    #[test]
    fn queue_capacity_is_bounded() {
        let directory = tempdir().expect("tempdir");
        let paths: Vec<_> = (0..MAX_ACTIVATIONS + 3)
            .map(|index| {
                let path = directory.path().join(format!("{index}.torrent"));
                fs::write(&path, b"metadata").expect("fixture");
                path
            })
            .collect();
        let mut queue = ActivationQueue::default();
        let summary = queue.enqueue_paths(paths);
        assert_eq!(summary.accepted, MAX_ACTIVATIONS);
        assert_eq!(summary.rejected, 3);
        assert_eq!(queue.len(), MAX_ACTIVATIONS);
    }
}
