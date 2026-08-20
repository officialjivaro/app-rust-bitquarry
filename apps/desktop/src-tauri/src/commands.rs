use std::path::Path;
use std::str::FromStr;

use bitquarry_engine::{AddRequest, CollisionPolicy, DownloadId, RemoveOptions};
use tauri::{AppHandle, State};

use crate::dto::{AppSnapshotDto, TorrentFilePageDto, TorrentSummaryDto};
use crate::error::CommandError;
use crate::state::DesktopState;

const MAX_TORRENT_BYTES: u64 = 16 * 1024 * 1024;
const MAX_FILE_PAGE_SIZE: usize = 100;

#[tauri::command]
pub async fn get_app_snapshot(
    state: State<'_, DesktopState>,
) -> Result<AppSnapshotDto, CommandError> {
    Ok(AppSnapshotDto::from_engine(
        state.handle.snapshot().await?,
        state.settings.clone(),
    ))
}

#[tauri::command]
pub async fn add_torrent_file(
    path: String,
    destination: String,
    state: State<'_, DesktopState>,
) -> Result<TorrentSummaryDto, CommandError> {
    let bytes = read_torrent_file(Path::new(&path)).await?;
    let request = AddRequest::from_torrent_bytes(bytes).with_download_dir(destination);
    let id = state.handle.add(request).await?;
    torrent_after_command(&state, &id)
}

#[tauri::command]
pub async fn add_magnet(
    magnet_uri: String,
    destination: String,
    state: State<'_, DesktopState>,
) -> Result<TorrentSummaryDto, CommandError> {
    let request = AddRequest::from_magnet(magnet_uri).with_download_dir(destination);
    let id = state.handle.add(request).await?;
    torrent_after_command(&state, &id)
}

#[tauri::command]
pub async fn pause_torrent(
    torrent_id: String,
    state: State<'_, DesktopState>,
) -> Result<TorrentSummaryDto, CommandError> {
    let id = parse_download_id(&torrent_id)?;
    state.handle.pause(id.clone()).await?;
    torrent_after_command(&state, &id)
}

#[tauri::command]
pub async fn resume_torrent(
    torrent_id: String,
    state: State<'_, DesktopState>,
) -> Result<TorrentSummaryDto, CommandError> {
    let id = parse_download_id(&torrent_id)?;
    state.handle.resume(id.clone()).await?;
    torrent_after_command(&state, &id)
}

#[tauri::command]
pub async fn cancel_torrent(
    torrent_id: String,
    state: State<'_, DesktopState>,
) -> Result<(), CommandError> {
    state.handle.cancel(parse_download_id(&torrent_id)?).await?;
    Ok(())
}

#[tauri::command]
pub async fn retry_torrent(
    torrent_id: String,
    reuse_existing: bool,
    state: State<'_, DesktopState>,
) -> Result<TorrentSummaryDto, CommandError> {
    let id = parse_download_id(&torrent_id)?;
    let policy = if reuse_existing {
        CollisionPolicy::ReuseAndVerify
    } else {
        CollisionPolicy::Reject
    };
    state
        .handle
        .retry_with_collision_policy(id.clone(), policy)
        .await?;
    torrent_after_command(&state, &id)
}

#[tauri::command]
pub async fn remove_torrent(
    torrent_id: String,
    state: State<'_, DesktopState>,
) -> Result<(), CommandError> {
    state
        .handle
        .remove(
            parse_download_id(&torrent_id)?,
            RemoveOptions { delete_data: false },
        )
        .await?;
    Ok(())
}

#[tauri::command]
pub async fn get_torrent_files(
    torrent_id: String,
    offset: usize,
    limit: usize,
    state: State<'_, DesktopState>,
) -> Result<TorrentFilePageDto, CommandError> {
    if limit == 0 || limit > MAX_FILE_PAGE_SIZE {
        return Err(CommandError::new(
            "invalid_request",
            format!("file page limit must be between 1 and {MAX_FILE_PAGE_SIZE}"),
        ));
    }
    let page = state
        .handle
        .file_page(parse_download_id(&torrent_id)?, offset, limit)
        .await?;
    Ok(TorrentFilePageDto::from_engine(page, limit))
}

#[tauri::command]
pub async fn shutdown(app: AppHandle, state: State<'_, DesktopState>) -> Result<(), CommandError> {
    state.shutdown().await?;
    app.exit(0);
    Ok(())
}

fn torrent_after_command(
    state: &DesktopState,
    id: &DownloadId,
) -> Result<TorrentSummaryDto, CommandError> {
    state.torrent(id).ok_or_else(|| {
        CommandError::new(
            "download_not_found",
            format!("Download {id} was not found after the operation completed."),
        )
    })
}

fn parse_download_id(value: &str) -> Result<DownloadId, CommandError> {
    DownloadId::from_str(value).map_err(|message| CommandError::new("invalid_request", message))
}

async fn read_torrent_file(path: &Path) -> Result<Vec<u8>, CommandError> {
    if !path.is_absolute() {
        return Err(CommandError::new(
            "invalid_request",
            "torrent file path must be absolute",
        ));
    }
    if !path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("torrent"))
    {
        return Err(CommandError::new(
            "invalid_request",
            "the selected file must use the .torrent extension",
        ));
    }
    let metadata = tokio::fs::symlink_metadata(path).await?;
    if !metadata.file_type().is_file() || metadata.file_type().is_symlink() {
        return Err(CommandError::new(
            "invalid_request",
            "the selected torrent must be a regular file",
        ));
    }
    if metadata.len() > MAX_TORRENT_BYTES {
        return Err(CommandError::new(
            "invalid_request",
            format!("torrent metadata cannot exceed {MAX_TORRENT_BYTES} bytes"),
        ));
    }
    let canonical = dunce::canonicalize(path).map_err(CommandError::from)?;
    let bytes = tokio::fs::read(canonical).await?;
    if bytes.is_empty() {
        return Err(CommandError::new(
            "invalid_request",
            "the selected torrent file is empty",
        ));
    }
    Ok(bytes)
}
