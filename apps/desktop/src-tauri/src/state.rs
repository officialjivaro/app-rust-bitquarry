use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex as SyncMutex, RwLock};
use std::time::Duration;

use bitquarry_engine::{AddPreview, DownloadId, Engine, EngineHandle};
use tauri::{AppHandle, Manager};
use tokio::sync::Mutex;

use crate::activation::{Activation, ActivationQueue, EnqueueSummary};
use crate::dto::TorrentSummaryDto;
use crate::instance::StateLock;
use crate::lifecycle::{Lifecycle, LifecycleAction, LifecycleEvent, WindowState};
use crate::metainfo::ManagedMetainfoStore;
use crate::notifications::{NotificationController, NotificationMessage};
use crate::paths::AppPaths;
use crate::settings::AppSettings;
use crate::updates::{
    DownloadedUpdateResult, UpdateCheckResult, UpdateController, UpdateServiceError,
};
pub struct DesktopState {
    pub handle: EngineHandle,
    pub paths: AppPaths,
    settings: RwLock<AppSettings>,
    lifecycle: SyncMutex<Lifecycle>,
    notifications: SyncMutex<NotificationController>,
    updates: UpdateController,
    activations: SyncMutex<ActivationQueue>,
    metainfo: ManagedMetainfoStore,
    pending_adds: Mutex<HashMap<String, PendingAdd>>,
    preview_sequence: std::sync::atomic::AtomicU64,
    engine: Mutex<Option<Engine>>,
    shutdown_started: AtomicBool,
    _state_lock: StateLock,
}

const MAX_PENDING_ADDS: usize = 8;
const PENDING_ADD_LIFETIME: Duration = Duration::from_secs(10 * 60);
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(5);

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
        initial_window_state: WindowState,
    ) -> Self {
        let handle = engine.handle();
        let close_behavior = settings.desktop.close_behavior;
        Self {
            handle,
            metainfo: ManagedMetainfoStore::new(paths.metainfo_dir.clone()),
            paths,
            settings: RwLock::new(settings),
            lifecycle: SyncMutex::new(Lifecycle::new(initial_window_state, close_behavior)),
            notifications: SyncMutex::new(NotificationController::default()),
            updates: UpdateController::default(),
            activations: SyncMutex::new(ActivationQueue::default()),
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
        self.lifecycle
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .set_close_behavior(settings.desktop.close_behavior);
        *self
            .settings
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = settings;
    }

    pub fn transition_lifecycle(&self, event: LifecycleEvent) -> Option<LifecycleAction> {
        self.lifecycle
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .transition(event)
    }

    pub fn notification_messages(
        &self,
        snapshot: &bitquarry_engine::EngineSnapshot,
    ) -> Vec<NotificationMessage> {
        let settings = self.settings().notifications;
        self.notifications
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .observe(snapshot, settings)
    }

    pub fn close_to_tray_notification(&self) -> Option<NotificationMessage> {
        let settings = self.settings().notifications;
        self.notifications
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .close_to_tray_hint(settings)
    }

    pub async fn check_updates(
        &self,
        app: &AppHandle,
        manual: bool,
    ) -> Result<UpdateCheckResult, UpdateServiceError> {
        self.updates
            .check(app, &self.paths.update_state_file, manual)
            .await
    }

    pub async fn download_update(
        &self,
        expected_version: &str,
    ) -> Result<DownloadedUpdateResult, UpdateServiceError> {
        self.updates.download(expected_version).await
    }

    pub async fn take_downloaded_update(
        &self,
        expected_version: &str,
    ) -> Result<(tauri_plugin_updater::Update, Vec<u8>), UpdateServiceError> {
        self.updates.take_downloaded(expected_version).await
    }

    pub fn enqueue_activation_arguments(&self, arguments: &[String], cwd: &Path) -> EnqueueSummary {
        self.activations
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .enqueue_arguments(arguments, cwd)
    }

    pub fn enqueue_activation_paths<I>(&self, paths: I) -> EnqueueSummary
    where
        I: IntoIterator<Item = std::path::PathBuf>,
    {
        self.activations
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .enqueue_paths(paths)
    }

    pub fn take_activation(&self) -> Option<Activation> {
        self.activations
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .pop()
    }

    pub fn pending_activation_count(&self) -> usize {
        self.activations
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .len()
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
        let action = app
            .state::<Self>()
            .transition_lifecycle(LifecycleEvent::ExplicitQuit);
        if action != Some(LifecycleAction::BeginShutdown) {
            return;
        }
        Self::begin_app_shutdown(app);
    }

    pub fn begin_app_shutdown(app: AppHandle) {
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
            let result =
                tokio::time::timeout(SHUTDOWN_TIMEOUT, app.state::<Self>().shutdown()).await;
            let exit_code = if matches!(result, Ok(Ok(()))) { 0 } else { 1 };
            match &result {
                Ok(Ok(())) => tracing::info!("download engine stopped"),
                Ok(Err(error)) => tracing::error!(
                    error = %crate::privacy::redact_for_log(&error.to_string()),
                    "download engine shutdown failed"
                ),
                Err(_) => tracing::error!("download engine shutdown timed out"),
            }
            let _ = app
                .state::<Self>()
                .transition_lifecycle(LifecycleEvent::ShutdownFinished);
            app.exit(exit_code);
        });
    }

    pub fn shutdown_has_started(&self) -> bool {
        self.shutdown_started.load(Ordering::Acquire)
    }
}
