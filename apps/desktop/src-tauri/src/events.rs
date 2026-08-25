use bitquarry_engine::{DownloadFailure, EngineEvent, EngineHandle};
use serde::Serialize;
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager};

use crate::dto::AppSnapshotDto;
use crate::state::DesktopState;

pub const ENGINE_EVENT_NAME: &str = "bitquarry://engine-event";
pub const DESKTOP_EVENT_NAME: &str = "bitquarry://desktop-event";

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", content = "data", rename_all = "kebab-case")]
enum EngineDesktopEvent {
    Snapshot(Box<AppSnapshotDto>),
    Alert(AlertDto),
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", content = "data", rename_all = "kebab-case")]
enum DesktopIntegrationEvent {
    ActivationQueued(crate::activation::EnqueueSummary),
    DragState(DragStateDto),
    OpenAddTorrent,
    OpenSettings,
    UpdateAvailable(crate::updates::UpdateCheckResult),
    ProxyHealth(crate::proxy_health::ProxyHealthStatus),
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct DragStateDto {
    active: bool,
    item_count: usize,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct AlertDto {
    code: String,
    message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    details: Option<Value>,
}

pub fn forward(app: AppHandle, handle: EngineHandle) {
    let mut receiver = handle.subscribe();
    tauri::async_runtime::spawn(async move {
        loop {
            match receiver.recv().await {
                Ok(EngineEvent::Snapshot(snapshot)) => {
                    for message in app.state::<DesktopState>().notification_messages(&snapshot) {
                        crate::notifications::show(&app, message);
                    }
                    let event =
                        EngineDesktopEvent::Snapshot(Box::new(AppSnapshotDto::from_engine(
                            snapshot,
                            app.state::<DesktopState>().settings(),
                            app.state::<DesktopState>().network_status(),
                        )));
                    if app.emit(ENGINE_EVENT_NAME, event).is_err() {
                        break;
                    }
                }
                Ok(EngineEvent::DownloadFailed { id, failure }) => {
                    let alert = alert_for_failure(id.to_string(), failure);
                    let _ = app.emit(ENGINE_EVENT_NAME, EngineDesktopEvent::Alert(alert));
                }
                Ok(EngineEvent::EngineStopped) => break,
                Ok(_) => {}
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                    let snapshot = handle.latest_snapshot();
                    for message in app.state::<DesktopState>().notification_messages(&snapshot) {
                        crate::notifications::show(&app, message);
                    }
                    let event =
                        EngineDesktopEvent::Snapshot(Box::new(AppSnapshotDto::from_engine(
                            snapshot,
                            app.state::<DesktopState>().settings(),
                            app.state::<DesktopState>().network_status(),
                        )));
                    let _ = app.emit(ENGINE_EVENT_NAME, event);
                }
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    });
}

pub fn emit_activation_summary(app: &AppHandle, summary: crate::activation::EnqueueSummary) {
    if summary.accepted == 0 && summary.rejected == 0 {
        return;
    }
    let _ = app.emit(
        DESKTOP_EVENT_NAME,
        DesktopIntegrationEvent::ActivationQueued(summary),
    );
}

pub fn emit_drag_state(app: &AppHandle, active: bool, item_count: usize) {
    let _ = app.emit(
        DESKTOP_EVENT_NAME,
        DesktopIntegrationEvent::DragState(DragStateDto { active, item_count }),
    );
}

pub fn emit_open_add_torrent(app: &AppHandle) {
    let _ = app.emit(DESKTOP_EVENT_NAME, DesktopIntegrationEvent::OpenAddTorrent);
}

pub fn emit_open_settings(app: &AppHandle) {
    let _ = app.emit(DESKTOP_EVENT_NAME, DesktopIntegrationEvent::OpenSettings);
}

pub fn emit_update_available(app: &AppHandle, result: crate::updates::UpdateCheckResult) {
    let _ = app.emit(
        DESKTOP_EVENT_NAME,
        DesktopIntegrationEvent::UpdateAvailable(result),
    );
}

pub fn emit_proxy_health(app: &AppHandle, status: crate::proxy_health::ProxyHealthStatus) {
    let _ = app.emit(
        DESKTOP_EVENT_NAME,
        DesktopIntegrationEvent::ProxyHealth(status),
    );
}

fn alert_for_failure(torrent_id: String, failure: DownloadFailure) -> AlertDto {
    let code = failure.code().to_owned();
    let message = failure.message();
    let details = match failure {
        DownloadFailure::DestinationConflict { conflict } => Some(json!({
            "torrentId": torrent_id,
            "count": conflict.count,
            "paths": conflict.paths,
        })),
        DownloadFailure::MetadataTimeout { timeout_seconds } => Some(json!({
            "torrentId": torrent_id,
            "timeoutSeconds": timeout_seconds,
        })),
        DownloadFailure::Backend { .. } => Some(json!({ "torrentId": torrent_id })),
    };
    AlertDto {
        code,
        message,
        details,
    }
}
