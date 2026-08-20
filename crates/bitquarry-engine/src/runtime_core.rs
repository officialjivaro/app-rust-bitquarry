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
    AddRequest, AggregateStats, CollisionPolicy, DownloadFailure, DownloadFile, DownloadFilePage,
    DownloadId, DownloadSnapshot, DownloadSource, DownloadSourceKind, DownloadStatus, EngineConfig,
    EngineError, EngineEvent, EngineSnapshot, Eta, PeerStats, RemoveOptions, TransferProgress,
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
        for mut download in backend.existing().map_err(EngineError::Backend)? {
            let metadata = persisted.entries.get(download.id.as_str());
            if let Some(metadata) = metadata {
                download.source = metadata.source;
                download.name = metadata.display_name.clone();
            }
            let added_at_ms = metadata
                .map(|entry| entry.added_at_ms)
                .unwrap_or_else(unix_time_ms);
            downloads.insert(
                download.id.clone(),
                DownloadEntry::from_backend(
                    download,
                    config.stop_seeding_when_complete,
                    added_at_ms,
                    0,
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
}

impl EngineHandle {
    pub async fn add(&self, request: AddRequest) -> Result<DownloadId, EngineError> {
        self.request(|reply| Command::Add { request, reply }).await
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
        let prepared = prepare_add(&self.config, request.clone())?;
        let id = DownloadId::from_info_hash(&prepared.info_hash);
        if self.downloads.contains_key(&id)
            || self.add_jobs.contains_key(&id)
            || self.cleanup_jobs.contains_key(&id)
        {
            return Err(EngineError::DuplicateDownload(id));
        }
        let generation = self.take_generation();
        let entry = DownloadEntry::pending(&prepared, request, generation);
        let snapshot = entry.snapshot.clone();
        self.downloads.insert(id.clone(), entry);
        let _ = self.event_tx.send(EngineEvent::DownloadAdded(snapshot));
        self.persist_queue_metadata();
        self.publish_snapshot();
        self.spawn_add(id.clone(), generation, prepared);
        Ok(id)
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
        let prepared = prepare_add(&self.config, request.clone())?;
        if prepared.info_hash != id.as_str() {
            return Err(EngineError::InvalidRequest(
                "retry source no longer matches the download identity".into(),
            ));
        }
        let generation = self.take_generation();
        if let Some(entry) = self.downloads.get_mut(id) {
            entry.reset_pending(&prepared, request, generation);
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
                    entry.attach_backend(download, self.config.stop_seeding_when_complete);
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
        let stats = self
            .backend
            .stats(backend_id)
            .map_err(EngineError::Backend)?;
        self.publish_download_stats(id, stats);
        Ok(())
    }

    async fn remove(&mut self, id: &DownloadId, options: RemoveOptions) -> Result<(), EngineError> {
        let (status, backend_id) = self
            .downloads
            .get(id)
            .map(|entry| (entry.snapshot.status, entry.backend_id))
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
                .remove(backend_id, options.delete_data)
                .await
                .map_err(EngineError::Backend)?;
        }
        self.downloads.remove(id);
        let _ = self
            .event_tx
            .send(EngineEvent::DownloadRemoved { id: id.clone() });
        self.persist_queue_metadata();
        self.publish_snapshot();
        Ok(())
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
        let changed = self
            .downloads
            .get_mut(id)
            .is_some_and(|entry| entry.apply_stats(stats, self.config.stop_seeding_when_complete));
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
        for id in ids {
            let Some(entry) = self.downloads.get(&id) else {
                continue;
            };
            let Some(backend_id) = entry.backend_id else {
                continue;
            };
            let should_stop = self.config.stop_seeding_when_complete && !entry.auto_paused;
            match self.backend.stats(backend_id) {
                Ok(stats) => {
                    if should_stop && stats.finished {
                        if stats.state != BackendState::Paused
                            && let Err(error) = self.backend.pause(backend_id).await
                        {
                            changed |= self.mark_backend_error(&id, error);
                            continue;
                        }
                        if let Some(entry) = self.downloads.get_mut(&id) {
                            entry.auto_paused = true;
                        }
                    }
                    if let Some(entry) = self.downloads.get_mut(&id)
                        && entry.apply_stats(stats, self.config.stop_seeding_when_complete)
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
        if changed {
            self.publish_snapshot();
        }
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
    retry_request: Option<AddRequest>,
    generation: u64,
}

impl DownloadEntry {
    fn pending(prepared: &PreparedAdd, request: AddRequest, generation: u64) -> Self {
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
                added_at_ms: now,
                updated_at_ms: now,
                completed_at_ms: None,
                error: None,
            },
            files,
            auto_paused: false,
            retry_request: Some(request),
            generation,
        }
    }

    fn from_backend(
        download: BackendDownload,
        stop_seeding: bool,
        added_at_ms: u64,
        generation: u64,
    ) -> Self {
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
                added_at_ms,
                updated_at_ms: now,
                completed_at_ms: None,
                error: None,
            },
            files,
            auto_paused: false,
            retry_request: None,
            generation,
        };
        entry.apply_stats(download.stats, stop_seeding);
        entry
    }

    fn attach_backend(&mut self, download: BackendDownload, stop_seeding: bool) {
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
        self.apply_stats(stats, stop_seeding);
    }

    fn reset_pending(&mut self, prepared: &PreparedAdd, request: AddRequest, generation: u64) {
        self.backend_id = None;
        self.generation = generation;
        self.retry_request = Some(request);
        self.auto_paused = false;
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
        if self.snapshot.status == DownloadStatus::Completed
            && self.snapshot.completed_at_ms.is_none()
        {
            self.snapshot.completed_at_ms = Some(unix_time_ms());
        }
        let changed = self.snapshot != before;
        if changed {
            self.snapshot.updated_at_ms = unix_time_ms();
        }
        changed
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
        right
            .added_at_ms
            .cmp(&left.added_at_ms)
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
    match request.source {
        DownloadSource::TorrentBytes(bytes) => {
            if bytes.is_empty() {
                return Err(EngineError::InvalidRequest(
                    "torrent data cannot be empty".into(),
                ));
            }
            if bytes.len() > config.max_torrent_bytes {
                return Err(EngineError::InvalidRequest(format!(
                    "torrent data exceeds the {} byte limit",
                    config.max_torrent_bytes
                )));
            }
            let inspected = inspect_torrent(&bytes).map_err(EngineError::InvalidRequest)?;
            Ok(PreparedAdd {
                source: DownloadSource::TorrentBytes(bytes),
                source_kind: DownloadSourceKind::TorrentFile,
                info_hash: inspected.info_hash,
                display_name: display_override.unwrap_or(inspected.name),
                save_path,
                start_paused: request.start_paused,
                initial_files: inspected.files,
                expected_total_bytes: Some(inspected.total_bytes),
                initial_peers: Vec::new(),
                collision_policy: request.collision_policy,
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
            })
        }
    }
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
}

const fn queue_metadata_version() -> u32 {
    1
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
    if metadata.version != queue_metadata_version() {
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
