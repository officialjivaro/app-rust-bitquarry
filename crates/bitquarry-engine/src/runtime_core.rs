use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bitquarry_protocol::Magnet;
use serde::{Deserialize, Serialize};
use tokio::sync::{broadcast, mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tokio::time::{Instant, MissedTickBehavior};

use crate::backend::{
    Backend, BackendAddError, BackendDownload, BackendId, BackendState, BackendStats, PreparedAdd,
    inspect_torrent,
};
use crate::{
    AddPreview, AddRequest, AggregateStats, CollisionPolicy, DownloadFailure, DownloadFile,
    DownloadFilePage, DownloadId, DownloadSnapshot, DownloadSource, DownloadSourceKind,
    DownloadStatus, EngineConfig, EngineError, EngineEvent, EngineRuntimeSettings, EngineSnapshot,
    Eta, PeerStats, QueueMove, RemoveOptions, SeedingPolicy, TorrentRateLimits, TransferProgress,
    TransferSpeeds,
};

const MAX_FILE_PAGE_SIZE: usize = 500;
const QUEUE_METADATA_FILE: &str = "queue-metadata.json";

pub struct Engine {
    handle: EngineHandle,
    shutdown_tx: watch::Sender<bool>,
    task: Option<JoinHandle<Result<(), EngineError>>>,
    shutdown_timeout: Duration,
}

impl Engine {
    pub async fn start(config: EngineConfig) -> Result<Self, EngineError> {
        config.validate()?;
        let backend = Backend::start(&config)
            .await
            .map_err(EngineError::Backend)?;
        restore_per_torrent_rate_limits(&config, &backend).await?;
        Self::start_with_backend(config, backend)
    }

    fn start_with_backend(config: EngineConfig, backend: Backend) -> Result<Self, EngineError> {
        config.validate()?;
        fs::create_dir_all(&config.state_dir).map_err(|error| {
            EngineError::InvalidConfig(format!("cannot create state directory: {error}"))
        })?;
        let metadata_path = config.state_dir.join(QUEUE_METADATA_FILE);
        let persisted = read_queue_metadata(&metadata_path).unwrap_or_default();
        let mut downloads = HashMap::new();
        for (fallback_position, mut download) in backend
            .existing()
            .map_err(EngineError::Backend)?
            .into_iter()
            .enumerate()
        {
            let metadata = persisted.entries.get(download.id.as_str());
            if let Some(metadata) = metadata {
                download.source = metadata.source;
                download.name = metadata.display_name.clone();
            }
            let added_at_ms = metadata
                .map(|entry| entry.added_at_ms)
                .unwrap_or_else(unix_time_ms);
            let queue_position = if persisted.version >= 2 {
                metadata
                    .map(|entry| entry.queue_position)
                    .unwrap_or(fallback_position)
            } else {
                fallback_position
            };
            let seeding_policy_override = metadata.and_then(|entry| entry.seeding_policy);
            let rate_limits = metadata.map(|entry| entry.rate_limits).unwrap_or_default();
            let user_paused = metadata.is_some_and(|entry| entry.user_paused);
            let queue_paused = metadata.is_some_and(|entry| entry.queue_paused);
            downloads.insert(
                download.id.clone(),
                DownloadEntry::from_backend(
                    download,
                    RestoredEntryOptions {
                        default_seeding_policy: effective_default_seeding_policy(&config),
                        added_at_ms,
                        generation: 0,
                        queue_position,
                        seeding_policy_override,
                        rate_limits,
                        user_paused,
                        queue_paused,
                    },
                ),
            );
        }

        let initial_snapshot = make_engine_snapshot(&downloads, 0);
        let (command_tx, command_rx) = mpsc::channel(config.command_buffer);
        let (internal_tx, internal_rx) = mpsc::unbounded_channel();
        let (event_tx, _) = broadcast::channel(config.event_buffer);
        let (snapshot_tx, snapshot_rx) = watch::channel(initial_snapshot);
        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let handle = EngineHandle {
            command_tx,
            event_tx: event_tx.clone(),
            snapshot_rx,
            backend: backend.clone(),
            metadata_timeout: config.metadata_timeout,
            max_torrent_bytes: config.max_torrent_bytes,
        };
        let shutdown_timeout = config.shutdown_timeout;
        let actor = EngineActor {
            config,
            backend,
            downloads,
            command_rx,
            internal_tx,
            internal_rx,
            event_tx,
            snapshot_tx,
            shutdown_rx,
            revision: 0,
            next_generation: 1,
            add_jobs: HashMap::new(),
            cleanup_jobs: HashMap::new(),
            metadata_path,
        };
        actor.persist_queue_metadata();
        let task = tokio::spawn(actor.run());
        Ok(Self {
            handle,
            shutdown_tx,
            task: Some(task),
            shutdown_timeout,
        })
    }

    pub fn handle(&self) -> EngineHandle {
        self.handle.clone()
    }

    pub async fn shutdown(&mut self) -> Result<(), EngineError> {
        let Some(mut task) = self.task.take() else {
            return Ok(());
        };
        let _ = self.shutdown_tx.send(true);
        match tokio::time::timeout(self.shutdown_timeout, &mut task).await {
            Ok(joined) => joined.map_err(|error| EngineError::TaskFailed(error.to_string()))?,
            Err(_) => {
                task.abort();
                let _ = task.await;
                Err(EngineError::ShutdownTimeout)
            }
        }
    }

    #[cfg(test)]
    fn start_simulated(
        config: EngineConfig,
        bytes_per_poll: u64,
        magnet_size: u64,
    ) -> Result<Self, EngineError> {
        Self::start_with_backend(config, Backend::simulated(bytes_per_poll, magnet_size))
    }

    #[cfg(test)]
    fn start_simulated_delayed(
        config: EngineConfig,
        bytes_per_poll: u64,
        magnet_size: u64,
        add_delay: Duration,
    ) -> Result<Self, EngineError> {
        Self::start_with_backend(
            config,
            Backend::simulated_delayed(bytes_per_poll, magnet_size, add_delay),
        )
    }
}

async fn restore_per_torrent_rate_limits(
    config: &EngineConfig,
    backend: &Backend,
) -> Result<(), EngineError> {
    let Some(metainfo_dir) = config.managed_metainfo_dir.as_ref() else {
        return Ok(());
    };
    let metadata = read_queue_metadata(&config.state_dir.join(QUEUE_METADATA_FILE))
        .unwrap_or_default();
    let existing = backend.existing().map_err(EngineError::Backend)?;
    for download in existing {
        let Some(entry) = metadata.entries.get(download.id.as_str()) else {
            continue;
        };
        if entry.rate_limits == TorrentRateLimits::default() {
            continue;
        }
        let path = metainfo_dir.join(format!("{}.torrent", download.id.as_str()));
        let bytes = fs::read(&path).map_err(|error| {
            EngineError::InvalidConfig(format!(
                "cannot restore per-torrent limits without managed metainfo '{}': {error}",
                path.display()
            ))
        })?;
        let selected_files: Vec<usize> = download
            .files
            .iter()
            .filter(|file| file.selected)
            .map(|file| file.index)
            .collect();
        let prepared = PreparedAdd {
            source: DownloadSource::TorrentBytes(bytes),
            source_kind: entry.source,
            info_hash: download.info_hash.clone(),
            display_name: entry.display_name.clone(),
            save_path: download.save_path.clone(),
            start_paused: entry.user_paused
                || entry.queue_paused
                || download.stats.state == BackendState::Paused,
            initial_files: download.files,
            expected_total_bytes: Some(download.stats.total_bytes),
            initial_peers: Vec::new(),
            collision_policy: CollisionPolicy::ReuseAndVerify,
            selected_files: Some(selected_files),
            rate_limits: entry.rate_limits,
        };
        backend
            .remove(download.backend_id, false)
            .await
            .map_err(EngineError::Backend)?;
        backend.add(prepared).await.map_err(|error| {
            EngineError::Backend(format!(
                "cannot restore per-torrent rate limits for {}: {}",
                download.id,
                failure_from_backend(error).message()
            ))
        })?;
    }
    Ok(())
}

impl Drop for Engine {
    fn drop(&mut self) {
        let _ = self.shutdown_tx.send(true);
    }
}

#[derive(Clone)]
pub struct EngineHandle {
    command_tx: mpsc::Sender<Command>,
    event_tx: broadcast::Sender<EngineEvent>,
    snapshot_rx: watch::Receiver<EngineSnapshot>,
    backend: Backend,
    metadata_timeout: Duration,
    max_torrent_bytes: usize,
}

impl EngineHandle {
    pub async fn add(&self, request: AddRequest) -> Result<DownloadId, EngineError> {
        self.request(|reply| Command::Add { request, reply }).await
    }

    pub async fn inspect(&self, source: DownloadSource) -> Result<AddPreview, EngineError> {
        validate_source(&source, self.max_torrent_bytes)?;
        match tokio::time::timeout(self.metadata_timeout, self.backend.inspect(source)).await {
            Ok(Ok(preview)) => Ok(preview),
            Ok(Err(error)) => Err(EngineError::Backend(error)),
            Err(_) => Err(EngineError::MetadataTimeout {
                timeout_seconds: duration_seconds_ceil(self.metadata_timeout),
            }),
        }
    }

    pub async fn pause(&self, id: DownloadId) -> Result<(), EngineError> {
        self.request(|reply| Command::Pause { id, reply }).await
    }

    pub async fn resume(&self, id: DownloadId) -> Result<(), EngineError> {
        self.request(|reply| Command::Resume { id, reply }).await
    }

    pub async fn remove(&self, id: DownloadId, options: RemoveOptions) -> Result<(), EngineError> {
        self.request(|reply| Command::Remove { id, options, reply })
            .await
    }

    pub async fn configure(&self, settings: EngineRuntimeSettings) -> Result<(), EngineError> {
        self.request(|reply| Command::Configure { settings, reply })
            .await
    }

    pub async fn move_in_queue(
        &self,
        id: DownloadId,
        direction: QueueMove,
    ) -> Result<(), EngineError> {
        self.request(|reply| Command::MoveQueue {
            id,
            direction,
            reply,
        })
        .await
    }

    pub async fn cancel(&self, id: DownloadId) -> Result<(), EngineError> {
        self.request(|reply| Command::Cancel { id, reply }).await
    }

    pub async fn retry(&self, id: DownloadId) -> Result<(), EngineError> {
        self.retry_with_collision_policy(id, CollisionPolicy::Reject)
            .await
    }

    pub async fn retry_with_collision_policy(
        &self,
        id: DownloadId,
        collision_policy: CollisionPolicy,
    ) -> Result<(), EngineError> {
        self.request(|reply| Command::Retry {
            id,
            collision_policy,
            reply,
        })
        .await
    }

    pub async fn file_page(
        &self,
        id: DownloadId,
        offset: usize,
        limit: usize,
    ) -> Result<DownloadFilePage, EngineError> {
        self.request(|reply| Command::FilePage {
            id,
            offset,
            limit,
            reply,
        })
        .await
    }

    pub async fn snapshot(&self) -> Result<EngineSnapshot, EngineError> {
        self.request(|reply| Command::Snapshot { reply }).await
    }

    pub fn latest_snapshot(&self) -> EngineSnapshot {
        self.snapshot_rx.borrow().clone()
    }

    pub fn watch_snapshots(&self) -> watch::Receiver<EngineSnapshot> {
        self.snapshot_rx.clone()
    }

    pub fn subscribe(&self) -> broadcast::Receiver<EngineEvent> {
        self.event_tx.subscribe()
    }

    async fn request<T>(
        &self,
        make_command: impl FnOnce(oneshot::Sender<Result<T, EngineError>>) -> Command,
    ) -> Result<T, EngineError> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.command_tx
            .send(make_command(reply_tx))
            .await
            .map_err(|_| EngineError::EngineStopped)?;
        reply_rx.await.map_err(|_| EngineError::EngineStopped)?
    }

    #[cfg(test)]
    async fn refresh_for_test(&self) -> Result<(), EngineError> {
        self.request(|reply| Command::RefreshForTest { reply })
            .await
    }
}

enum Command {
    Add {
        request: AddRequest,
        reply: oneshot::Sender<Result<DownloadId, EngineError>>,
    },
    Pause {
        id: DownloadId,
        reply: oneshot::Sender<Result<(), EngineError>>,
    },
    Resume {
        id: DownloadId,
        reply: oneshot::Sender<Result<(), EngineError>>,
    },
    Remove {
        id: DownloadId,
        options: RemoveOptions,
        reply: oneshot::Sender<Result<(), EngineError>>,
    },
    Configure {
        settings: EngineRuntimeSettings,
        reply: oneshot::Sender<Result<(), EngineError>>,
    },
    MoveQueue {
        id: DownloadId,
        direction: QueueMove,
        reply: oneshot::Sender<Result<(), EngineError>>,
    },
    Cancel {
        id: DownloadId,
        reply: oneshot::Sender<Result<(), EngineError>>,
    },
    Retry {
        id: DownloadId,
        collision_policy: CollisionPolicy,
        reply: oneshot::Sender<Result<(), EngineError>>,
    },
    FilePage {
        id: DownloadId,
        offset: usize,
        limit: usize,
        reply: oneshot::Sender<Result<DownloadFilePage, EngineError>>,
    },
    Snapshot {
        reply: oneshot::Sender<Result<EngineSnapshot, EngineError>>,
    },
    #[cfg(test)]
    RefreshForTest {
        reply: oneshot::Sender<Result<(), EngineError>>,
    },
}

enum AddOutcome {
    Added(BackendDownload),
    Failed(BackendAddError),
    TimedOut,
}

enum InternalEvent {
    AddFinished {
        id: DownloadId,
        generation: u64,
        outcome: AddOutcome,
    },
    CleanupFinished {
        id: DownloadId,
        generation: u64,
    },
}

struct AddJob {
    generation: u64,
    handle: JoinHandle<()>,
}

struct CleanupJob {
    generation: u64,
    handle: JoinHandle<()>,
}

struct EngineActor {
    config: EngineConfig,
    backend: Backend,
    downloads: HashMap<DownloadId, DownloadEntry>,
    command_rx: mpsc::Receiver<Command>,
    internal_tx: mpsc::UnboundedSender<InternalEvent>,
    internal_rx: mpsc::UnboundedReceiver<InternalEvent>,
    event_tx: broadcast::Sender<EngineEvent>,
    snapshot_tx: watch::Sender<EngineSnapshot>,
    shutdown_rx: watch::Receiver<bool>,
    revision: u64,
    next_generation: u64,
    add_jobs: HashMap<DownloadId, AddJob>,
    cleanup_jobs: HashMap<DownloadId, CleanupJob>,
    metadata_path: PathBuf,
}

impl EngineActor {
    async fn run(mut self) -> Result<(), EngineError> {
        let mut interval = tokio::time::interval_at(
            Instant::now() + self.config.stats_poll_interval,
            self.config.stats_poll_interval,
        );
        interval.set_missed_tick_behavior(MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                changed = self.shutdown_rx.changed() => {
                    if changed.is_err() || *self.shutdown_rx.borrow() { break; }
                }
                command = self.command_rx.recv() => match command {
                    Some(command) => self.handle_command(command).await,
                    None => break,
                },
                internal = self.internal_rx.recv() => {
                    if let Some(internal) = internal { self.handle_internal(internal).await; }
                }
                _ = interval.tick() => self.refresh_all().await,
            }
        }
        self.command_rx.close();
        let timed_out = self.finish_background_work().await;
        let _ = self.event_tx.send(EngineEvent::EngineStopped);
        if timed_out {
            Err(EngineError::ShutdownTimeout)
        } else {
            Ok(())
        }
    }

    async fn handle_command(&mut self, command: Command) {
        match command {
            Command::Add { request, reply } => {
                let result = self.begin_add(request);
                let _ = reply.send(result);
            }
            Command::Pause { id, reply } => {
                let result = self.pause(&id).await;
                let _ = reply.send(result);
            }
            Command::Resume { id, reply } => {
                let result = self.resume(&id).await;
                let _ = reply.send(result);
            }
            Command::Remove { id, options, reply } => {
                let result = self.remove(&id, options).await;
                let _ = reply.send(result);
            }
            Command::Configure { settings, reply } => {
                let result = self.configure(settings).await;
                let _ = reply.send(result);
            }
            Command::MoveQueue {
                id,
                direction,
                reply,
            } => {
                let result = self.move_queue(&id, direction);
                let _ = reply.send(result);
            }
            Command::Cancel { id, reply } => {
                let result = self.cancel(&id);
                let _ = reply.send(result);
            }
            Command::Retry {
                id,
                collision_policy,
                reply,
            } => {
                let result = self.begin_retry(&id, collision_policy);
                let _ = reply.send(result);
            }
            Command::FilePage {
                id,
                offset,
                limit,
                reply,
            } => {
                let result = self.file_page(&id, offset, limit);
                let _ = reply.send(result);
            }
            Command::Snapshot { reply } => {
                let _ = reply.send(Ok(make_engine_snapshot(&self.downloads, self.revision)));
            }
            #[cfg(test)]
            Command::RefreshForTest { reply } => {
                self.refresh_all().await;
                let _ = reply.send(Ok(()));
            }
        }
    }

    async fn handle_internal(&mut self, event: InternalEvent) {
        match event {
            InternalEvent::AddFinished {
                id,
                generation,
                outcome,
            } => self.handle_add_finished(id, generation, outcome).await,
            InternalEvent::CleanupFinished { id, generation } => {
                if self
                    .cleanup_jobs
                    .get(&id)
                    .is_some_and(|job| job.generation == generation)
                    && let Some(job) = self.cleanup_jobs.remove(&id)
                {
                    let _ = job.handle.await;
                }
            }
        }
    }

    fn begin_add(&mut self, request: AddRequest) -> Result<DownloadId, EngineError> {
        let mut prepared = prepare_add(&self.config, request.clone())?;
        let id = DownloadId::from_info_hash(&prepared.info_hash);
        if self.downloads.contains_key(&id)
            || self.add_jobs.contains_key(&id)
            || self.cleanup_jobs.contains_key(&id)
        {
            return Err(EngineError::DuplicateDownload(id));
        }
        let queue_paused = !request.start_paused
            && self.active_download_count() >= self.config.max_active_downloads;
        prepared.start_paused |= queue_paused;
        let generation = self.take_generation();
        let queue_position = self.downloads.len();
        let entry = DownloadEntry::pending_configured(
            &prepared,
            request,
            generation,
            queue_position,
            queue_paused,
            effective_default_seeding_policy(&self.config),
        );
        let snapshot = entry.snapshot.clone();
        self.downloads.insert(id.clone(), entry);
        let _ = self.event_tx.send(EngineEvent::DownloadAdded(snapshot));
        self.persist_queue_metadata();
        self.publish_snapshot();
        self.spawn_add(id.clone(), generation, prepared);
        Ok(id)
    }

    fn active_download_count(&self) -> usize {
        self.downloads
            .values()
            .filter(|entry| {
                !entry.queue_paused
                    && !entry.user_paused
                    && entry.snapshot.progress.fraction < 1.0
                    && matches!(
                        entry.snapshot.status,
                        DownloadStatus::FetchingMetadata
                            | DownloadStatus::Queued
                            | DownloadStatus::Checking
                            | DownloadStatus::Downloading
                    )
            })
            .count()
    }

    fn begin_retry(
        &mut self,
        id: &DownloadId,
        collision_policy: CollisionPolicy,
    ) -> Result<(), EngineError> {
        let entry = self
            .downloads
            .get(id)
            .ok_or_else(|| EngineError::DownloadNotFound(id.clone()))?;
        let status = entry.snapshot.status;
        if status != DownloadStatus::Error
            || entry.backend_id.is_some()
            || entry.retry_request.is_none()
            || self.cleanup_jobs.contains_key(id)
            || self.add_jobs.contains_key(id)
        {
            return Err(EngineError::InvalidState {
                id: id.clone(),
                status,
            });
        }
        let mut request = entry
            .retry_request
            .clone()
            .expect("retry request checked above");
        request.collision_policy = collision_policy;
        let mut prepared = prepare_add(&self.config, request.clone())?;
        if prepared.info_hash != id.as_str() {
            return Err(EngineError::InvalidRequest(
                "retry source no longer matches the download identity".into(),
            ));
        }
        let queue_paused = !request.start_paused
            && self.active_download_count() >= self.config.max_active_downloads;
        prepared.start_paused |= queue_paused;
        let generation = self.take_generation();
        let default_policy = effective_default_seeding_policy(&self.config);
        if let Some(entry) = self.downloads.get_mut(id) {
            entry.reset_pending(
                &prepared,
                request,
                generation,
                queue_paused,
                default_policy,
            );
            let _ = self
                .event_tx
                .send(EngineEvent::DownloadUpdated(entry.snapshot.clone()));
        }
        self.persist_queue_metadata();
        self.publish_snapshot();
        self.spawn_add(id.clone(), generation, prepared);
        Ok(())
    }

    fn spawn_add(&mut self, id: DownloadId, generation: u64, prepared: PreparedAdd) {
        let backend = self.backend.clone();
        let event_tx = self.internal_tx.clone();
        let timeout_duration = self.config.metadata_timeout;
        let task_id = id.clone();
        let handle = tokio::spawn(async move {
            let add = async {
                tokio::fs::create_dir_all(&prepared.save_path)
                    .await
                    .map_err(|error| {
                        BackendAddError::Other(format!(
                            "cannot create the download directory: {error}"
                        ))
                    })?;
                backend.add(prepared).await
            };
            let outcome = match tokio::time::timeout(timeout_duration, add).await {
                Ok(Ok(download)) => AddOutcome::Added(download),
                Ok(Err(error)) => AddOutcome::Failed(error),
                Err(_) => AddOutcome::TimedOut,
            };
            let _ = event_tx.send(InternalEvent::AddFinished {
                id: task_id,
                generation,
                outcome,
            });
        });
        self.add_jobs.insert(id, AddJob { generation, handle });
    }

    async fn handle_add_finished(&mut self, id: DownloadId, generation: u64, outcome: AddOutcome) {
        if !self
            .add_jobs
            .get(&id)
            .is_some_and(|job| job.generation == generation)
        {
            if let AddOutcome::Added(download) = outcome
                && !self.cleanup_jobs.contains_key(&id)
            {
                self.spawn_cleanup(download.id, generation, None);
            }
            return;
        }
        if let Some(job) = self.add_jobs.remove(&id) {
            let _ = job.handle.await;
        }
        if !self
            .downloads
            .get(&id)
            .is_some_and(|entry| entry.generation == generation)
        {
            if let AddOutcome::Added(download) = outcome {
                self.spawn_cleanup(download.id, generation, None);
            }
            return;
        }
        match outcome {
            AddOutcome::Added(download) if download.id == id => {
                if let Some(entry) = self.downloads.get_mut(&id) {
                    entry.attach_backend(
                        download,
                        effective_default_seeding_policy(&self.config),
                    );
                    let _ = self
                        .event_tx
                        .send(EngineEvent::DownloadUpdated(entry.snapshot.clone()));
                }
                self.persist_queue_metadata();
                self.publish_snapshot();
            }
            AddOutcome::Added(download) => {
                self.spawn_cleanup(download.id, generation, None);
                self.fail_download(
                    &id,
                    DownloadFailure::Backend {
                        message: "the backend returned a different torrent identity".into(),
                    },
                );
            }
            AddOutcome::Failed(error) => self.fail_download(&id, failure_from_backend(error)),
            AddOutcome::TimedOut => {
                self.spawn_cleanup(id.clone(), generation, None);
                self.fail_download(
                    &id,
                    DownloadFailure::MetadataTimeout {
                        timeout_seconds: duration_seconds_ceil(self.config.metadata_timeout),
                    },
                );
            }
        }
    }

    fn fail_download(&mut self, id: &DownloadId, failure: DownloadFailure) {
        if let Some(entry) = self.downloads.get_mut(id) {
            entry.mark_failure(&failure);
            let _ = self
                .event_tx
                .send(EngineEvent::DownloadUpdated(entry.snapshot.clone()));
            let _ = self.event_tx.send(EngineEvent::DownloadFailed {
                id: id.clone(),
                failure,
            });
            self.persist_queue_metadata();
            self.publish_snapshot();
        }
    }

    fn cancel(&mut self, id: &DownloadId) -> Result<(), EngineError> {
        let status = self
            .downloads
            .get(id)
            .map(|entry| entry.snapshot.status)
            .ok_or_else(|| EngineError::DownloadNotFound(id.clone()))?;
        if !matches!(
            status,
            DownloadStatus::FetchingMetadata | DownloadStatus::Queued
        ) {
            return Err(EngineError::InvalidState {
                id: id.clone(),
                status,
            });
        }
        let generation = self
            .downloads
            .remove(id)
            .map(|entry| entry.generation)
            .unwrap_or_default();
        self.normalize_queue_positions();
        let add_handle = self.add_jobs.remove(id).map(|job| {
            job.handle.abort();
            job.handle
        });
        self.spawn_cleanup(id.clone(), generation, add_handle);
        let _ = self
            .event_tx
            .send(EngineEvent::DownloadRemoved { id: id.clone() });
        self.persist_queue_metadata();
        self.publish_snapshot();
        Ok(())
    }

    fn spawn_cleanup(
        &mut self,
        id: DownloadId,
        generation: u64,
        add_handle: Option<JoinHandle<()>>,
    ) {
        if self.cleanup_jobs.contains_key(&id) {
            return;
        }
        let backend = self.backend.clone();
        let event_tx = self.internal_tx.clone();
        let task_id = id.clone();
        let handle = tokio::spawn(async move {
            if let Some(handle) = add_handle {
                let _ = handle.await;
            }
            backend.cleanup(&task_id).await;
            let _ = event_tx.send(InternalEvent::CleanupFinished {
                id: task_id,
                generation,
            });
        });
        self.cleanup_jobs
            .insert(id, CleanupJob { generation, handle });
    }

    async fn pause(&mut self, id: &DownloadId) -> Result<(), EngineError> {
        let (backend_id, status) = self.backend_identity(id)?;
        if status == DownloadStatus::Paused {
            return Ok(());
        }
        if matches!(
            status,
            DownloadStatus::Completed
                | DownloadStatus::Error
                | DownloadStatus::FetchingMetadata
                | DownloadStatus::Queued
        ) {
            return Err(EngineError::InvalidState {
                id: id.clone(),
                status,
            });
        }
        self.backend
            .pause(backend_id)
            .await
            .map_err(EngineError::Backend)?;
        if let Some(entry) = self.downloads.get_mut(id) {
            entry.user_paused = true;
            entry.queue_paused = false;
        }
        let stats = self
            .backend
            .stats(backend_id)
            .map_err(EngineError::Backend)?;
        self.publish_download_stats(id, stats);
        Ok(())
    }

    async fn resume(&mut self, id: &DownloadId) -> Result<(), EngineError> {
        let (backend_id, status) = self.backend_identity(id)?;
        if matches!(
            status,
            DownloadStatus::Downloading | DownloadStatus::Seeding
        ) {
            return Ok(());
        }
        if status != DownloadStatus::Paused {
            return Err(EngineError::InvalidState {
                id: id.clone(),
                status,
            });
        }
        self.backend
            .resume(backend_id)
            .await
            .map_err(EngineError::Backend)?;
        if let Some(entry) = self.downloads.get_mut(id) {
            entry.user_paused = false;
            entry.queue_paused = false;
            entry.policy_paused = false;
        }
        let stats = self
            .backend
            .stats(backend_id)
            .map_err(EngineError::Backend)?;
        self.publish_download_stats(id, stats);
        Ok(())
    }

    async fn remove(&mut self, id: &DownloadId, options: RemoveOptions) -> Result<(), EngineError> {
        let (status, backend_id, save_path, files) = self
            .downloads
            .get(id)
            .map(|entry| {
                (
                    entry.snapshot.status,
                    entry.backend_id,
                    entry.snapshot.save_path.clone(),
                    entry.files.clone(),
                )
            })
            .ok_or_else(|| EngineError::DownloadNotFound(id.clone()))?;
        if matches!(
            status,
            DownloadStatus::FetchingMetadata | DownloadStatus::Queued
        ) && backend_id.is_none()
        {
            return self.cancel(id);
        }
        if let Some(backend_id) = backend_id {
            self.backend
                .remove(backend_id, false)
                .await
                .map_err(EngineError::Backend)?;
        }
        let deletion_result = if options.delete_data {
            delete_download_data(&save_path, &files).map_err(EngineError::Backend)
        } else {
            Ok(())
        };
        self.downloads.remove(id);
        self.normalize_queue_positions();
        let _ = self
            .event_tx
            .send(EngineEvent::DownloadRemoved { id: id.clone() });
        self.persist_queue_metadata();
        self.publish_snapshot();
        deletion_result
    }

    async fn configure(&mut self, settings: EngineRuntimeSettings) -> Result<(), EngineError> {
        validate_runtime_settings(settings)?;
        self.backend
            .set_global_rate_limits(settings.global_rate_limits)
            .map_err(EngineError::Backend)?;
        self.config.global_rate_limits = settings.global_rate_limits;
        self.config.max_active_downloads = settings.max_active_downloads;
        self.config.max_active_seeds = settings.max_active_seeds;
        self.config.default_seeding_policy = settings.default_seeding_policy;
        self.config.stop_seeding_when_complete =
            settings.default_seeding_policy == SeedingPolicy::Disabled;
        for entry in self.downloads.values_mut() {
            entry.refresh_effective_policy(settings.default_seeding_policy);
        }
        self.refresh_all().await;
        self.persist_queue_metadata();
        self.publish_snapshot();
        Ok(())
    }

    fn move_queue(&mut self, id: &DownloadId, direction: QueueMove) -> Result<(), EngineError> {
        if !self.downloads.contains_key(id) {
            return Err(EngineError::DownloadNotFound(id.clone()));
        }
        let mut ordered: Vec<DownloadId> = self.downloads.keys().cloned().collect();
        ordered.sort_by_key(|item| {
            self.downloads
                .get(item)
                .map(|entry| entry.snapshot.queue_position)
                .unwrap_or(usize::MAX)
        });
        let index = ordered
            .iter()
            .position(|item| item == id)
            .ok_or_else(|| EngineError::DownloadNotFound(id.clone()))?;
        let target = match direction {
            QueueMove::Up => index.saturating_sub(1),
            QueueMove::Down => (index + 1).min(ordered.len().saturating_sub(1)),
        };
        if target == index {
            return Ok(());
        }
        ordered.swap(index, target);
        for (position, item) in ordered.into_iter().enumerate() {
            if let Some(entry) = self.downloads.get_mut(&item) {
                entry.snapshot.queue_position = position;
            }
        }
        self.persist_queue_metadata();
        self.publish_snapshot();
        Ok(())
    }

    fn normalize_queue_positions(&mut self) {
        let mut ordered: Vec<(DownloadId, usize)> = self
            .downloads
            .iter()
            .map(|(id, entry)| (id.clone(), entry.snapshot.queue_position))
            .collect();
        ordered.sort_by_key(|(_, position)| *position);
        for (position, (id, _)) in ordered.into_iter().enumerate() {
            if let Some(entry) = self.downloads.get_mut(&id) {
                entry.snapshot.queue_position = position;
            }
        }
    }

    fn file_page(
        &self,
        id: &DownloadId,
        offset: usize,
        limit: usize,
    ) -> Result<DownloadFilePage, EngineError> {
        if limit == 0 || limit > MAX_FILE_PAGE_SIZE {
            return Err(EngineError::InvalidRequest(format!(
                "file page limit must be between 1 and {MAX_FILE_PAGE_SIZE}"
            )));
        }
        let entry = self
            .downloads
            .get(id)
            .ok_or_else(|| EngineError::DownloadNotFound(id.clone()))?;
        let offset = offset.min(entry.files.len());
        let end = offset.saturating_add(limit).min(entry.files.len());
        Ok(DownloadFilePage {
            id: id.clone(),
            offset,
            total: entry.files.len(),
            files: entry.files[offset..end].to_vec(),
        })
    }

    fn backend_identity(
        &self,
        id: &DownloadId,
    ) -> Result<(BackendId, DownloadStatus), EngineError> {
        let entry = self
            .downloads
            .get(id)
            .ok_or_else(|| EngineError::DownloadNotFound(id.clone()))?;
        entry
            .backend_id
            .map(|backend_id| (backend_id, entry.snapshot.status))
            .ok_or_else(|| EngineError::InvalidState {
                id: id.clone(),
                status: entry.snapshot.status,
            })
    }

    fn publish_download_stats(&mut self, id: &DownloadId, stats: BackendStats) {
        let default_policy = effective_default_seeding_policy(&self.config);
        let changed = self
            .downloads
            .get_mut(id)
            .is_some_and(|entry| {
                let stop = entry.effective_seeding_policy(default_policy)
                    == SeedingPolicy::Disabled;
                entry.apply_stats(stats, stop)
            });
        if changed {
            if let Some(entry) = self.downloads.get(id) {
                let _ = self
                    .event_tx
                    .send(EngineEvent::DownloadUpdated(entry.snapshot.clone()));
            }
            self.publish_snapshot();
        }
    }

    async fn refresh_all(&mut self) {
        let ids: Vec<DownloadId> = self
            .downloads
            .iter()
            .filter_map(|(id, entry)| entry.backend_id.map(|_| id.clone()))
            .collect();
        let mut changed = false;
        let default_policy = effective_default_seeding_policy(&self.config);
        for id in ids {
            let Some(entry) = self.downloads.get(&id) else {
                continue;
            };
            let Some(backend_id) = entry.backend_id else {
                continue;
            };
            match self.backend.stats(backend_id) {
                Ok(stats) => {
                    let should_stop = self
                        .downloads
                        .get(&id)
                        .is_some_and(|entry| {
                            !entry.user_paused
                                && !entry.policy_paused
                                && seeding_limit_reached(entry, &stats, default_policy)
                        });
                    if should_stop && stats.finished {
                        if stats.state != BackendState::Paused
                            && let Err(error) = self.backend.pause(backend_id).await
                        {
                            changed |= self.mark_backend_error(&id, error);
                            continue;
                        }
                        if let Some(entry) = self.downloads.get_mut(&id) {
                            entry.auto_paused = true;
                            entry.policy_paused = true;
                            entry.queue_paused = false;
                        }
                    }
                    if let Some(entry) = self.downloads.get_mut(&id)
                        && entry.apply_stats(stats, entry.policy_paused)
                    {
                        changed = true;
                        let _ = self
                            .event_tx
                            .send(EngineEvent::DownloadUpdated(entry.snapshot.clone()));
                    }
                }
                Err(error) => changed |= self.mark_backend_error(&id, error),
            }
        }
        changed |= self.rebalance_queue().await;
        if changed {
            self.persist_queue_metadata();
            self.publish_snapshot();
        }
    }

    async fn rebalance_queue(&mut self) -> bool {
        let mut ordered: Vec<DownloadId> = self.downloads.keys().cloned().collect();
        ordered.sort_by_key(|id| {
            self.downloads
                .get(id)
                .map(|entry| entry.snapshot.queue_position)
                .unwrap_or(usize::MAX)
        });

        let mut active_downloads = 0_usize;
        let mut active_seeds = 0_usize;
        let mut changed = false;
        for id in ordered {
            let Some(entry) = self.downloads.get(&id) else {
                continue;
            };
            let Some(backend_id) = entry.backend_id else {
                continue;
            };
            if entry.user_paused || entry.policy_paused {
                continue;
            }
            let completed = entry.snapshot.progress.total_bytes > 0
                && entry.snapshot.progress.downloaded_bytes >= entry.snapshot.progress.total_bytes;
            let should_run = if completed {
                let run = active_seeds < self.config.max_active_seeds;
                if run {
                    active_seeds += 1;
                }
                run
            } else {
                let run = active_downloads < self.config.max_active_downloads;
                if run {
                    active_downloads += 1;
                }
                run
            };
            let queue_paused = entry.queue_paused;
            if should_run == !queue_paused {
                continue;
            }

            if should_run {
                match self.backend.resume(backend_id).await {
                    Ok(()) => {
                        if let Some(entry) = self.downloads.get_mut(&id) {
                            entry.queue_paused = false;
                            entry.snapshot.status = if completed {
                                DownloadStatus::Seeding
                            } else {
                                DownloadStatus::Downloading
                            };
                            entry.snapshot.updated_at_ms = unix_time_ms();
                            changed = true;
                        }
                    }
                    Err(error) => changed |= self.mark_backend_error(&id, error),
                }
            } else {
                match self.backend.pause(backend_id).await {
                    Ok(()) => {
                        if let Some(entry) = self.downloads.get_mut(&id) {
                            entry.queue_paused = true;
                            entry.snapshot.status = DownloadStatus::Queued;
                            entry.snapshot.speeds = TransferSpeeds::default();
                            entry.snapshot.updated_at_ms = unix_time_ms();
                            changed = true;
                        }
                    }
                    Err(error) => changed |= self.mark_backend_error(&id, error),
                }
            }
        }
        changed
    }

    fn mark_backend_error(&mut self, id: &DownloadId, error: String) -> bool {
        let Some(entry) = self.downloads.get_mut(id) else {
            return false;
        };
        let changed = entry.snapshot.status != DownloadStatus::Error
            || entry.snapshot.error.as_deref() != Some(&error);
        if changed {
            entry.snapshot.status = DownloadStatus::Error;
            entry.snapshot.error = Some(error);
            entry.snapshot.speeds = TransferSpeeds::default();
            entry.snapshot.eta = None;
            entry.snapshot.updated_at_ms = unix_time_ms();
            let _ = self
                .event_tx
                .send(EngineEvent::DownloadUpdated(entry.snapshot.clone()));
        }
        changed
    }

    async fn finish_background_work(&mut self) -> bool {
        let reserve = self.config.shutdown_timeout.min(Duration::from_millis(100));
        let deadline = Instant::now() + self.config.shutdown_timeout.saturating_sub(reserve);
        let mut cleanup_handles = Vec::new();
        for (id, job) in self.add_jobs.drain() {
            job.handle.abort();
            let backend = self.backend.clone();
            cleanup_handles.push(tokio::spawn(async move {
                let _ = job.handle.await;
                backend.cleanup(&id).await;
            }));
        }
        cleanup_handles.extend(self.cleanup_jobs.drain().map(|(_, job)| job.handle));
        let mut timed_out = false;
        for mut handle in cleanup_handles {
            if tokio::time::timeout_at(deadline, &mut handle)
                .await
                .is_err()
            {
                timed_out = true;
                handle.abort();
                let _ = handle.await;
            }
        }
        if tokio::time::timeout_at(deadline, self.backend.shutdown())
            .await
            .is_err()
        {
            timed_out = true;
        }
        timed_out
    }

    fn take_generation(&mut self) -> u64 {
        let generation = self.next_generation;
        self.next_generation = self.next_generation.saturating_add(1);
        generation
    }

    fn publish_snapshot(&mut self) {
        self.revision = self.revision.saturating_add(1);
        let snapshot = make_engine_snapshot(&self.downloads, self.revision);
        self.snapshot_tx.send_replace(snapshot.clone());
        let _ = self.event_tx.send(EngineEvent::Snapshot(snapshot));
    }

    fn persist_queue_metadata(&self) {
        let _ = write_queue_metadata(&self.metadata_path, &self.downloads);
    }
}

struct DownloadEntry {
    backend_id: Option<BackendId>,
    snapshot: DownloadSnapshot,
    files: Vec<DownloadFile>,
    auto_paused: bool,
    user_paused: bool,
    queue_paused: bool,
    policy_paused: bool,
    seeding_policy_override: Option<SeedingPolicy>,
    rate_limits: TorrentRateLimits,
    retry_request: Option<AddRequest>,
    generation: u64,
}

struct RestoredEntryOptions {
    default_seeding_policy: SeedingPolicy,
    added_at_ms: u64,
    generation: u64,
    queue_position: usize,
    seeding_policy_override: Option<SeedingPolicy>,
    rate_limits: TorrentRateLimits,
    user_paused: bool,
    queue_paused: bool,
}

impl DownloadEntry {
    #[cfg(test)]
    fn pending(prepared: &PreparedAdd, request: AddRequest, generation: u64) -> Self {
        Self::pending_configured(
            prepared,
            request,
            generation,
            0,
            false,
            SeedingPolicy::Unlimited,
        )
    }

    fn pending_configured(
        prepared: &PreparedAdd,
        request: AddRequest,
        generation: u64,
        queue_position: usize,
        queue_paused: bool,
        default_seeding_policy: SeedingPolicy,
    ) -> Self {
        let now = unix_time_ms();
        let total_bytes = prepared.expected_total_bytes.unwrap_or(0);
        let files = prepared.initial_files.clone();
        Self {
            backend_id: None,
            snapshot: DownloadSnapshot {
                id: DownloadId::from_info_hash(&prepared.info_hash),
                display_name: prepared.display_name.clone(),
                source: prepared.source_kind,
                status: pending_status(prepared.source_kind),
                progress: TransferProgress {
                    total_bytes,
                    ..TransferProgress::default()
                },
                speeds: TransferSpeeds::default(),
                peers: PeerStats::default(),
                eta: None,
                info_hash: prepared.info_hash.clone(),
                save_path: prepared.save_path.clone(),
                file_count: files.len(),
                queue_position,
                rate_limits: request.rate_limits,
                seeding_policy: request.seeding_policy.unwrap_or(default_seeding_policy),
                uses_default_seeding_policy: request.seeding_policy.is_none(),
                added_at_ms: now,
                updated_at_ms: now,
                completed_at_ms: None,
                error: None,
            },
            files,
            auto_paused: false,
            user_paused: request.start_paused,
            queue_paused,
            policy_paused: false,
            seeding_policy_override: request.seeding_policy,
            rate_limits: request.rate_limits,
            retry_request: Some(request),
            generation,
        }
    }

    fn from_backend(download: BackendDownload, options: RestoredEntryOptions) -> Self {
        let RestoredEntryOptions {
            default_seeding_policy,
            added_at_ms,
            generation,
            queue_position,
            seeding_policy_override,
            rate_limits,
            user_paused,
            queue_paused,
        } = options;
        let now = unix_time_ms();
        let files = download.files;
        let mut entry = Self {
            backend_id: Some(download.backend_id),
            snapshot: DownloadSnapshot {
                id: download.id,
                display_name: download.name,
                source: download.source,
                status: DownloadStatus::Queued,
                progress: TransferProgress::default(),
                speeds: TransferSpeeds::default(),
                peers: PeerStats::default(),
                eta: None,
                info_hash: download.info_hash,
                save_path: download.save_path,
                file_count: files.len(),
                queue_position,
                rate_limits,
                seeding_policy: seeding_policy_override.unwrap_or(default_seeding_policy),
                uses_default_seeding_policy: seeding_policy_override.is_none(),
                added_at_ms,
                updated_at_ms: now,
                completed_at_ms: None,
                error: None,
            },
            files,
            auto_paused: false,
            user_paused,
            queue_paused,
            policy_paused: false,
            seeding_policy_override,
            rate_limits,
            retry_request: None,
            generation,
        };
        entry.apply_stats(
            download.stats,
            entry.effective_seeding_policy(default_seeding_policy) == SeedingPolicy::Disabled,
        );
        entry
    }

    fn attach_backend(&mut self, download: BackendDownload, default_seeding_policy: SeedingPolicy) {
        self.backend_id = Some(download.backend_id);
        self.retry_request = None;
        self.snapshot.display_name = download.name;
        self.snapshot.source = download.source;
        self.snapshot.info_hash = download.info_hash;
        self.snapshot.save_path = download.save_path;
        if !download.files.is_empty() {
            self.files = download.files;
        }
        self.snapshot.file_count = self.files.len();
        let mut stats = download.stats;
        if stats.total_bytes == 0 {
            stats.total_bytes = self.snapshot.progress.total_bytes;
        }
        self.apply_stats(
            stats,
            self.effective_seeding_policy(default_seeding_policy) == SeedingPolicy::Disabled,
        );
    }

    fn reset_pending(
        &mut self,
        prepared: &PreparedAdd,
        request: AddRequest,
        generation: u64,
        queue_paused: bool,
        default_seeding_policy: SeedingPolicy,
    ) {
        let seeding_policy_override = request.seeding_policy;
        let rate_limits = request.rate_limits;
        let user_paused = request.start_paused;
        self.backend_id = None;
        self.generation = generation;
        self.retry_request = Some(request);
        self.auto_paused = false;
        self.user_paused = user_paused;
        self.queue_paused = queue_paused;
        self.policy_paused = false;
        self.seeding_policy_override = seeding_policy_override;
        self.rate_limits = rate_limits;
        self.files = prepared.initial_files.clone();
        self.snapshot.display_name = prepared.display_name.clone();
        self.snapshot.source = prepared.source_kind;
        self.snapshot.status = pending_status(prepared.source_kind);
        self.snapshot.progress = TransferProgress {
            total_bytes: prepared.expected_total_bytes.unwrap_or(0),
            ..TransferProgress::default()
        };
        self.snapshot.speeds = TransferSpeeds::default();
        self.snapshot.peers = PeerStats::default();
        self.snapshot.eta = None;
        self.snapshot.save_path = prepared.save_path.clone();
        self.snapshot.file_count = self.files.len();
        self.snapshot.rate_limits = self.rate_limits;
        self.snapshot.seeding_policy = self
            .seeding_policy_override
            .unwrap_or(default_seeding_policy);
        self.snapshot.uses_default_seeding_policy = self.seeding_policy_override.is_none();
        self.snapshot.updated_at_ms = unix_time_ms();
        self.snapshot.completed_at_ms = None;
        self.snapshot.error = None;
    }

    fn mark_failure(&mut self, failure: &DownloadFailure) {
        self.backend_id = None;
        self.snapshot.status = DownloadStatus::Error;
        self.snapshot.error = Some(failure.message());
        self.snapshot.speeds = TransferSpeeds::default();
        self.snapshot.peers = PeerStats::default();
        self.snapshot.eta = None;
        self.snapshot.updated_at_ms = unix_time_ms();
    }

    fn apply_stats(&mut self, stats: BackendStats, stop_seeding: bool) -> bool {
        let before = self.snapshot.clone();
        let downloaded = if stats.total_bytes == 0 {
            stats.downloaded_bytes
        } else {
            stats.downloaded_bytes.min(stats.total_bytes)
        };
        let fraction = if stats.total_bytes == 0 {
            0.0
        } else {
            (downloaded as f64 / stats.total_bytes as f64).clamp(0.0, 1.0)
        };
        self.snapshot.progress = TransferProgress {
            downloaded_bytes: downloaded,
            uploaded_bytes: stats.uploaded_bytes,
            total_bytes: stats.total_bytes,
            fraction,
        };
        self.snapshot.status = if stats.finished && stop_seeding {
            DownloadStatus::Completed
        } else {
            status_from_backend(stats.state, stop_seeding)
        };
        self.snapshot.speeds = if matches!(
            self.snapshot.status,
            DownloadStatus::Downloading | DownloadStatus::Seeding
        ) {
            TransferSpeeds {
                download_bytes_per_second: stats.download_speed_bps,
                upload_bytes_per_second: stats.upload_speed_bps,
            }
        } else {
            TransferSpeeds::default()
        };
        self.snapshot.peers = PeerStats {
            connected: stats.peers_connected,
            seeds_connected: stats.seeds_connected,
        };
        self.snapshot.eta = calculate_eta(&self.snapshot.progress, &self.snapshot.speeds);
        self.snapshot.error = stats.error;
        for (file, downloaded_bytes) in self.files.iter_mut().zip(stats.file_progress) {
            file.downloaded_bytes = downloaded_bytes.min(file.size_bytes);
        }
        if stats.finished && self.snapshot.completed_at_ms.is_none() {
            self.snapshot.completed_at_ms = Some(unix_time_ms());
        }
        if self.queue_paused {
            self.snapshot.status = DownloadStatus::Queued;
            self.snapshot.speeds = TransferSpeeds::default();
        } else if self.user_paused {
            self.snapshot.status = DownloadStatus::Paused;
            self.snapshot.speeds = TransferSpeeds::default();
        } else if self.policy_paused {
            self.snapshot.status = DownloadStatus::Completed;
            self.snapshot.speeds = TransferSpeeds::default();
        }
        let changed = self.snapshot != before;
        if changed {
            self.snapshot.updated_at_ms = unix_time_ms();
        }
        changed
    }

    fn effective_seeding_policy(&self, default: SeedingPolicy) -> SeedingPolicy {
        self.seeding_policy_override.unwrap_or(default)
    }

    fn refresh_effective_policy(&mut self, default: SeedingPolicy) {
        if self.seeding_policy_override.is_none() {
            self.auto_paused = false;
            self.policy_paused = false;
        }
        self.snapshot.seeding_policy = self.effective_seeding_policy(default);
        self.snapshot.uses_default_seeding_policy = self.seeding_policy_override.is_none();
    }
}

fn pending_status(source: DownloadSourceKind) -> DownloadStatus {
    match source {
        DownloadSourceKind::TorrentFile => DownloadStatus::Queued,
        DownloadSourceKind::Magnet => DownloadStatus::FetchingMetadata,
    }
}

fn status_from_backend(state: BackendState, stop_seeding: bool) -> DownloadStatus {
    match state {
        BackendState::FetchingMetadata => DownloadStatus::FetchingMetadata,
        BackendState::Downloading => DownloadStatus::Downloading,
        BackendState::Paused => DownloadStatus::Paused,
        BackendState::Completed if stop_seeding => DownloadStatus::Completed,
        BackendState::Completed => DownloadStatus::Seeding,
        BackendState::Error => DownloadStatus::Error,
    }
}

fn effective_default_seeding_policy(config: &EngineConfig) -> SeedingPolicy {
    if config.stop_seeding_when_complete {
        SeedingPolicy::Disabled
    } else {
        config.default_seeding_policy
    }
}

fn seeding_limit_reached(
    entry: &DownloadEntry,
    stats: &BackendStats,
    default_policy: SeedingPolicy,
) -> bool {
    if !stats.finished {
        return false;
    }
    match entry.effective_seeding_policy(default_policy) {
        SeedingPolicy::Disabled => true,
        SeedingPolicy::Unlimited => false,
        SeedingPolicy::Ratio { ratio } => {
            stats.downloaded_bytes > 0
                && stats.uploaded_bytes as f64 / stats.downloaded_bytes as f64 >= ratio
        }
        SeedingPolicy::Time { minutes } => entry.snapshot.completed_at_ms.is_some_and(|completed| {
            unix_time_ms().saturating_sub(completed) >= u64::from(minutes) * 60_000
        }),
    }
}

fn validate_runtime_settings(settings: EngineRuntimeSettings) -> Result<(), EngineError> {
    if settings.max_active_downloads == 0 || settings.max_active_seeds == 0 {
        return Err(EngineError::InvalidRequest(
            "active download and seed limits must be greater than zero".into(),
        ));
    }
    let request = AddRequest {
        source: DownloadSource::TorrentBytes(vec![1]),
        source_kind_override: None,
        download_dir: None,
        display_name: None,
        start_paused: false,
        collision_policy: CollisionPolicy::Reject,
        selected_files: None,
        rate_limits: settings.global_rate_limits,
        seeding_policy: Some(settings.default_seeding_policy),
    };
    validate_torrent_options(&request)
}

fn calculate_eta(progress: &TransferProgress, speeds: &TransferSpeeds) -> Option<Eta> {
    if progress.total_bytes == 0
        || progress.downloaded_bytes >= progress.total_bytes
        || speeds.download_bytes_per_second == 0
    {
        return None;
    }
    Some(Eta {
        seconds_remaining: (progress.total_bytes - progress.downloaded_bytes)
            .div_ceil(speeds.download_bytes_per_second),
    })
}

fn make_engine_snapshot(
    downloads: &HashMap<DownloadId, DownloadEntry>,
    revision: u64,
) -> EngineSnapshot {
    let mut items: Vec<DownloadSnapshot> = downloads
        .values()
        .map(|entry| entry.snapshot.clone())
        .collect();
    items.sort_by(|left, right| {
        left.queue_position
            .cmp(&right.queue_position)
            .then_with(|| left.id.cmp(&right.id))
    });
    let aggregate = AggregateStats {
        download_bytes_per_second: items.iter().fold(0_u64, |total, item| {
            total.saturating_add(item.speeds.download_bytes_per_second)
        }),
        upload_bytes_per_second: items.iter().fold(0_u64, |total, item| {
            total.saturating_add(item.speeds.upload_bytes_per_second)
        }),
        peers_connected: items.iter().fold(0_u32, |total, item| {
            total.saturating_add(item.peers.connected)
        }),
        active_downloads: items
            .iter()
            .filter(|item| {
                matches!(
                    item.status,
                    DownloadStatus::FetchingMetadata
                        | DownloadStatus::Queued
                        | DownloadStatus::Checking
                        | DownloadStatus::Downloading
                        | DownloadStatus::Seeding
                )
            })
            .count(),
    };
    EngineSnapshot {
        revision,
        downloads: items,
        aggregate,
    }
}

fn prepare_add(config: &EngineConfig, request: AddRequest) -> Result<PreparedAdd, EngineError> {
    validate_source(&request.source, config.max_torrent_bytes)?;
    validate_torrent_options(&request)?;
    let requested_path = request
        .download_dir
        .clone()
        .unwrap_or_else(|| config.default_download_dir.clone());
    let save_path = validate_destination(config, &requested_path)?;
    let display_override = request
        .display_name
        .as_deref()
        .map(validate_display_name)
        .transpose()?;
    let source_kind_override = request.source_kind_override;
    let selected_files = request.selected_files.clone();
    let rate_limits = request.rate_limits;
    match request.source {
        DownloadSource::TorrentBytes(bytes) => {
            let mut inspected = inspect_torrent(&bytes).map_err(EngineError::InvalidRequest)?;
            apply_selected_files(&mut inspected.files, selected_files.as_deref())?;
            Ok(PreparedAdd {
                source: DownloadSource::TorrentBytes(bytes),
                source_kind: source_kind_override.unwrap_or(DownloadSourceKind::TorrentFile),
                info_hash: inspected.info_hash,
                display_name: display_override.unwrap_or(inspected.name),
                save_path,
                start_paused: request.start_paused,
                initial_files: inspected.files,
                expected_total_bytes: Some(inspected.total_bytes),
                initial_peers: Vec::new(),
                collision_policy: request.collision_policy,
                selected_files,
                rate_limits,
            })
        }
        DownloadSource::Magnet(uri) => {
            if uri.len() > 16 * 1024 {
                return Err(EngineError::InvalidRequest(
                    "magnet URI exceeds the 16 KiB limit".into(),
                ));
            }
            let magnet = Magnet::parse(&uri).map_err(|error| {
                EngineError::InvalidRequest(format!("invalid magnet URI: {error}"))
            })?;
            let info_hash = hex_info_hash(&magnet.info_hash);
            let display_name = display_override
                .or(magnet.display_name)
                .unwrap_or_else(|| format!("Magnet {}", &info_hash[..12]));
            Ok(PreparedAdd {
                source: DownloadSource::Magnet(uri),
                source_kind: DownloadSourceKind::Magnet,
                info_hash,
                display_name,
                save_path,
                start_paused: request.start_paused,
                initial_files: Vec::new(),
                expected_total_bytes: None,
                initial_peers: magnet.peers,
                collision_policy: request.collision_policy,
                selected_files,
                rate_limits,
            })
        }
    }
}

fn validate_source(source: &DownloadSource, max_torrent_bytes: usize) -> Result<(), EngineError> {
    match source {
        DownloadSource::TorrentBytes(bytes) => {
            if bytes.is_empty() {
                return Err(EngineError::InvalidRequest(
                    "torrent data cannot be empty".into(),
                ));
            }
            if bytes.len() > max_torrent_bytes {
                return Err(EngineError::InvalidRequest(format!(
                    "torrent data exceeds the {max_torrent_bytes} byte limit"
                )));
            }
        }
        DownloadSource::Magnet(uri) => {
            if uri.len() > 16 * 1024 {
                return Err(EngineError::InvalidRequest(
                    "magnet URI exceeds the 16 KiB limit".into(),
                ));
            }
            Magnet::parse(uri).map_err(|error| {
                EngineError::InvalidRequest(format!("invalid magnet URI: {error}"))
            })?;
        }
    }
    Ok(())
}

fn validate_torrent_options(request: &AddRequest) -> Result<(), EngineError> {
    for (label, rate) in [
        ("torrent download limit", request.rate_limits.download_limit_kbps),
        ("torrent upload limit", request.rate_limits.upload_limit_kbps),
    ] {
        if rate.is_some_and(|value| value == 0 || value > crate::config::MAX_RATE_LIMIT_KBPS) {
            return Err(EngineError::InvalidRequest(format!(
                "{label} must be between 1 and {} kbps, or inherit the global limit",
                crate::config::MAX_RATE_LIMIT_KBPS
            )));
        }
    }
    match request.seeding_policy {
        Some(SeedingPolicy::Ratio { ratio })
            if !ratio.is_finite() || !(0.1..=1000.0).contains(&ratio) =>
        {
            Err(EngineError::InvalidRequest(
                "the seeding ratio must be between 0.1 and 1000".into(),
            ))
        }
        Some(SeedingPolicy::Time { minutes }) if !(1..=525_600).contains(&minutes) => {
            Err(EngineError::InvalidRequest(
                "the seeding time limit must be between 1 minute and 1 year".into(),
            ))
        }
        _ => Ok(()),
    }
}

fn apply_selected_files(
    files: &mut [DownloadFile],
    selected_files: Option<&[usize]>,
) -> Result<(), EngineError> {
    let Some(selected_files) = selected_files else {
        return Ok(());
    };
    if selected_files.is_empty() {
        return Err(EngineError::InvalidRequest(
            "at least one torrent file must be selected".into(),
        ));
    }
    let selected: std::collections::HashSet<usize> = selected_files.iter().copied().collect();
    if selected.len() != selected_files.len() {
        return Err(EngineError::InvalidRequest(
            "selected file indices cannot contain duplicates".into(),
        ));
    }
    if selected.iter().any(|index| *index >= files.len()) {
        return Err(EngineError::InvalidRequest(
            "selected file index is outside the torrent file list".into(),
        ));
    }
    for file in files {
        file.selected = selected.contains(&file.index);
    }
    Ok(())
}

fn validate_destination(config: &EngineConfig, requested: &Path) -> Result<PathBuf, EngineError> {
    if requested.as_os_str().is_empty() {
        return Err(EngineError::InvalidRequest(
            "download directory cannot be empty".into(),
        ));
    }
    if !requested.is_absolute() {
        return Err(EngineError::InvalidRequest(
            "download directory must be an absolute path".into(),
        ));
    }
    let destination = lexical_absolute(requested).map_err(EngineError::InvalidRequest)?;
    let state = lexical_absolute(&config.state_dir).map_err(|error| {
        EngineError::InvalidConfig(format!("state directory is invalid: {error}"))
    })?;
    if paths_overlap(&destination, &state) {
        return Err(EngineError::InvalidRequest(
            "download directory cannot overlap BitQuarry state storage".into(),
        ));
    }
    reject_reparse_ancestors(&destination)?;
    let canonical_destination = canonicalize_allow_missing(&destination)?;
    let canonical_state = canonicalize_allow_missing(&state)?;
    if paths_overlap(&canonical_destination, &canonical_state) {
        return Err(EngineError::InvalidRequest(
            "download directory resolves into BitQuarry state storage".into(),
        ));
    }
    Ok(canonical_destination)
}

fn lexical_absolute(path: &Path) -> Result<PathBuf, String> {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|error| format!("cannot resolve current directory: {error}"))?
            .join(path)
    };
    let mut normalized = PathBuf::new();
    let mut normal_components = 0_usize;
    for component in absolute.components() {
        match component {
            Component::Prefix(_) | Component::RootDir => {
                normalized.push(component.as_os_str());
            }
            Component::CurDir => {}
            Component::ParentDir => {
                if normal_components == 0 {
                    return Err("path escapes its filesystem root".into());
                }
                normalized.pop();
                normal_components -= 1;
            }
            Component::Normal(value) => {
                normalized.push(value);
                normal_components += 1;
            }
        }
    }
    Ok(normalized)
}

fn canonicalize_allow_missing(path: &Path) -> Result<PathBuf, EngineError> {
    let mut existing = path;
    while !existing.exists() {
        existing = existing.parent().ok_or_else(|| {
            EngineError::InvalidRequest(
                "download directory has no accessible existing ancestor".into(),
            )
        })?;
    }
    let canonical = fs::canonicalize(existing).map_err(|error| {
        EngineError::InvalidRequest(format!(
            "cannot validate the download directory ancestor: {error}"
        ))
    })?;
    let missing = path
        .strip_prefix(existing)
        .map_err(|_| EngineError::InvalidRequest("cannot resolve the download directory".into()))?;
    lexical_absolute(&canonical.join(missing)).map_err(EngineError::InvalidRequest)
}

fn reject_reparse_ancestors(path: &Path) -> Result<(), EngineError> {
    let mut current = Some(path);
    while let Some(candidate) = current {
        match fs::symlink_metadata(candidate) {
            Ok(metadata) => {
                if metadata.file_type().is_symlink() || metadata_is_reparse_point(&metadata) {
                    return Err(EngineError::InvalidRequest(
                        "download directory cannot traverse links or reparse points".into(),
                    ));
                }
                if !metadata.is_dir() {
                    return Err(EngineError::InvalidRequest(
                        "download directory has a non-directory ancestor".into(),
                    ));
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(EngineError::InvalidRequest(format!(
                    "cannot validate the download directory: {error}"
                )));
            }
        }
        current = candidate.parent();
    }
    Ok(())
}

#[cfg(windows)]
fn metadata_is_reparse_point(metadata: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;

    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
    metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(not(windows))]
fn metadata_is_reparse_point(_metadata: &fs::Metadata) -> bool {
    false
}

#[cfg(windows)]
fn path_is_within(child: &Path, parent: &Path) -> bool {
    let child = child
        .to_string_lossy()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_lowercase();
    let parent = parent
        .to_string_lossy()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_lowercase();
    child == parent
        || child
            .strip_prefix(&parent)
            .is_some_and(|remainder| remainder.starts_with('\\'))
}

#[cfg(not(windows))]
fn path_is_within(child: &Path, parent: &Path) -> bool {
    child.starts_with(parent)
}

fn paths_overlap(left: &Path, right: &Path) -> bool {
    path_is_within(left, right) || path_is_within(right, left)
}

fn delete_download_data(root: &Path, files: &[DownloadFile]) -> Result<(), String> {
    let root_metadata = match fs::symlink_metadata(root) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(format!("cannot inspect the download root: {error}")),
    };
    if !root_metadata.is_dir()
        || root_metadata.file_type().is_symlink()
        || metadata_is_reparse_point(&root_metadata)
    {
        return Err("the download root is not a safe regular directory".into());
    }
    let canonical_root = fs::canonicalize(root)
        .map_err(|error| format!("cannot resolve the download root: {error}"))?;
    let mut targets = Vec::new();
    let mut directories = std::collections::HashSet::new();

    for file in files.iter().filter(|file| file.selected) {
        let relative = Path::new(&file.path);
        if relative.is_absolute()
            || relative
                .components()
                .any(|component| !matches!(component, Component::Normal(_)))
        {
            return Err(format!("refusing unsafe torrent path {:?}", file.path));
        }
        let target = root.join(relative);
        if !path_is_within(&target, root) {
            return Err(format!("refusing path outside the download root: {:?}", file.path));
        }
        let mut current = target.parent();
        while let Some(directory) = current {
            if directory == root {
                break;
            }
            match fs::symlink_metadata(directory) {
                Ok(metadata)
                    if !metadata.is_dir()
                        || metadata.file_type().is_symlink()
                        || metadata_is_reparse_point(&metadata) =>
                {
                    return Err(format!(
                        "refusing linked or non-directory torrent path '{}'",
                        directory.display()
                    ));
                }
                Ok(_) => {
                    let canonical = fs::canonicalize(directory).map_err(|error| {
                        format!("cannot resolve torrent directory '{}': {error}", directory.display())
                    })?;
                    if !path_is_within(&canonical, &canonical_root) {
                        return Err("refusing a torrent directory outside the download root".into());
                    }
                    directories.insert(directory.to_path_buf());
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => {
                    return Err(format!(
                        "cannot inspect torrent directory '{}': {error}",
                        directory.display()
                    ));
                }
            }
            current = directory.parent();
        }
        match fs::symlink_metadata(&target) {
            Ok(metadata)
                if !metadata.is_file()
                    || metadata.file_type().is_symlink()
                    || metadata_is_reparse_point(&metadata) =>
            {
                return Err(format!(
                    "refusing linked or non-file torrent path '{}'",
                    target.display()
                ));
            }
            Ok(_) => targets.push(target),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(format!(
                    "cannot inspect torrent file '{}': {error}",
                    target.display()
                ));
            }
        }
    }

    for target in targets {
        fs::remove_file(&target)
            .map_err(|error| format!("cannot permanently delete '{}': {error}", target.display()))?;
    }
    let mut directories: Vec<PathBuf> = directories.into_iter().collect();
    directories.sort_by_key(|path| std::cmp::Reverse(path.components().count()));
    for directory in directories {
        match fs::remove_dir(&directory) {
            Ok(()) => {}
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::DirectoryNotEmpty | std::io::ErrorKind::NotFound
                ) => {}
            Err(error) => {
                return Err(format!(
                    "cannot remove empty torrent directory '{}': {error}",
                    directory.display()
                ));
            }
        }
    }
    Ok(())
}

fn validate_display_name(value: &str) -> Result<String, EngineError> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(EngineError::InvalidRequest(
            "display name cannot be empty".into(),
        ));
    }
    if trimmed.chars().count() > 255 {
        return Err(EngineError::InvalidRequest(
            "display name cannot exceed 255 characters".into(),
        ));
    }
    if trimmed.chars().any(char::is_control) {
        return Err(EngineError::InvalidRequest(
            "display name cannot contain control characters".into(),
        ));
    }
    Ok(trimmed.to_owned())
}

fn failure_from_backend(error: BackendAddError) -> DownloadFailure {
    match error {
        BackendAddError::DestinationConflict(conflict) => {
            DownloadFailure::DestinationConflict { conflict }
        }
        BackendAddError::Duplicate(id) => DownloadFailure::Backend {
            message: format!("that torrent is already managed as download {id}"),
        },
        BackendAddError::Other(message) => DownloadFailure::Backend { message },
    }
}

fn duration_seconds_ceil(duration: Duration) -> u64 {
    duration
        .as_secs()
        .saturating_add(u64::from(duration.subsec_nanos() != 0))
}

fn hex_info_hash(hash: &[u8; 20]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut output = String::with_capacity(40);
    for byte in hash {
        output.push(char::from(HEX[usize::from(byte >> 4)]));
        output.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    output
}

fn unix_time_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or(Duration::ZERO)
        .as_millis()
        .try_into()
        .unwrap_or(u64::MAX)
}

#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct QueueMetadata {
    #[serde(default = "queue_metadata_version")]
    version: u32,
    #[serde(default)]
    entries: BTreeMap<String, QueueMetadataEntry>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct QueueMetadataEntry {
    source: DownloadSourceKind,
    display_name: String,
    added_at_ms: u64,
    #[serde(default)]
    queue_position: usize,
    #[serde(default)]
    seeding_policy: Option<SeedingPolicy>,
    #[serde(default)]
    rate_limits: TorrentRateLimits,
    #[serde(default)]
    user_paused: bool,
    #[serde(default)]
    queue_paused: bool,
}

const fn queue_metadata_version() -> u32 {
    2
}

fn read_queue_metadata(path: &Path) -> Result<QueueMetadata, String> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(QueueMetadata::default());
        }
        Err(error) => return Err(format!("cannot read queue metadata: {error}")),
    };
    let metadata: QueueMetadata = serde_json::from_slice(&bytes)
        .map_err(|error| format!("invalid queue metadata: {error}"))?;
    if !matches!(metadata.version, 1 | 2) {
        return Err("unsupported queue metadata version".into());
    }
    Ok(metadata)
}

fn write_queue_metadata(
    path: &Path,
    downloads: &HashMap<DownloadId, DownloadEntry>,
) -> Result<(), String> {
    let entries = downloads
        .values()
        .map(|entry| {
            (
                entry.snapshot.id.as_str().to_owned(),
                QueueMetadataEntry {
                    source: entry.snapshot.source,
                    display_name: entry.snapshot.display_name.clone(),
                    added_at_ms: entry.snapshot.added_at_ms,
                    queue_position: entry.snapshot.queue_position,
                    seeding_policy: entry.seeding_policy_override,
                    rate_limits: entry.rate_limits,
                    user_paused: entry.user_paused,
                    queue_paused: entry.queue_paused,
                },
            )
        })
        .collect();
    let metadata = QueueMetadata {
        version: queue_metadata_version(),
        entries,
    };
    let bytes = serde_json::to_vec_pretty(&metadata)
        .map_err(|error| format!("cannot encode queue metadata: {error}"))?;
    let parent = path
        .parent()
        .ok_or_else(|| "queue metadata path has no parent".to_owned())?;
    fs::create_dir_all(parent)
        .map_err(|error| format!("cannot create queue metadata directory: {error}"))?;
    let temporary = path.with_extension("json.tmp");
    fs::write(&temporary, bytes)
        .map_err(|error| format!("cannot write queue metadata: {error}"))?;
    if let Err(first_error) = fs::rename(&temporary, path) {
        if path.exists() {
            fs::remove_file(path)
                .map_err(|error| format!("cannot replace queue metadata: {error}"))?;
            fs::rename(&temporary, path)
                .map_err(|error| format!("cannot install queue metadata: {error}"))?;
        } else {
            return Err(format!("cannot install queue metadata: {first_error}"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod v03_tests {
    use super::*;

    fn file(path: &str, selected: bool) -> DownloadFile {
        DownloadFile {
            index: 0,
            name: Path::new(path)
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned(),
            path: path.to_owned(),
            size_bytes: 1,
            downloaded_bytes: 1,
            selected,
        }
    }

    #[test]
    fn permanent_delete_removes_only_selected_files_and_empty_subdirectories() {
        let temp = tempfile::tempdir().expect("temporary downloads");
        let root = temp.path().join("downloads");
        fs::create_dir_all(root.join("torrent").join("empty-after-delete")).unwrap();
        fs::write(
            root.join("torrent").join("empty-after-delete").join("remove.bin"),
            b"remove",
        )
        .unwrap();
        fs::write(root.join("torrent").join("keep.bin"), b"keep").unwrap();

        delete_download_data(
            &root,
            &[
                file("torrent/empty-after-delete/remove.bin", true),
                file("torrent/keep.bin", false),
            ],
        )
        .expect("delete selected data");

        assert!(!root.join("torrent").join("empty-after-delete").exists());
        assert_eq!(fs::read(root.join("torrent").join("keep.bin")).unwrap(), b"keep");
        assert!(root.exists());
    }

    #[test]
    fn permanent_delete_rejects_traversal_before_removing_any_file() {
        let temp = tempfile::tempdir().expect("temporary downloads");
        let root = temp.path().join("downloads");
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("keep.bin"), b"keep").unwrap();

        let error = delete_download_data(
            &root,
            &[file("keep.bin", true), file("../outside.bin", true)],
        )
        .unwrap_err();

        assert!(error.contains("unsafe torrent path"));
        assert_eq!(fs::read(root.join("keep.bin")).unwrap(), b"keep");
    }
}
