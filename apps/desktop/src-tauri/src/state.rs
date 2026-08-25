use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex as SyncMutex, RwLock};
use std::time::Duration;

use bitquarry_engine::{AddPreview, DownloadId, Engine, EngineHandle};
use tauri::{AppHandle, Manager};
use tokio::sync::Mutex;

use crate::activation::{Activation, ActivationQueue, EnqueueSummary};
use crate::blocklist::BlocklistStatus;
use crate::dto::{NetworkStatusDto, TorrentSummaryDto};
use crate::instance::StateLock;
use crate::lifecycle::{Lifecycle, LifecycleAction, LifecycleEvent, WindowState};
use crate::metainfo::ManagedMetainfoStore;
use crate::notifications::{NotificationController, NotificationMessage};
use crate::paths::AppPaths;
use crate::port_mapping::{PortMappingController, PortMappingStatus};
use crate::proxy_health::{ProxyHealthController, ProxyHealthStatus};
use crate::settings::{AppSettings, NetworkSettings};
use crate::updates::{
    DownloadedUpdateResult, UpdateCheckResult, UpdateController, UpdateServiceError,
};
pub struct DesktopState {
    pub handle: EngineHandle,
    pub paths: AppPaths,
    settings: RwLock<AppSettings>,
    applied_network: NetworkSettings,
    network_restart_required: AtomicBool,
    proxy_password_saved: AtomicBool,
    proxy_health_status: std::sync::Arc<RwLock<ProxyHealthStatus>>,
    blocklist_status: BlocklistStatus,
    port_mapping_status: std::sync::Arc<RwLock<PortMappingStatus>>,
    lifecycle: SyncMutex<Lifecycle>,
    notifications: SyncMutex<NotificationController>,
    updates: UpdateController,
    activations: SyncMutex<ActivationQueue>,
    metainfo: ManagedMetainfoStore,
    pending_adds: Mutex<HashMap<String, PendingAdd>>,
    preview_sequence: std::sync::atomic::AtomicU64,
    engine: Mutex<Option<Engine>>,
    port_mapping: Mutex<Option<PortMappingController>>,
    proxy_health: Mutex<Option<ProxyHealthController>>,
    shutdown_started: AtomicBool,
    _state_lock: StateLock,
}

pub struct DesktopNetworkRuntime {
    pub applied: NetworkSettings,
    pub proxy_password_saved: bool,
    pub proxy_health: ProxyHealthController,
    pub proxy_health_status: std::sync::Arc<RwLock<ProxyHealthStatus>>,
    pub blocklist_status: BlocklistStatus,
    pub port_mapping: PortMappingController,
    pub port_mapping_status: std::sync::Arc<RwLock<PortMappingStatus>>,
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
        network: DesktopNetworkRuntime,
    ) -> Self {
        let handle = engine.handle();
        let close_behavior = settings.desktop.close_behavior;
        Self {
            handle,
            metainfo: ManagedMetainfoStore::new(paths.metainfo_dir.clone()),
            paths,
            settings: RwLock::new(settings),
            applied_network: network.applied,
            network_restart_required: AtomicBool::new(false),
            proxy_password_saved: AtomicBool::new(network.proxy_password_saved),
            proxy_health_status: network.proxy_health_status,
            blocklist_status: network.blocklist_status,
            port_mapping_status: network.port_mapping_status,
            lifecycle: SyncMutex::new(Lifecycle::new(initial_window_state, close_behavior)),
            notifications: SyncMutex::new(NotificationController::default()),
            updates: UpdateController::default(),
            activations: SyncMutex::new(ActivationQueue::default()),
            pending_adds: Mutex::new(HashMap::new()),
            preview_sequence: std::sync::atomic::AtomicU64::new(1),
            engine: Mutex::new(Some(engine)),
            port_mapping: Mutex::new(Some(network.port_mapping)),
            proxy_health: Mutex::new(Some(network.proxy_health)),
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

    pub fn mark_network_restart_required(&self) {
        self.network_restart_required.store(true, Ordering::Release);
    }

    pub fn network_restart_required(&self) -> bool {
        self.network_restart_required.load(Ordering::Acquire)
    }

    pub fn proxy_password_saved(&self) -> bool {
        self.proxy_password_saved.load(Ordering::Acquire)
    }

    pub fn set_proxy_password_saved(&self, saved: bool) {
        self.proxy_password_saved.store(saved, Ordering::Release);
    }

    pub fn blocklist_status(&self) -> BlocklistStatus {
        self.blocklist_status.clone()
    }

    pub fn port_mapping_status(&self) -> PortMappingStatus {
        self.port_mapping_status
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    pub fn proxy_health_status(&self) -> ProxyHealthStatus {
        self.proxy_health_status
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    pub fn strict_proxy_active(&self) -> bool {
        self.applied_network.proxy.enabled && self.applied_network.proxy.strict
    }

    pub fn network_status(&self) -> NetworkStatusDto {
        let strict_proxy_active = self.strict_proxy_active();
        let incoming_connections_active =
            self.applied_network.incoming_connections && !strict_proxy_active;
        NetworkStatusDto {
            restart_required: self.network_restart_required(),
            proxy_password_saved: self.proxy_password_saved(),
            proxy: self.proxy_health_status(),
            strict_proxy_active,
            incoming_connections_active,
            listen_port: incoming_connections_active.then_some(self.applied_network.listen_port),
            dht_active: self.applied_network.dht && !strict_proxy_active,
            pex_active: self.applied_network.pex,
            lsd_active: self.applied_network.lsd && !strict_proxy_active,
            udp_trackers_active: !strict_proxy_active,
            blocklist: self.blocklist_status(),
            port_mapping: self.port_mapping_status(),
        }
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
        if self.strict_proxy_active() {
            return Err(UpdateServiceError::NetworkPolicy);
        }
        self.updates
            .check(app, &self.paths.update_state_file, manual)
            .await
    }

    pub async fn download_update(
        &self,
        expected_version: &str,
    ) -> Result<DownloadedUpdateResult, UpdateServiceError> {
        if self.strict_proxy_active() {
            return Err(UpdateServiceError::NetworkPolicy);
        }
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
        if let Some(mut proxy_health) = self.proxy_health.lock().await.take() {
            proxy_health.shutdown().await;
        }
        if let Some(mut port_mapping) = self.port_mapping.lock().await.take() {
            port_mapping.shutdown().await;
        }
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
