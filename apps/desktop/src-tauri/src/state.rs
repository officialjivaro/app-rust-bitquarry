use std::collections::HashMap;
use std::sync::RwLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use bitquarry_engine::{AddPreview, DownloadId, Engine, EngineHandle};
use tauri::{AppHandle, Manager};
use tokio::sync::Mutex;

use crate::dto::TorrentSummaryDto;
use crate::instance::StateLock;
use crate::metainfo::ManagedMetainfoStore;
use crate::paths::AppPaths;
use crate::settings::AppSettings;
pub struct DesktopState {
    pub handle: EngineHandle,
    pub paths: AppPaths,
    settings: RwLock<AppSettings>,
    metainfo: ManagedMetainfoStore,
    pending_adds: Mutex<HashMap<String, PendingAdd>>,
    preview_sequence: std::sync::atomic::AtomicU64,
    engine: Mutex<Option<Engine>>,
    shutdown_started: AtomicBool,
    _state_lock: StateLock,
}

const MAX_PENDING_ADDS: usize = 8;
const PENDING_ADD_LIFETIME: Duration = Duration::from_secs(10 * 60);

struct PendingAdd {
    preview: AddPreview,
    created_at: tokio::time::Instant,
}

impl DesktopState {
    pub fn new(
        engine: Engine,
        settings: AppSettings,
        paths: AppPaths,
        state_lock: StateLock,
    ) -> Self {
        let handle = engine.handle();
        Self {
            handle,
            metainfo: ManagedMetainfoStore::new(paths.metainfo_dir.clone()),
            paths,
            settings: RwLock::new(settings),
            pending_adds: Mutex::new(HashMap::new()),
            preview_sequence: std::sync::atomic::AtomicU64::new(1),
            engine: Mutex::new(Some(engine)),
            shutdown_started: AtomicBool::new(false),
            _state_lock: state_lock,
        }
    }

    pub async fn remember_preview(&self, preview: AddPreview) -> String {
        let sequence = self.preview_sequence.fetch_add(1, Ordering::Relaxed);
        let token = format!("{}-{sequence:016x}", preview.info_hash);
        let now = tokio::time::Instant::now();
        let mut pending = self.pending_adds.lock().await;
        pending.retain(|_, item| now.duration_since(item.created_at) < PENDING_ADD_LIFETIME);
        if pending.len() >= MAX_PENDING_ADDS
            && let Some(oldest) = pending
                .iter()
                .min_by_key(|(_, item)| item.created_at)
                .map(|(token, _)| token.clone())
        {
            pending.remove(&oldest);
        }
        pending.insert(
            token.clone(),
            PendingAdd {
                preview,
                created_at: now,
            },
        );
        token
    }

    pub async fn take_preview(&self, token: &str) -> Option<AddPreview> {
        let item = self.pending_adds.lock().await.remove(token)?;
        (item.created_at.elapsed() < PENDING_ADD_LIFETIME).then_some(item.preview)
    }

    pub async fn preview_file_page(
        &self,
        token: &str,
        offset: usize,
        limit: usize,
    ) -> Option<(usize, Vec<bitquarry_engine::DownloadFile>)> {
        let pending = self.pending_adds.lock().await;
        let item = pending.get(token)?;
        if item.created_at.elapsed() >= PENDING_ADD_LIFETIME {
            return None;
        }
        let total = item.preview.files.len();
        let offset = offset.min(total);
        let end = offset.saturating_add(limit).min(total);
        Some((total, item.preview.files[offset..end].to_vec()))
    }

    pub fn save_managed_metainfo(&self, preview: &AddPreview) -> std::io::Result<()> {
        self.metainfo.write(preview).map(|_| ())
    }

    pub fn delete_managed_metainfo(&self, id: &DownloadId) -> std::io::Result<bool> {
        self.metainfo.delete(id)
    }

    pub fn settings(&self) -> AppSettings {
        self.settings
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    pub fn replace_settings(&self, settings: AppSettings) {
        *self
            .settings
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = settings;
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
