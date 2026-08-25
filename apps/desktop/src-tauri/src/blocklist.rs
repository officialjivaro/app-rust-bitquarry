use std::net::IpAddr;
use std::path::Path;
use std::time::Duration;

use serde::Serialize;

use crate::settings::BlocklistSettings;

const MAX_BLOCKLIST_BYTES: u64 = 16 * 1024 * 1024;
const MAX_BLOCKLIST_LINES: usize = 1_000_000;
const MAX_LINE_BYTES: usize = 512;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum BlocklistState {
    #[default]
    Disabled,
    Loaded,
    LastKnownGood,
    Error,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BlocklistStatus {
    pub state: BlocklistState,
    pub entries: usize,
    pub message: String,
}

pub struct PreparedBlocklist {
    pub engine_url: Option<String>,
    pub status: BlocklistStatus,
}

pub async fn prepare(
    settings: &BlocklistSettings,
    cache_file: &Path,
    proxy_url: Option<&str>,
) -> PreparedBlocklist {
    if !settings.enabled {
        return PreparedBlocklist {
            engine_url: None,
            status: BlocklistStatus::default(),
        };
    }

    let fresh = load_source(settings.source.trim(), proxy_url).await;
    match fresh {
        Ok(bytes) => match validate(&bytes) {
            Ok(entries) => match write_atomic(cache_file, &bytes).await {
                Ok(()) => prepared_cache(
                    cache_file,
                    BlocklistState::Loaded,
                    entries,
                    "Blocklist loaded.",
                ),
                Err(_) => {
                    last_known_good(cache_file, "Could not update the blocklist cache.").await
                }
            },
            Err(_) => last_known_good(cache_file, "The blocklist source was invalid.").await,
        },
        Err(_) => last_known_good(cache_file, "The blocklist source was unavailable.").await,
    }
}

async fn last_known_good(cache_file: &Path, reason: &str) -> PreparedBlocklist {
    match read_bounded(cache_file).await.and_then(|bytes| {
        let entries = validate(&bytes)?;
        Ok((bytes, entries))
    }) {
        Ok((_, entries)) => prepared_cache(
            cache_file,
            BlocklistState::LastKnownGood,
            entries,
            "Using the last-known-good blocklist.",
        ),
        Err(_) => PreparedBlocklist {
            engine_url: None,
            status: BlocklistStatus {
                state: BlocklistState::Error,
                entries: 0,
                message: reason.to_owned(),
            },
        },
    }
}

fn prepared_cache(
    cache_file: &Path,
    state: BlocklistState,
    entries: usize,
    message: &str,
) -> PreparedBlocklist {
    let engine_url = url::Url::from_file_path(cache_file)
        .ok()
        .map(Into::<String>::into);
    PreparedBlocklist {
        engine_url,
        status: BlocklistStatus {
            state,
            entries,
            message: message.to_owned(),
        },
    }
}

async fn load_source(source: &str, proxy_url: Option<&str>) -> Result<Vec<u8>, BlocklistError> {
    let path = Path::new(source);
    if path.is_absolute() {
        return read_bounded(path).await;
    }

    let url = url::Url::parse(source).map_err(|_| BlocklistError)?;
    let mut builder = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            let target = attempt.url();
            if attempt.previous().len() >= 5
                || target.scheme() != "https"
                || !target.username().is_empty()
                || target.password().is_some()
            {
                attempt.stop()
            } else {
                attempt.follow()
            }
        }));
    if let Some(proxy_url) = proxy_url {
        builder = builder.proxy(reqwest::Proxy::all(proxy_url).map_err(|_| BlocklistError)?);
    }
    let client = builder.build().map_err(|_| BlocklistError)?;
    let mut response = client.get(url).send().await.map_err(|_| BlocklistError)?;
    if !response.status().is_success()
        || response
            .content_length()
            .is_some_and(|length| length > MAX_BLOCKLIST_BYTES)
    {
        return Err(BlocklistError);
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| BlocklistError)? {
        if bytes.len().saturating_add(chunk.len()) > MAX_BLOCKLIST_BYTES as usize {
            return Err(BlocklistError);
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

async fn read_bounded(path: &Path) -> Result<Vec<u8>, BlocklistError> {
    let metadata = tokio::fs::symlink_metadata(path)
        .await
        .map_err(|_| BlocklistError)?;
    if !metadata.file_type().is_file()
        || metadata.file_type().is_symlink()
        || metadata.len() == 0
        || metadata.len() > MAX_BLOCKLIST_BYTES
    {
        return Err(BlocklistError);
    }
    tokio::fs::read(path).await.map_err(|_| BlocklistError)
}

fn validate(bytes: &[u8]) -> Result<usize, BlocklistError> {
    if bytes.is_empty() || bytes.len() > MAX_BLOCKLIST_BYTES as usize {
        return Err(BlocklistError);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| BlocklistError)?;
    let mut entries = 0_usize;
    for (index, line) in text.lines().enumerate() {
        if index >= MAX_BLOCKLIST_LINES || line.len() > MAX_LINE_BYTES {
            return Err(BlocklistError);
        }
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if parse_range(line).is_some() {
            entries += 1;
        }
    }
    (entries > 0).then_some(entries).ok_or(BlocklistError)
}

fn parse_range(line: &str) -> Option<()> {
    let ips = if line.matches(':').count() > 2 {
        line.split_once(':')?.1
    } else {
        line.rsplit_once(':')?.1
    };
    let (start, end) = ips.split_once('-')?;
    match (start.parse::<IpAddr>().ok()?, end.parse::<IpAddr>().ok()?) {
        (IpAddr::V4(start), IpAddr::V4(end)) if start <= end => Some(()),
        (IpAddr::V6(start), IpAddr::V6(end)) if start <= end => Some(()),
        _ => None,
    }
}

async fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), BlocklistError> {
    let parent = path.parent().ok_or(BlocklistError)?;
    tokio::fs::create_dir_all(parent)
        .await
        .map_err(|_| BlocklistError)?;
    let temporary = path.with_extension("txt.tmp");
    let backup = path.with_extension("txt.bak");
    tokio::fs::write(&temporary, bytes)
        .await
        .map_err(|_| BlocklistError)?;
    if backup.exists() {
        tokio::fs::remove_file(&backup)
            .await
            .map_err(|_| BlocklistError)?;
    }
    if path.exists() {
        tokio::fs::rename(path, &backup)
            .await
            .map_err(|_| BlocklistError)?;
    }
    if tokio::fs::rename(&temporary, path).await.is_err() {
        if backup.exists() {
            let _ = tokio::fs::rename(&backup, path).await;
        }
        return Err(BlocklistError);
    }
    if backup.exists() {
        tokio::fs::remove_file(backup)
            .await
            .map_err(|_| BlocklistError)?;
    }
    Ok(())
}

#[derive(Debug)]
struct BlocklistError;

#[cfg(test)]
mod tests {
    use super::{load_source, validate};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;
    use tokio::net::TcpListener;

    #[test]
    fn validates_bounded_ipv4_and_ipv6_ranges() {
        let list = b"# comment\nlocal:10.0.0.0-10.0.0.255\nv6:2001:db8::1-2001:db8::ff\n";
        assert_eq!(validate(list).unwrap(), 2);
        assert!(validate(b"not a blocklist").is_err());
    }

    #[tokio::test]
    async fn remote_blocklist_does_not_bypass_an_unavailable_proxy() {
        let direct = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let direct_port = direct.local_addr().unwrap().port();
        let proxy = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let proxy_port = proxy.local_addr().unwrap().port();
        let proxy_connections = Arc::new(AtomicUsize::new(0));
        let observed = proxy_connections.clone();
        let proxy_task = tokio::spawn(async move {
            if let Ok((socket, _)) = proxy.accept().await {
                observed.fetch_add(1, Ordering::SeqCst);
                drop(socket);
            }
        });

        let result = load_source(
            &format!("https://127.0.0.1:{direct_port}/blocklist.txt"),
            Some(&format!("socks5h://127.0.0.1:{proxy_port}")),
        )
        .await;
        assert!(result.is_err());
        proxy_task.await.unwrap();
        assert_eq!(proxy_connections.load(Ordering::SeqCst), 1);
        assert!(
            tokio::time::timeout(Duration::from_millis(150), direct.accept())
                .await
                .is_err(),
            "blocklist request bypassed the configured proxy"
        );
    }
}
