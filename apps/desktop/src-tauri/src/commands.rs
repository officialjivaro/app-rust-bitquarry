use std::path::Path;
use std::str::FromStr;

use bitquarry_engine::{
    AddPreview, AddRequest, CollisionPolicy, DownloadId, DownloadSource, RemoveOptions,
    SeedingPolicy, TorrentRateLimits,
};
use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::dto::{
    ActivationPreviewDto, AddPreviewDto, AppSnapshotDto, FileSelectionDto, PreviewFilePageDto,
    TorrentFileDto, TorrentFilePageDto, TorrentSummaryDto,
};
use crate::error::CommandError;
use crate::external_links::ExternalAction;
use crate::settings::AppSettings;
use crate::state::DesktopState;

const MAX_TORRENT_BYTES: u64 = 16 * 1024 * 1024;
const MAX_FILE_PAGE_SIZE: usize = 100;

#[tauri::command]
pub fn desktop_ready(app: AppHandle, state: State<'_, DesktopState>) -> usize {
    let pending = state.pending_activation_count();
    if state.settings().updates.automatic_checks {
        tauri::async_runtime::spawn(async move {
            let result = app.state::<DesktopState>().check_updates(&app, false).await;
            match result {
                Ok(result) if result.status == crate::updates::UpdateCheckStatus::Available => {
                    crate::events::emit_update_available(&app, result);
                }
                Ok(_) => {}
                Err(error) => tracing::debug!(
                    error = %crate::privacy::redact_for_log(&error.to_string()),
                    "automatic update check was unavailable"
                ),
            }
        });
    }
    pending
}

#[tauri::command]
pub async fn take_activation_preview(
    state: State<'_, DesktopState>,
) -> Result<ActivationPreviewDto, CommandError> {
    let Some(activation) = state.take_activation() else {
        return Ok(ActivationPreviewDto {
            preview: None,
            pending: 0,
        });
    };
    let source = match activation {
        crate::activation::Activation::TorrentFile(path) => {
            DownloadSource::TorrentBytes(read_torrent_file(&path).await?)
        }
        crate::activation::Activation::Magnet(uri) => DownloadSource::Magnet(uri),
    };
    let preview = remember_inspection(&state, source).await?;
    Ok(ActivationPreviewDto {
        preview: Some(preview),
        pending: state.pending_activation_count(),
    })
}

#[tauri::command]
pub async fn get_app_snapshot(
    state: State<'_, DesktopState>,
) -> Result<AppSnapshotDto, CommandError> {
    Ok(AppSnapshotDto::from_engine(
        state.handle.snapshot().await?,
        state.settings(),
        state.network_status(),
    ))
}

#[tauri::command]
pub async fn update_settings(
    settings: AppSettings,
    app: AppHandle,
    state: State<'_, DesktopState>,
) -> Result<AppSettings, CommandError> {
    settings.validate()?;
    let previous = state.settings();
    let network_changed = previous.network != settings.network;
    let autostart_changed =
        previous.desktop.start_with_windows != settings.desktop.start_with_windows;
    if autostart_changed {
        crate::autostart::set_enabled(&app, settings.desktop.start_with_windows).map_err(
            |error| {
                tracing::error!(
                    error = %crate::privacy::redact_for_log(&error),
                    "BitQuarry autostart setting could not be applied"
                );
                CommandError::new(
                    "desktop_integration_failed",
                    "Start with Windows could not be changed.",
                )
            },
        )?;
    }
    if let Err(error) = crate::settings::save(&state.paths.settings_file, &settings) {
        if autostart_changed {
            let _ = crate::autostart::set_enabled(&app, previous.desktop.start_with_windows);
        }
        return Err(error.into());
    }
    state.replace_settings(settings.clone());
    if let Err(error) = state
        .handle
        .configure(settings.engine_runtime_settings())
        .await
    {
        let _ = crate::settings::save(&state.paths.settings_file, &previous);
        state.replace_settings(previous.clone());
        if autostart_changed {
            let _ = crate::autostart::set_enabled(&app, previous.desktop.start_with_windows);
        }
        let _ = state
            .handle
            .configure(previous.engine_runtime_settings())
            .await;
        return Err(error.into());
    }
    if network_changed {
        state.mark_network_restart_required();
    }
    Ok(settings)
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyCredentialResult {
    pub saved: bool,
    pub cancelled: bool,
    pub restart_required: bool,
}

#[tauri::command]
pub fn manage_proxy_password(
    state: State<'_, DesktopState>,
) -> Result<ProxyCredentialResult, CommandError> {
    let username = state.settings().network.proxy.username;
    let result = crate::credentials::prompt_proxy_password(&username).map_err(|error| {
        tracing::warn!(
            error = %crate::privacy::redact_for_log(&error.to_string()),
            "Windows Credential Manager prompt failed"
        );
        CommandError::new(
            "credential_store_failed",
            "The proxy password could not be saved in Windows Credential Manager.",
        )
    })?;
    let cancelled = result == crate::credentials::PromptResult::Cancelled;
    if !cancelled {
        let saved = result == crate::credentials::PromptResult::Saved;
        state.set_proxy_password_saved(saved);
        state.mark_network_restart_required();
    }
    Ok(ProxyCredentialResult {
        saved: state.proxy_password_saved(),
        cancelled,
        restart_required: state.network_restart_required(),
    })
}

#[tauri::command]
pub fn clear_proxy_password(
    state: State<'_, DesktopState>,
) -> Result<ProxyCredentialResult, CommandError> {
    crate::credentials::delete_proxy_password().map_err(|error| {
        tracing::warn!(
            error = %crate::privacy::redact_for_log(&error.to_string()),
            "Windows Credential Manager delete failed"
        );
        CommandError::new(
            "credential_store_failed",
            "The saved proxy password could not be removed.",
        )
    })?;
    state.set_proxy_password_saved(false);
    state.mark_network_restart_required();
    Ok(ProxyCredentialResult {
        saved: false,
        cancelled: false,
        restart_required: true,
    })
}

#[tauri::command]
pub async fn move_torrent(
    torrent_id: String,
    direction: bitquarry_engine::QueueMove,
    state: State<'_, DesktopState>,
) -> Result<(), CommandError> {
    state
        .handle
        .move_in_queue(parse_download_id(&torrent_id)?, direction)
        .await?;
    Ok(())
}

#[tauri::command]
pub async fn add_torrent_file(
    path: String,
    destination: String,
    state: State<'_, DesktopState>,
) -> Result<TorrentSummaryDto, CommandError> {
    let bytes = read_torrent_file(Path::new(&path)).await?;
    let preview = state
        .handle
        .inspect(DownloadSource::TorrentBytes(bytes))
        .await?;
    add_inspected(
        &state,
        preview,
        destination,
        None,
        false,
        TorrentRateLimits::default(),
        None,
    )
    .await
}

#[tauri::command]
pub async fn add_magnet(
    magnet_uri: String,
    destination: String,
    state: State<'_, DesktopState>,
) -> Result<TorrentSummaryDto, CommandError> {
    let preview = state
        .handle
        .inspect(DownloadSource::Magnet(magnet_uri))
        .await?;
    add_inspected(
        &state,
        preview,
        destination,
        None,
        false,
        TorrentRateLimits::default(),
        None,
    )
    .await
}

#[tauri::command]
pub async fn inspect_torrent_file(
    path: String,
    state: State<'_, DesktopState>,
) -> Result<AddPreviewDto, CommandError> {
    let bytes = read_torrent_file(Path::new(&path)).await?;
    remember_inspection(&state, DownloadSource::TorrentBytes(bytes)).await
}

#[tauri::command]
pub async fn inspect_magnet(
    magnet_uri: String,
    state: State<'_, DesktopState>,
) -> Result<AddPreviewDto, CommandError> {
    remember_inspection(&state, DownloadSource::Magnet(magnet_uri)).await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn add_preview(
    token: String,
    destination: String,
    selection: FileSelectionDto,
    start_paused: bool,
    download_limit_kbps: Option<u32>,
    upload_limit_kbps: Option<u32>,
    seeding_policy: Option<SeedingPolicy>,
    state: State<'_, DesktopState>,
) -> Result<TorrentSummaryDto, CommandError> {
    if token.len() > 80 {
        return Err(CommandError::new(
            "invalid_request",
            "the add preview token is invalid",
        ));
    }
    let preview = state.take_preview(&token).await.ok_or_else(|| {
        CommandError::new(
            "preview_expired",
            "The add preview expired. Inspect the torrent again.",
        )
    })?;
    let selected_files = selection
        .selected_indices(&preview)
        .map_err(|message| CommandError::new("invalid_request", message))?;
    add_inspected(
        &state,
        preview,
        destination,
        Some(selected_files),
        start_paused,
        TorrentRateLimits {
            download_limit_kbps,
            upload_limit_kbps,
        },
        seeding_policy,
    )
    .await
}

#[tauri::command]
pub async fn get_preview_files(
    token: String,
    offset: usize,
    limit: usize,
    state: State<'_, DesktopState>,
) -> Result<PreviewFilePageDto, CommandError> {
    if limit == 0 || limit > MAX_FILE_PAGE_SIZE {
        return Err(CommandError::new(
            "invalid_request",
            format!("preview file page limit must be between 1 and {MAX_FILE_PAGE_SIZE}"),
        ));
    }
    let (total, files) = state
        .preview_file_page(&token, offset, limit)
        .await
        .ok_or_else(|| {
            CommandError::new(
                "preview_expired",
                "The add preview expired. Inspect the torrent again.",
            )
        })?;
    Ok(PreviewFilePageDto {
        token,
        offset: offset.min(total),
        limit,
        total,
        files: files.into_iter().map(TorrentFileDto::from).collect(),
    })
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
    delete_data: bool,
    delete_metainfo: bool,
    state: State<'_, DesktopState>,
) -> Result<(), CommandError> {
    let id = parse_download_id(&torrent_id)?;
    state
        .handle
        .remove(id.clone(), RemoveOptions { delete_data })
        .await?;
    if delete_metainfo {
        state.delete_managed_metainfo(&id)?;
    }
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
pub async fn shutdown(app: AppHandle) -> Result<(), CommandError> {
    DesktopState::request_app_shutdown(app);
    Ok(())
}

#[tauri::command]
pub fn open_external_action(action: ExternalAction, app: AppHandle) -> Result<(), CommandError> {
    crate::external_links::open(&app, action).map_err(|error| {
        tracing::warn!(
            error = %crate::privacy::redact_for_log(&error),
            "approved external page could not be opened"
        );
        CommandError::new(
            "external_link_failed",
            "The page could not be opened in your system browser.",
        )
    })
}

#[tauri::command]
pub async fn check_for_updates(
    app: AppHandle,
    state: State<'_, DesktopState>,
) -> Result<crate::updates::UpdateCheckResult, CommandError> {
    state
        .check_updates(&app, true)
        .await
        .map_err(|error| update_command_error("check", error))
}

#[tauri::command]
pub async fn download_update(
    version: String,
    state: State<'_, DesktopState>,
) -> Result<crate::updates::DownloadedUpdateResult, CommandError> {
    validate_update_version(&version)?;
    state
        .download_update(&version)
        .await
        .map_err(|error| update_command_error("download", error))
}

#[tauri::command]
pub async fn apply_update(
    version: String,
    state: State<'_, DesktopState>,
) -> Result<(), CommandError> {
    validate_update_version(&version)?;
    let (update, bytes) = state
        .take_downloaded_update(&version)
        .await
        .map_err(|error| update_command_error("install", error))?;
    tokio::time::timeout(std::time::Duration::from_secs(5), state.shutdown())
        .await
        .map_err(|_| {
            CommandError::new(
                "update_shutdown_failed",
                "BitQuarry could not stop safely for the update. Try again after pausing active transfers.",
            )
        })??;
    update
        .install(bytes)
        .map_err(|error| update_command_error("install", error))?;
    Ok(())
}

fn validate_update_version(version: &str) -> Result<(), CommandError> {
    if version.len() > 64
        || version.is_empty()
        || !version
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'+'))
    {
        return Err(CommandError::new(
            "invalid_request",
            "The update version is invalid.",
        ));
    }
    Ok(())
}

fn update_command_error(action: &'static str, error: impl std::fmt::Display) -> CommandError {
    tracing::warn!(
        action,
        error = %crate::privacy::redact_for_log(&error.to_string()),
        "update operation failed"
    );
    CommandError::new(
        "update_failed",
        match action {
            "check" => {
                "BitQuarry could not check for updates. Check your connection and try again."
            }
            "download" => "The signed update could not be downloaded or verified.",
            _ => "The update could not be installed. Restart BitQuarry and try again.",
        },
    )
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

async fn remember_inspection(
    state: &DesktopState,
    source: DownloadSource,
) -> Result<AddPreviewDto, CommandError> {
    let preview = state.handle.inspect(source).await?;
    let token = state.remember_preview(preview.clone()).await;
    Ok(AddPreviewDto::from_engine(token, preview))
}

#[allow(clippy::too_many_arguments)]
async fn add_inspected(
    state: &DesktopState,
    preview: AddPreview,
    destination: String,
    selected_files: Option<Vec<usize>>,
    start_paused: bool,
    rate_limits: TorrentRateLimits,
    seeding_policy: Option<SeedingPolicy>,
) -> Result<TorrentSummaryDto, CommandError> {
    state.save_managed_metainfo(&preview)?;
    let mut request = AddRequest::from_torrent_bytes(preview.metainfo_bytes.clone())
        .with_download_dir(destination)
        .with_source_kind(preview.source_kind)
        .with_rate_limits(rate_limits);
    if let Some(policy) = seeding_policy {
        request = request.with_seeding_policy(policy);
    }
    request.start_paused = start_paused;
    if let Some(files) = selected_files {
        request = request.select_files(files);
    } else {
        request = request.select_files(
            preview
                .files
                .iter()
                .filter(|file| file.selected)
                .map(|file| file.index)
                .collect(),
        );
    }
    let id = state.handle.add(request).await?;
    torrent_after_command(state, &id)
}
