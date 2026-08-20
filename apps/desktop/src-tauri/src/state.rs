use std::sync::atomic::{AtomicBool, Ordering};

use bitquarry_engine::{DownloadId, Engine, EngineHandle};
use tauri::{AppHandle, Manager};
use tokio::sync::Mutex;

use crate::dto::{SettingsDto, TorrentSummaryDto};
use crate::instance::StateLock;
pub struct DesktopState {
    pub handle: EngineHandle,
    pub settings: SettingsDto,
    engine: Mutex<Option<Engine>>,
    shutdown_started: AtomicBool,
    _state_lock: StateLock,
}

impl DesktopState {
    pub fn new(engine: Engine, settings: SettingsDto, state_lock: StateLock) -> Self {
        let handle = engine.handle();
        Self {
            handle,
            settings,
            engine: Mutex::new(Some(engine)),
            shutdown_started: AtomicBool::new(false),
            _state_lock: state_lock,
        }
    }

    pub fn torrent(&self, id: &DownloadId) -> Option<TorrentSummaryDto> {
        self.handle
            .latest_snapshot()
            .get(id)
            .cloned()
            .map(TorrentSummaryDto::from)
    }

    pub async fn shutdown(&self) -> Result<(), bitquarry_engine::EngineError> {
        let mut guard = self.engine.lock().await;
        let Some(mut engine) = guard.take() else {
            return Ok(());
        };
        drop(guard);
        engine.shutdown().await
    }

    pub fn request_app_shutdown(app: AppHandle) {
        {
            let state = app.state::<Self>();
            if state
                .shutdown_started
                .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                .is_err()
            {
                return;
            }
        }
        tauri::async_runtime::spawn(async move {
            let result = app.state::<Self>().shutdown().await;
            let exit_code = if result.is_ok() { 0 } else { 1 };
            match &result {
                Ok(()) => tracing::info!("download engine stopped"),
                Err(error) => tracing::error!(
                    error = %crate::privacy::redact_for_log(&error.to_string()),
                    "download engine shutdown failed"
                ),
            }
            app.exit(exit_code);
        });
    }
}
