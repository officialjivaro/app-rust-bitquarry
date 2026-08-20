use bitquarry_engine::{DownloadFailure, EngineEvent, EngineHandle};
use serde::Serialize;
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager};

use crate::dto::AppSnapshotDto;
use crate::state::DesktopState;

pub const ENGINE_EVENT_NAME: &str = "bitquarry://engine-event";

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", content = "data", rename_all = "kebab-case")]
enum DesktopEvent {
    Snapshot(AppSnapshotDto),
    Alert(AlertDto),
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
                    let event = DesktopEvent::Snapshot(AppSnapshotDto::from_engine(
                        snapshot,
                        app.state::<DesktopState>().settings(),
                    ));
                    if app.emit(ENGINE_EVENT_NAME, event).is_err() {
                        break;
                    }
                }
                Ok(EngineEvent::DownloadFailed { id, failure }) => {
                    let alert = alert_for_failure(id.to_string(), failure);
                    let _ = app.emit(ENGINE_EVENT_NAME, DesktopEvent::Alert(alert));
                }
                Ok(EngineEvent::EngineStopped) => break,
                Ok(_) => {}
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                    let event = DesktopEvent::Snapshot(AppSnapshotDto::from_engine(
                        handle.latest_snapshot(),
                        app.state::<DesktopState>().settings(),
                    ));
                    let _ = app.emit(ENGINE_EVENT_NAME, event);
                }
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    });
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
