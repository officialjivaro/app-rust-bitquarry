use std::collections::HashSet;
use std::future::Future;
use std::net::{IpAddr, SocketAddr};
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::Arc;
#[cfg(test)]
use std::sync::Mutex;
use std::time::Duration;

#[cfg(test)]
use std::collections::HashMap;

use bitquarry_protocol::{MagnetPeer, Metainfo};
use librqbit::api::{Api, TorrentIdOrHash};
use librqbit::{
    AddTorrent, AddTorrentOptions, AddTorrentResponse, ConnectionOptions, DhtSessionConfig,
    ListenerMode, ListenerOptions, ManagedTorrent, Session, SessionOptions,
    SessionPersistenceConfig, TorrentStatsState, ValidatedTorrentMetaV1Info,
    dht::DhtPersistenceConfig, limits::LimitsConfig, torrent_from_bytes,
};
use tokio::task::JoinSet;

use crate::{
    AddPreview, CollisionPolicy, DestinationConflict, DownloadFile, DownloadId, DownloadSource,
    DownloadSourceKind, EngineConfig, TorrentRateLimits,
};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) enum BackendId {
    Rqbit(usize),
    #[cfg(test)]
    Simulated(u64),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum BackendState {
    FetchingMetadata,
    Downloading,
    Paused,
    Completed,
    Error,
}

#[derive(Clone, Debug)]
pub(crate) struct BackendStats {
    pub state: BackendState,
    pub finished: bool,
    pub downloaded_bytes: u64,
    pub uploaded_bytes: u64,
    pub total_bytes: u64,
    pub download_speed_bps: u64,
    pub upload_speed_bps: u64,
    pub peers_connected: u32,
    pub seeds_connected: u32,
    pub file_progress: Vec<u64>,
    pub error: Option<String>,
}

#[derive(Clone, Debug)]
pub(crate) struct BackendDownload {
    pub backend_id: BackendId,
    pub id: DownloadId,
    pub info_hash: String,
    pub name: String,
    pub source: DownloadSourceKind,
    pub save_path: PathBuf,
    pub files: Vec<DownloadFile>,
    pub stats: BackendStats,
}

#[derive(Clone, Debug)]
pub(crate) struct PreparedAdd {
    pub source: DownloadSource,
    pub source_kind: DownloadSourceKind,
    pub info_hash: String,
    pub display_name: String,
    pub save_path: PathBuf,
    pub start_paused: bool,
    pub initial_files: Vec<DownloadFile>,
    pub expected_total_bytes: Option<u64>,
    pub initial_peers: Vec<MagnetPeer>,
    pub collision_policy: CollisionPolicy,
    pub selected_files: Option<Vec<usize>>,
    pub rate_limits: TorrentRateLimits,
}

#[derive(Debug)]
pub(crate) struct InspectedTorrent {
    pub info_hash: String,
    pub name: String,
    pub files: Vec<DownloadFile>,
    pub total_bytes: u64,
}

#[derive(Clone)]
pub(crate) enum Backend {
    Rqbit(Arc<RqbitBackend>),
    #[cfg(test)]
    Simulated(Arc<Mutex<SimulatedBackend>>),
}

impl Backend {
    pub(crate) async fn start(config: &EngineConfig) -> Result<Self, String> {
        RqbitBackend::start(config)
            .await
            .map(Arc::new)
            .map(Self::Rqbit)
    }

    #[cfg(test)]
    pub(crate) fn simulated(bytes_per_poll: u64, magnet_size: u64) -> Self {
        Self::Simulated(Arc::new(Mutex::new(SimulatedBackend::new(
            bytes_per_poll,
            magnet_size,
            Duration::ZERO,
        ))))
    }

    #[cfg(test)]
    pub(crate) fn simulated_delayed(
        bytes_per_poll: u64,
        magnet_size: u64,
        add_delay: Duration,
    ) -> Self {
        Self::Simulated(Arc::new(Mutex::new(SimulatedBackend::new(
            bytes_per_poll,
            magnet_size,
            add_delay,
        ))))
    }

    #[cfg(test)]
    pub(crate) fn simulate_restored_source_loss(&self, id: &DownloadId) {
        if let Self::Simulated(backend) = self
            && let Ok(mut backend) = backend.lock()
        {
            for item in backend.items.values_mut() {
                if item.info_hash == id.as_str() {
                    item.source = DownloadSourceKind::TorrentFile;
                }
            }
        }
    }

    pub(crate) fn existing(&self) -> Result<Vec<BackendDownload>, String> {
        match self {
            Self::Rqbit(backend) => backend.existing(),
            #[cfg(test)]
            Self::Simulated(backend) => backend
                .lock()
                .map_err(|_| "simulated backend lock was poisoned".to_owned())
                .map(|backend| backend.existing()),
        }
    }

    pub(crate) async fn add(
        &self,
        prepared: PreparedAdd,
    ) -> Result<BackendDownload, BackendAddError> {
        match self {
            Self::Rqbit(backend) => backend.add(prepared).await,
            #[cfg(test)]
            Self::Simulated(backend) => {
                let delay = backend
                    .lock()
                    .map_err(|_| {
                        BackendAddError::Other("simulated backend lock was poisoned".into())
                    })?
                    .add_delay;
                if !delay.is_zero() {
                    tokio::time::sleep(delay).await;
                }
                backend
                    .lock()
                    .map_err(|_| {
                        BackendAddError::Other("simulated backend lock was poisoned".into())
                    })?
                    .add(prepared)
            }
        }
    }

    pub(crate) async fn inspect(&self, source: DownloadSource) -> Result<AddPreview, String> {
        match self {
            Self::Rqbit(backend) => backend.inspect(source).await,
            #[cfg(test)]
            Self::Simulated(_) => match source {
                DownloadSource::TorrentBytes(bytes) => {
                    preview_from_metainfo(bytes, DownloadSourceKind::TorrentFile)
                }
                DownloadSource::Magnet(_) => {
                    Err("simulated magnet inspection requires real metadata discovery".into())
                }
            },
        }
    }

    pub(crate) fn set_global_rate_limits(&self, limits: TorrentRateLimits) -> Result<(), String> {
        match self {
            Self::Rqbit(backend) => backend.set_global_rate_limits(limits),
            #[cfg(test)]
            Self::Simulated(_) => Ok(()),
        }
    }

    pub(crate) async fn pause(&self, id: BackendId) -> Result<(), String> {
        match self {
            Self::Rqbit(backend) => match id {
                BackendId::Rqbit(id) => backend.pause(id).await,
                #[cfg(test)]
                BackendId::Simulated(_) => {
                    Err("download belongs to a different transfer backend".into())
                }
            },
            #[cfg(test)]
            Self::Simulated(backend) => match id {
                BackendId::Simulated(id) => backend
                    .lock()
                    .map_err(|_| "simulated backend lock was poisoned".to_owned())?
                    .pause(id),
                BackendId::Rqbit(_) => {
                    Err("download belongs to a different transfer backend".into())
                }
            },
        }
    }

    pub(crate) async fn resume(&self, id: BackendId) -> Result<(), String> {
        match self {
            Self::Rqbit(backend) => match id {
                BackendId::Rqbit(id) => backend.resume(id).await,
                #[cfg(test)]
                BackendId::Simulated(_) => {
                    Err("download belongs to a different transfer backend".into())
                }
            },
            #[cfg(test)]
            Self::Simulated(backend) => match id {
                BackendId::Simulated(id) => backend
                    .lock()
                    .map_err(|_| "simulated backend lock was poisoned".to_owned())?
                    .resume(id),
                BackendId::Rqbit(_) => {
                    Err("download belongs to a different transfer backend".into())
                }
            },
        }
    }

    pub(crate) async fn remove(&self, id: BackendId, delete_data: bool) -> Result<(), String> {
        match self {
            Self::Rqbit(backend) => match id {
                BackendId::Rqbit(id) => backend.remove(id, delete_data).await,
                #[cfg(test)]
                BackendId::Simulated(_) => {
                    Err("download belongs to a different transfer backend".into())
                }
            },
            #[cfg(test)]
            Self::Simulated(backend) => match id {
                BackendId::Simulated(id) => backend
                    .lock()
                    .map_err(|_| "simulated backend lock was poisoned".to_owned())?
                    .remove(id),
                BackendId::Rqbit(_) => {
                    Err("download belongs to a different transfer backend".into())
                }
            },
        }
    }

    pub(crate) fn stats(&self, id: BackendId) -> Result<BackendStats, String> {
        match self {
            Self::Rqbit(backend) => match id {
                BackendId::Rqbit(id) => backend.stats(id),
                #[cfg(test)]
                BackendId::Simulated(_) => {
                    Err("download belongs to a different transfer backend".into())
                }
            },
            #[cfg(test)]
            Self::Simulated(backend) => match id {
                BackendId::Simulated(id) => backend
                    .lock()
                    .map_err(|_| "simulated backend lock was poisoned".to_owned())?
                    .stats(id),
                BackendId::Rqbit(_) => {
                    Err("download belongs to a different transfer backend".into())
                }
            },
        }
    }

    pub(crate) async fn cleanup(&self, id: &DownloadId) {
        match self {
            Self::Rqbit(backend) => backend.cleanup(id).await,
            #[cfg(test)]
            Self::Simulated(backend) => {
                if let Ok(mut backend) = backend.lock() {
                    backend.cleanup(id);
                }
            }
        }
    }

    pub(crate) async fn shutdown(&self) {
        match self {
            Self::Rqbit(backend) => backend.shutdown().await,
            #[cfg(test)]
            Self::Simulated(backend) => {
                if let Ok(mut backend) = backend.lock() {
                    backend.shutdown();
                }
            }
        }
    }
}

#[derive(Debug)]
pub(crate) enum BackendAddError {
    Duplicate(DownloadId),
    DestinationConflict(DestinationConflict),
    Other(String),
}

pub(crate) struct RqbitBackend {
    session: Arc<Session>,
    api: Api,
    resolve_peer_hostnames: bool,
}

const DHT_STATE_FILENAME: &str = "dht.json";
const PERSISTENT_DHT_STARTUP_CONTEXT: &str = "error initializing persistent DHT";

fn persistent_dht_state_path(config: &EngineConfig) -> Option<PathBuf> {
    (config.enable_dht && config.resume_on_start).then(|| config.state_dir.join(DHT_STATE_FILENAME))
}

fn session_options(config: &EngineConfig) -> SessionOptions {
    let listen_port = config.listen_port;
    SessionOptions {
        dht: config.enable_dht.then(|| DhtSessionConfig {
            port: listen_port,
            persistence: persistent_dht_state_path(config).map(|config_filename| {
                DhtPersistenceConfig {
                    dump_interval: None,
                    config_filename: Some(config_filename),
                }
            }),
            ..DhtSessionConfig::default()
        }),
        fastresume: config.resume_on_start,
        persistence: config
            .resume_on_start
            .then(|| SessionPersistenceConfig::Json {
                folder: Some(config.state_dir.join("session")),
            }),
        listen: listen_port.map(|port| ListenerOptions {
            mode: ListenerMode::TcpAndUtp,
            listen_addr: ([0, 0, 0, 0], port).into(),
            announce_port: Some(port),
            enable_upnp_port_forwarding: false,
            ipv4_only: true,
            ..ListenerOptions::default()
        }),
        ratelimits: limits_config(config.global_rate_limits),
        connect: Some(ConnectionOptions {
            proxy_url: config.socks_proxy_url.clone(),
            enable_tcp: config.socks_proxy_url.is_none(),
            ..ConnectionOptions::default()
        }),
        disable_local_service_discovery: !config.enable_lsd,
        disable_pex: !config.enable_pex,
        disable_udp_trackers: config.disable_udp_trackers,
        protocol_encryption: config.protocol_encryption,
        blocklist_url: config.blocklist_url.clone(),
        peer_limit: Some(config.peer_limit_per_torrent),
        total_peer_limit: Some(config.peer_limit_total),
        client_name_and_version: Some(format!("BitQuarry {}", env!("CARGO_PKG_VERSION"))),
        ..SessionOptions::default()
    }
}

fn is_persistent_dht_addr_in_use(error: &(dyn std::error::Error + 'static)) -> bool {
    let mut inside_persistent_dht = false;
    let mut cause = Some(error);
    while let Some(current) = cause {
        if current.to_string() == PERSISTENT_DHT_STARTUP_CONTEXT {
            inside_persistent_dht = true;
        } else if inside_persistent_dht
            && current
                .downcast_ref::<std::io::Error>()
                .is_some_and(|io_error| io_error.kind() == std::io::ErrorKind::AddrInUse)
        {
            return true;
        }
        cause = current.source();
    }
    false
}

async fn start_with_dht_recovery<T, E, Start, StartFuture, Recoverable>(
    dht_state_path: Option<&Path>,
    mut start: Start,
    is_recoverable: Recoverable,
) -> Result<T, String>
where
    E: std::fmt::Display,
    Start: FnMut() -> StartFuture,
    StartFuture: Future<Output = Result<T, E>>,
    Recoverable: Fn(&E) -> bool,
{
    match start().await {
        Ok(value) => return Ok(value),
        Err(error) => {
            let Some(path) = dht_state_path.filter(|_| is_recoverable(&error)) else {
                return Err(format!("cannot start librqbit: {error:#}"));
            };

            match tokio::fs::remove_file(path).await {
                Ok(()) => {}
                Err(remove_error) if remove_error.kind() == std::io::ErrorKind::NotFound => {}
                Err(remove_error) => {
                    return Err(format!(
                        "cannot reset persistent DHT state after an address conflict: {remove_error}"
                    ));
                }
            }
        }
    }

    start().await.map_err(|error| {
        format!("cannot start librqbit after resetting persistent DHT state: {error:#}")
    })
}

impl RqbitBackend {
    async fn start(config: &EngineConfig) -> Result<Self, String> {
        tokio::fs::create_dir_all(&config.default_download_dir)
            .await
            .map_err(|error| format!("cannot create the default download directory: {error}"))?;
        tokio::fs::create_dir_all(&config.state_dir)
            .await
            .map_err(|error| format!("cannot create the engine state directory: {error}"))?;

        if config.resume_on_start {
            tokio::fs::create_dir_all(config.state_dir.join("session"))
                .await
                .map_err(|error| format!("cannot create the resume-state directory: {error}"))?;
        }

        let dht_state_path = persistent_dht_state_path(config);
        let session = start_with_dht_recovery(
            dht_state_path.as_deref(),
            || Session::new_with_opts(config.default_download_dir.clone(), session_options(config)),
            |error| is_persistent_dht_addr_in_use(error.as_ref()),
        )
        .await?;
        let api = Api::new(session.clone(), None);
        Ok(Self {
            session,
            api,
            resolve_peer_hostnames: config.socks_proxy_url.is_none(),
        })
    }

    fn existing(&self) -> Result<Vec<BackendDownload>, String> {
        let handles: Vec<(usize, Arc<ManagedTorrent>)> = self
            .session
            .with_torrents(|torrents| torrents.map(|(id, handle)| (id, handle.clone())).collect());
        handles
            .into_iter()
            .map(|(id, handle)| self.describe(id, handle, DownloadSourceKind::TorrentFile, None))
            .collect()
    }

    async fn inspect(&self, source: DownloadSource) -> Result<AddPreview, String> {
        match source {
            DownloadSource::TorrentBytes(bytes) => {
                preview_from_metainfo(bytes, DownloadSourceKind::TorrentFile)
            }
            DownloadSource::Magnet(uri) => {
                let magnet = bitquarry_protocol::Magnet::parse(&uri)
                    .map_err(|error| format!("invalid magnet URI: {error}"))?;
                let magnet_trackers = magnet.trackers.clone();
                let initial_peers =
                    resolve_initial_peers(&magnet.peers, self.resolve_peer_hostnames).await;
                let response = self
                    .session
                    .add_torrent(
                        AddTorrent::from_url(uri),
                        Some(AddTorrentOptions {
                            list_only: true,
                            initial_peers: (!initial_peers.is_empty()).then_some(initial_peers),
                            ..AddTorrentOptions::default()
                        }),
                    )
                    .await
                    .map_err(|error| format!("cannot resolve magnet metadata: {error:#}"))?;
                let listed = match response {
                    AddTorrentResponse::ListOnly(listed) => listed,
                    AddTorrentResponse::AlreadyManaged(_, handle) => {
                        return Err(format!(
                            "that torrent is already managed as download {}",
                            handle.info_hash().as_string()
                        ));
                    }
                    AddTorrentResponse::Added(id, _) => {
                        let _ = self.session.delete(TorrentIdOrHash::Id(id), false).await;
                        return Err("librqbit unexpectedly started a list-only torrent".into());
                    }
                };
                let bytes = listed.torrent_bytes.to_vec();
                let mut preview = preview_from_metainfo(bytes, DownloadSourceKind::Magnet)?;
                preview.trackers =
                    display_tracker_origins(preview.trackers.iter().chain(magnet_trackers.iter()));
                if listed.info_hash.as_string() != preview.info_hash {
                    return Err("resolved magnet metadata has a different info hash".into());
                }
                let inspected = inspect_torrent(&preview.metainfo_bytes)?;
                validate_listed_consistency(&listed.info, &inspected)
                    .map_err(backend_add_error_message)?;
                Ok(preview)
            }
        }
    }

    fn set_global_rate_limits(&self, limits: TorrentRateLimits) -> Result<(), String> {
        let limits = limits_config(limits);
        self.session
            .ratelimits
            .set_download_bps(limits.download_bps);
        self.session.ratelimits.set_upload_bps(limits.upload_bps);
        Ok(())
    }

    async fn add(&self, mut prepared: PreparedAdd) -> Result<BackendDownload, BackendAddError> {
        let output_folder = prepared
            .save_path
            .to_str()
            .ok_or_else(|| {
                BackendAddError::Other("download directory is not valid Unicode".into())
            })?
            .to_owned();
        let mut initial_peers =
            resolve_initial_peers(&prepared.initial_peers, self.resolve_peer_hostnames).await;

        let inspected = if let DownloadSource::Magnet(uri) = &prepared.source {
            let response = self
                .session
                .add_torrent(
                    AddTorrent::from_url(uri.clone()),
                    Some(AddTorrentOptions {
                        list_only: true,
                        output_folder: Some(output_folder.clone()),
                        initial_peers: (!initial_peers.is_empty()).then_some(initial_peers.clone()),
                        ..AddTorrentOptions::default()
                    }),
                )
                .await
                .map_err(|error| {
                    BackendAddError::Other(format!("cannot resolve magnet metadata: {error:#}"))
                })?;
            let listed = match response {
                AddTorrentResponse::ListOnly(listed) => listed,
                AddTorrentResponse::AlreadyManaged(_, handle) => {
                    return Err(BackendAddError::Duplicate(DownloadId::from_info_hash(
                        handle.info_hash().as_string(),
                    )));
                }
                AddTorrentResponse::Added(id, _) => {
                    let _ = self.session.delete(TorrentIdOrHash::Id(id), false).await;
                    return Err(BackendAddError::Other(
                        "librqbit unexpectedly started a list-only torrent".into(),
                    ));
                }
            };
            initial_peers.extend(listed.seen_peers);
            initial_peers.sort_unstable();
            initial_peers.dedup();
            initial_peers.truncate(MAX_INITIAL_PEERS);
            let resolved_hash = listed.info_hash.as_string();
            if resolved_hash != prepared.info_hash {
                return Err(BackendAddError::Other(
                    "resolved magnet metadata has a different info hash".into(),
                ));
            }
            let bytes = listed.torrent_bytes.to_vec();
            let inspected = inspect_torrent(&bytes).map_err(BackendAddError::Other)?;
            validate_listed_consistency(&listed.info, &inspected)?;
            prepared.source = DownloadSource::TorrentBytes(bytes);
            inspected
        } else {
            let DownloadSource::TorrentBytes(bytes) = &prepared.source else {
                return Err(BackendAddError::Other(
                    "torrent source changed while preparing the add".into(),
                ));
            };
            inspect_torrent(bytes).map_err(BackendAddError::Other)?
        };

        if inspected.info_hash != prepared.info_hash {
            return Err(BackendAddError::Other(
                "validated torrent info hash does not match the prepared request".into(),
            ));
        }
        prepared.initial_files = inspected.files;
        apply_file_selection(
            &mut prepared.initial_files,
            prepared.selected_files.as_deref(),
        )?;
        prepared.expected_total_bytes = Some(inspected.total_bytes);

        preflight_destination(
            &prepared.save_path,
            &prepared.initial_files,
            prepared.collision_policy,
        )?;

        let source = match prepared.source {
            DownloadSource::TorrentBytes(bytes) => AddTorrent::from_bytes(bytes),
            DownloadSource::Magnet(_) => {
                return Err(BackendAddError::Other(
                    "magnet metadata was not resolved before starting the download".into(),
                ));
            }
        };
        let options = AddTorrentOptions {
            paused: prepared.start_paused,
            only_files: prepared.selected_files,
            overwrite: prepared.collision_policy == CollisionPolicy::ReuseAndVerify,
            output_folder: Some(output_folder),
            initial_peers: (!initial_peers.is_empty()).then_some(initial_peers),
            ratelimits: limits_config(prepared.rate_limits),
            ..AddTorrentOptions::default()
        };
        let response = self
            .session
            .add_torrent(source, Some(options))
            .await
            .map_err(|error| BackendAddError::Other(format!("cannot add torrent: {error:#}")))?;

        match response {
            AddTorrentResponse::Added(id, handle) => {
                let described = self.describe(
                    id,
                    handle,
                    prepared.source_kind,
                    Some(prepared.display_name),
                );
                cleanup_failed_added(described, async {
                    self.session
                        .delete(TorrentIdOrHash::Id(id), false)
                        .await
                        .map_err(|error| format!("cannot remove torrent {id}: {error:#}"))
                })
                .await
            }
            AddTorrentResponse::AlreadyManaged(_, handle) => Err(BackendAddError::Duplicate(
                DownloadId::from_info_hash(handle.info_hash().as_string()),
            )),
            AddTorrentResponse::ListOnly(_) => Err(BackendAddError::Other(
                "librqbit unexpectedly returned list-only metadata".into(),
            )),
        }
    }

    fn describe(
        &self,
        id: usize,
        handle: Arc<ManagedTorrent>,
        source: DownloadSourceKind,
        display_name: Option<String>,
    ) -> Result<BackendDownload, String> {
        let details = self
            .api
            .api_torrent_details(TorrentIdOrHash::Id(id))
            .map_err(|error| format!("cannot read torrent details: {error}"))?;
        let stats = stats_from_handle(&handle);
        let files = details
            .files
            .unwrap_or_default()
            .into_iter()
            .enumerate()
            .map(|(index, file)| {
                let downloaded_bytes = stats.file_progress.get(index).copied().unwrap_or(0);
                DownloadFile {
                    index,
                    name: file.name,
                    path: file.components.join("/"),
                    size_bytes: file.length,
                    downloaded_bytes,
                    selected: file.included,
                }
            })
            .collect();
        let info_hash = handle.info_hash().as_string();
        Ok(BackendDownload {
            backend_id: BackendId::Rqbit(id),
            id: DownloadId::from_info_hash(&info_hash),
            info_hash,
            name: display_name
                .or(details.name)
                .or_else(|| handle.name())
                .unwrap_or_else(|| "Fetching metadata".into()),
            source,
            save_path: PathBuf::from(details.output_folder),
            files,
            stats,
        })
    }

    fn handle(&self, id: usize) -> Result<Arc<ManagedTorrent>, String> {
        self.session
            .get(TorrentIdOrHash::Id(id))
            .ok_or_else(|| format!("librqbit download {id} was not found"))
    }

    async fn pause(&self, id: usize) -> Result<(), String> {
        let handle = self.handle(id)?;
        self.session
            .pause(&handle)
            .await
            .map_err(|error| format!("cannot pause torrent: {error:#}"))
    }

    async fn resume(&self, id: usize) -> Result<(), String> {
        let handle = self.handle(id)?;
        self.session
            .unpause(&handle)
            .await
            .map_err(|error| format!("cannot resume torrent: {error:#}"))
    }

    async fn remove(&self, id: usize, delete_data: bool) -> Result<(), String> {
        self.session
            .delete(TorrentIdOrHash::Id(id), delete_data)
            .await
            .map_err(|error| format!("cannot remove torrent: {error:#}"))
    }

    async fn cleanup(&self, download_id: &DownloadId) {
        let backend_id = self.session.with_torrents(|torrents| {
            let mut found = None;
            for (id, handle) in torrents {
                if handle.info_hash().as_string() == download_id.as_str() {
                    found = Some(id);
                    break;
                }
            }
            found
        });
        if let Some(id) = backend_id {
            let _ = self.session.delete(TorrentIdOrHash::Id(id), false).await;
        }
    }

    fn stats(&self, id: usize) -> Result<BackendStats, String> {
        self.handle(id).map(|handle| stats_from_handle(&handle))
    }

    async fn shutdown(&self) {
        self.session.stop().await;
    }
}

fn preview_from_metainfo(
    metainfo_bytes: Vec<u8>,
    source_kind: DownloadSourceKind,
) -> Result<AddPreview, String> {
    let metainfo = Metainfo::from_bytes(&metainfo_bytes)
        .map_err(|error| format!("BitQuarry metainfo validation failed: {error}"))?;
    let trackers = display_tracker_origins(metainfo.tracker_tiers.iter().flatten());
    let inspected = inspect_torrent(&metainfo_bytes)?;
    Ok(AddPreview {
        info_hash: inspected.info_hash,
        name: inspected.name,
        source_kind,
        files: inspected.files,
        total_bytes: inspected.total_bytes,
        trackers,
        metainfo_bytes,
    })
}

fn display_tracker_origins<'a>(trackers: impl IntoIterator<Item = &'a String>) -> Vec<String> {
    const MAX_DISPLAY_TRACKERS: usize = 20;
    let mut seen = HashSet::new();
    trackers
        .into_iter()
        .filter_map(|tracker| {
            let parsed = url::Url::parse(tracker).ok()?;
            if !matches!(parsed.scheme(), "http" | "https" | "udp") {
                return None;
            }
            let host = parsed.host_str()?;
            let origin = match parsed.port() {
                Some(port) => format!("{}://{host}:{port}", parsed.scheme()),
                None => format!("{}://{host}", parsed.scheme()),
            };
            seen.insert(origin.clone()).then_some(origin)
        })
        .take(MAX_DISPLAY_TRACKERS)
        .collect()
}

fn apply_file_selection(
    files: &mut [DownloadFile],
    selected_files: Option<&[usize]>,
) -> Result<(), BackendAddError> {
    let Some(selected_files) = selected_files else {
        return Ok(());
    };
    if selected_files.is_empty() {
        return Err(BackendAddError::Other(
            "at least one torrent file must be selected".into(),
        ));
    }
    let selected: HashSet<usize> = selected_files.iter().copied().collect();
    if selected.len() != selected_files.len() {
        return Err(BackendAddError::Other(
            "selected file indices cannot contain duplicates".into(),
        ));
    }
    if selected.iter().any(|index| *index >= files.len()) {
        return Err(BackendAddError::Other(
            "selected file index is outside the torrent file list".into(),
        ));
    }
    for file in files {
        file.selected = selected.contains(&file.index);
    }
    Ok(())
}

fn limits_config(limits: TorrentRateLimits) -> LimitsConfig {
    LimitsConfig {
        download_bps: kbps_to_bytes_per_second(limits.download_limit_kbps),
        upload_bps: kbps_to_bytes_per_second(limits.upload_limit_kbps),
    }
}

fn kbps_to_bytes_per_second(rate_kbps: Option<u32>) -> Option<NonZeroU32> {
    let rate = u64::from(rate_kbps?);
    let bytes_per_second = rate.saturating_mul(1_000).div_ceil(8);
    NonZeroU32::new(bytes_per_second.min(u64::from(u32::MAX)) as u32)
}

fn validate_listed_consistency<BufType: AsRef<[u8]>>(
    info: &ValidatedTorrentMetaV1Info<BufType>,
    inspected: &InspectedTorrent,
) -> Result<(), BackendAddError> {
    let (files, total) = files_from_info(info)?;
    let name = torrent_name(info).map_err(BackendAddError::Other)?;
    if name != inspected.name
        || total != inspected.total_bytes
        || !files_match_on_disk(&files, &inspected.files)
    {
        return Err(BackendAddError::Other(
            "magnet-resolved metadata is inconsistent with its .torrent bytes".into(),
        ));
    }
    Ok(())
}

pub(crate) fn inspect_torrent(bytes: &[u8]) -> Result<InspectedTorrent, String> {
    let metainfo = Metainfo::from_bytes(bytes)
        .map_err(|error| format!("BitQuarry metainfo validation failed: {error}"))?;
    let torrent = torrent_from_bytes(bytes)
        .map_err(|error| format!("invalid .torrent metadata: {error:#}"))?;
    let rqbit_hash = torrent.info_hash.as_string();
    let info = torrent
        .info
        .data
        .validate()
        .map_err(|error| format!("invalid .torrent info: {error:#}"))?;
    let name = torrent_name(&info)?;
    validate_relative_components(std::slice::from_ref(&name)).map_err(backend_add_error_message)?;
    let (files, total_bytes) = files_from_info(&info).map_err(backend_add_error_message)?;
    let protocol_hash = hex_info_hash(&metainfo.info_hash);
    let protocol_files = normalized_protocol_files(&metainfo);
    if rqbit_hash != protocol_hash
        || name != metainfo.name
        || total_bytes != metainfo.total_length
        || protocol_files.len() != files.len()
        || protocol_files
            .iter()
            .zip(&files)
            .any(|((path, size), file)| path != &file.path || *size != file.size_bytes)
    {
        return Err(
            "BitQuarry and librqbit disagree about the torrent hash, name, or file layout".into(),
        );
    }
    Ok(InspectedTorrent {
        info_hash: protocol_hash,
        name,
        files,
        total_bytes,
    })
}

fn torrent_name<BufType: AsRef<[u8]>>(
    info: &ValidatedTorrentMetaV1Info<BufType>,
) -> Result<String, String> {
    info.info()
        .name
        .as_ref()
        .ok_or_else(|| "torrent metadata has no name".to_owned())
        .and_then(|name| {
            std::str::from_utf8(name.as_ref())
                .map(str::to_owned)
                .map_err(|_| "torrent name is not valid UTF-8".to_owned())
        })
        .and_then(|name| {
            if name.is_empty() {
                Err("torrent name cannot be empty".to_owned())
            } else {
                Ok(name)
            }
        })
}

fn normalized_protocol_files(metainfo: &Metainfo) -> Vec<(String, u64)> {
    metainfo
        .files
        .iter()
        .map(|file| {
            let components = if file.path.len() > 1
                && file.path.first().is_some_and(|root| root == &metainfo.name)
            {
                &file.path[1..]
            } else {
                &file.path[..]
            };
            (components.join("/"), file.length)
        })
        .collect()
}

fn files_match_on_disk(left: &[DownloadFile], right: &[DownloadFile]) -> bool {
    left.len() == right.len()
        && left.iter().zip(right).all(|(left, right)| {
            left.path == right.path
                && left.size_bytes == right.size_bytes
                && left.selected == right.selected
        })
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

async fn cleanup_failed_added<T>(
    described: Result<T, String>,
    cleanup: impl Future<Output = Result<(), String>>,
) -> Result<T, BackendAddError> {
    match described {
        Ok(download) => Ok(download),
        Err(describe_error) => match cleanup.await {
            Ok(()) => Err(BackendAddError::Other(format!(
                "cannot describe newly added torrent: {describe_error}; the torrent was removed"
            ))),
            Err(cleanup_error) => Err(BackendAddError::Other(format!(
                "cannot describe newly added torrent: {describe_error}; cleanup also failed: {cleanup_error}"
            ))),
        },
    }
}

fn backend_add_error_message(error: BackendAddError) -> String {
    match error {
        BackendAddError::Duplicate(id) => format!("duplicate download {id}"),
        BackendAddError::DestinationConflict(conflict) => format!(
            "destination contains {} conflicting path(s)",
            conflict.count
        ),
        BackendAddError::Other(message) => message,
    }
}

fn files_from_info<BufType: AsRef<[u8]>>(
    info: &ValidatedTorrentMetaV1Info<BufType>,
) -> Result<(Vec<DownloadFile>, u64), BackendAddError> {
    let details = info.iter_file_details();
    let mut total = 0_u64;
    let mut files = Vec::new();
    for (index, details) in details.enumerate() {
        let attributes = details.attrs();
        if attributes.symlink || details.symlink_path.is_some() {
            return Err(BackendAddError::Other(
                "torrent metadata symlink entries are not supported".into(),
            ));
        }
        let components = details.filename.to_vec();
        validate_relative_components(&components)?;
        total = total.checked_add(details.len).ok_or_else(|| {
            BackendAddError::Other("resolved torrent length overflows u64".into())
        })?;
        let selected = !attributes.padding;
        files.push(DownloadFile {
            index,
            name: components
                .last()
                .cloned()
                .unwrap_or_else(|| "torrent-content".into()),
            path: components.join("/"),
            size_bytes: details.len,
            downloaded_bytes: 0,
            selected,
        });
    }
    Ok((files, total))
}

fn validate_relative_components(components: &[String]) -> Result<(), BackendAddError> {
    if components.is_empty() {
        return Err(BackendAddError::Other(
            "resolved torrent contains an empty file path".into(),
        ));
    }
    for component in components {
        let upper_stem = component
            .split('.')
            .next()
            .unwrap_or(component)
            .to_ascii_uppercase();
        let reserved = matches!(
            upper_stem.as_str(),
            "CON"
                | "PRN"
                | "AUX"
                | "NUL"
                | "COM1"
                | "COM2"
                | "COM3"
                | "COM4"
                | "COM5"
                | "COM6"
                | "COM7"
                | "COM8"
                | "COM9"
                | "LPT1"
                | "LPT2"
                | "LPT3"
                | "LPT4"
                | "LPT5"
                | "LPT6"
                | "LPT7"
                | "LPT8"
                | "LPT9"
        );
        let unsafe_component = component.is_empty()
            || matches!(component.as_str(), "." | "..")
            || component.ends_with(['.', ' '])
            || component.encode_utf16().count() > 255
            || reserved
            || component
                .chars()
                .any(|character| character.is_control() || r#"<>:"/\|?*"#.contains(character));
        if unsafe_component {
            return Err(BackendAddError::Other(format!(
                "resolved torrent contains an unsafe Windows path component {component:?}"
            )));
        }
    }
    Ok(())
}

const MAX_CONFLICT_PATHS: usize = 20;

fn preflight_destination(
    output: &Path,
    files: &[DownloadFile],
    policy: CollisionPolicy,
) -> Result<(), BackendAddError> {
    std::fs::create_dir_all(output).map_err(|error| {
        BackendAddError::Other(format!(
            "cannot create download directory '{}': {error}",
            output.display()
        ))
    })?;

    let mut conflicts = HashSet::new();
    if path_is_reparse_point(output).unwrap_or(false) {
        conflicts.insert(".".to_owned());
    }

    for file in files {
        if !file.selected {
            continue;
        }
        let components: Vec<&str> = file.path.split('/').collect();
        let mut candidate = output.to_path_buf();
        for (index, component) in components.iter().enumerate() {
            candidate.push(component);
            let is_final = index + 1 == components.len();
            let metadata = match std::fs::symlink_metadata(&candidate) {
                Ok(metadata) => metadata,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => {
                    return Err(BackendAddError::Other(format!(
                        "cannot inspect destination path '{}': {error}",
                        candidate.display()
                    )));
                }
            };

            let unsafe_kind = path_metadata_is_reparse_point(&metadata)
                || if is_final {
                    match policy {
                        CollisionPolicy::Reject => true,
                        CollisionPolicy::ReuseAndVerify => !metadata.is_file(),
                    }
                } else {
                    !metadata.is_dir()
                };
            if unsafe_kind {
                conflicts.insert(components[..=index].join("/"));
                break;
            }
        }
    }

    if conflicts.is_empty() {
        return Ok(());
    }
    let count = conflicts.len();
    let mut paths: Vec<String> = conflicts.into_iter().collect();
    paths.sort();
    paths.truncate(MAX_CONFLICT_PATHS);
    Err(BackendAddError::DestinationConflict(DestinationConflict {
        count,
        paths,
    }))
}

fn path_is_reparse_point(path: &Path) -> std::io::Result<bool> {
    std::fs::symlink_metadata(path).map(|metadata| path_metadata_is_reparse_point(&metadata))
}

fn path_metadata_is_reparse_point(metadata: &std::fs::Metadata) -> bool {
    if metadata.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;

        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    {
        false
    }
}

const MAX_INITIAL_PEERS: usize = 64;
const PEER_LOOKUP_TIMEOUT: Duration = Duration::from_secs(2);

async fn resolve_initial_peers(peers: &[MagnetPeer], resolve_hostnames: bool) -> Vec<SocketAddr> {
    let mut resolved = Vec::new();
    let mut lookups = JoinSet::new();

    for peer in peers.iter().take(MAX_INITIAL_PEERS) {
        if let Ok(ip) = peer.host.parse::<IpAddr>() {
            resolved.push(SocketAddr::new(ip, peer.port));
            continue;
        }

        if !resolve_hostnames {
            continue;
        }
        let host = peer.host.clone();
        let port = peer.port;
        lookups.spawn(async move {
            let lookup = tokio::net::lookup_host((host.as_str(), port));
            match tokio::time::timeout(PEER_LOOKUP_TIMEOUT, lookup).await {
                Ok(Ok(addresses)) => addresses.take(8).collect::<Vec<_>>(),
                _ => Vec::new(),
            }
        });
    }

    while let Some(result) = lookups.join_next().await {
        if let Ok(addresses) = result {
            resolved.extend(addresses);
        }
    }

    resolved.sort_unstable();
    resolved.dedup();
    resolved.truncate(MAX_INITIAL_PEERS);
    resolved
}

fn stats_from_handle(handle: &ManagedTorrent) -> BackendStats {
    let stats = handle.stats();
    let live = stats.live.as_ref();
    let state = match stats.state {
        TorrentStatsState::Initializing { .. } => BackendState::FetchingMetadata,
        TorrentStatsState::Live if stats.finished => BackendState::Completed,
        TorrentStatsState::Live => BackendState::Downloading,
        TorrentStatsState::Paused => BackendState::Paused,
        TorrentStatsState::Error => BackendState::Error,
    };
    BackendStats {
        state,
        finished: stats.finished,
        downloaded_bytes: stats.progress_bytes,
        uploaded_bytes: stats.uploaded_bytes,
        total_bytes: stats.total_bytes,
        download_speed_bps: live
            .map(|stats| mib_per_second_to_bytes(stats.download_speed.mbps))
            .unwrap_or(0),
        upload_speed_bps: live
            .map(|stats| mib_per_second_to_bytes(stats.upload_speed.mbps))
            .unwrap_or(0),
        peers_connected: live
            .map(|stats| stats.snapshot.peer_stats.live)
            .unwrap_or(0),
        // librqbit 8.1.1 exposes the live peer count but not a direct seed count.
        seeds_connected: 0,
        file_progress: stats.file_progress,
        error: stats.error,
    }
}

fn mib_per_second_to_bytes(mib_per_second: f64) -> u64 {
    if !mib_per_second.is_finite() || mib_per_second <= 0.0 {
        return 0;
    }
    (mib_per_second * 1024.0 * 1024.0)
        .round()
        .clamp(0.0, u64::MAX as f64) as u64
}

#[cfg(test)]
struct SimulatedItem {
    info_hash: String,
    name: String,
    source: DownloadSourceKind,
    save_path: PathBuf,
    files: Vec<DownloadFile>,
    paused: bool,
    downloaded_bytes: u64,
    uploaded_bytes: u64,
    total_bytes: u64,
}

#[cfg(test)]
pub(crate) struct SimulatedBackend {
    next_id: u64,
    bytes_per_poll: u64,
    magnet_size: u64,
    add_delay: Duration,
    items: HashMap<u64, SimulatedItem>,
}

#[cfg(test)]
impl SimulatedBackend {
    fn new(bytes_per_poll: u64, magnet_size: u64, add_delay: Duration) -> Self {
        Self {
            next_id: 1,
            bytes_per_poll: bytes_per_poll.max(1),
            magnet_size: magnet_size.max(1),
            add_delay,
            items: HashMap::new(),
        }
    }

    fn existing(&self) -> Vec<BackendDownload> {
        let mut ids: Vec<u64> = self.items.keys().copied().collect();
        ids.sort_unstable();
        ids.into_iter().filter_map(|id| self.describe(id)).collect()
    }

    fn add(&mut self, prepared: PreparedAdd) -> Result<BackendDownload, BackendAddError> {
        if self
            .items
            .values()
            .any(|item| item.info_hash == prepared.info_hash)
        {
            return Err(BackendAddError::Duplicate(DownloadId::from_info_hash(
                prepared.info_hash,
            )));
        }
        preflight_destination(
            &prepared.save_path,
            &prepared.initial_files,
            prepared.collision_policy,
        )?;
        let id = self.next_id;
        self.next_id += 1;
        let total_bytes = prepared
            .expected_total_bytes
            .unwrap_or(self.magnet_size)
            .max(1);
        let item = SimulatedItem {
            info_hash: prepared.info_hash.clone(),
            name: prepared.display_name,
            source: prepared.source_kind,
            save_path: prepared.save_path,
            files: prepared.initial_files,
            paused: prepared.start_paused,
            downloaded_bytes: 0,
            uploaded_bytes: 0,
            total_bytes,
        };
        self.items.insert(id, item);
        self.describe(id)
            .ok_or_else(|| BackendAddError::Other("simulated download disappeared".into()))
    }

    fn describe(&self, id: u64) -> Option<BackendDownload> {
        let item = self.items.get(&id)?;
        Some(BackendDownload {
            backend_id: BackendId::Simulated(id),
            id: DownloadId::from_info_hash(&item.info_hash),
            info_hash: item.info_hash.clone(),
            name: item.name.clone(),
            source: item.source,
            save_path: item.save_path.clone(),
            files: item.files.clone(),
            stats: self.read_stats(item),
        })
    }

    fn pause(&mut self, id: u64) -> Result<(), String> {
        self.item_mut(id)?.paused = true;
        Ok(())
    }

    fn resume(&mut self, id: u64) -> Result<(), String> {
        self.item_mut(id)?.paused = false;
        Ok(())
    }

    fn remove(&mut self, id: u64) -> Result<(), String> {
        self.items
            .remove(&id)
            .map(|_| ())
            .ok_or_else(|| format!("simulated download {id} was not found"))
    }

    fn cleanup(&mut self, download_id: &DownloadId) {
        let backend_id = self
            .items
            .iter()
            .find_map(|(id, item)| (item.info_hash == download_id.as_str()).then_some(*id));
        if let Some(id) = backend_id {
            self.items.remove(&id);
        }
    }

    fn stats(&mut self, id: u64) -> Result<BackendStats, String> {
        let bytes_per_poll = self.bytes_per_poll;
        let item = self.item_mut(id)?;
        if !item.paused && item.downloaded_bytes < item.total_bytes {
            item.downloaded_bytes = item
                .downloaded_bytes
                .saturating_add(bytes_per_poll)
                .min(item.total_bytes);
            item.uploaded_bytes = item.uploaded_bytes.saturating_add(bytes_per_poll / 16);
        }
        let stats = if item.paused || item.downloaded_bytes == item.total_bytes {
            BackendStats {
                state: if item.paused {
                    BackendState::Paused
                } else {
                    BackendState::Completed
                },
                download_speed_bps: 0,
                upload_speed_bps: 0,
                ..Self::base_stats(item)
            }
        } else {
            BackendStats {
                state: BackendState::Downloading,
                download_speed_bps: bytes_per_poll,
                upload_speed_bps: bytes_per_poll / 16,
                ..Self::base_stats(item)
            }
        };
        Ok(stats)
    }

    fn read_stats(&self, item: &SimulatedItem) -> BackendStats {
        BackendStats {
            state: if item.paused {
                BackendState::Paused
            } else {
                BackendState::Downloading
            },
            download_speed_bps: 0,
            upload_speed_bps: 0,
            ..Self::base_stats(item)
        }
    }

    fn base_stats(item: &SimulatedItem) -> BackendStats {
        BackendStats {
            state: BackendState::Downloading,
            finished: item.downloaded_bytes == item.total_bytes,
            downloaded_bytes: item.downloaded_bytes,
            uploaded_bytes: item.uploaded_bytes,
            total_bytes: item.total_bytes,
            download_speed_bps: 0,
            upload_speed_bps: 0,
            peers_connected: if item.paused { 0 } else { 7 },
            seeds_connected: if item.paused { 0 } else { 3 },
            file_progress: if item.files.is_empty() {
                Vec::new()
            } else {
                vec![item.downloaded_bytes.min(item.files[0].size_bytes)]
            },
            error: None,
        }
    }

    fn item_mut(&mut self, id: u64) -> Result<&mut SimulatedItem, String> {
        self.items
            .get_mut(&id)
            .ok_or_else(|| format!("simulated download {id} was not found"))
    }

    fn shutdown(&mut self) {
        self.items.clear();
    }
}

#[cfg(test)]
mod validation_tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    use super::*;

    fn selectable_files() -> Vec<DownloadFile> {
        (0..3)
            .map(|index| DownloadFile {
                index,
                name: format!("file-{index}.bin"),
                path: format!("file-{index}.bin"),
                size_bytes: 1,
                downloaded_bytes: 0,
                selected: true,
            })
            .collect()
    }

    #[test]
    fn file_selection_is_validated_and_applied() {
        let mut files = selectable_files();
        apply_file_selection(&mut files, Some(&[0, 2])).expect("valid selection");
        assert_eq!(
            files.iter().map(|file| file.selected).collect::<Vec<_>>(),
            vec![true, false, true]
        );

        for invalid in [&[][..], &[1, 1][..], &[3][..]] {
            assert!(apply_file_selection(&mut selectable_files(), Some(invalid)).is_err());
        }
    }

    #[test]
    fn decimal_kilobits_are_converted_to_bytes_per_second() {
        assert_eq!(
            kbps_to_bytes_per_second(Some(100)).map(NonZeroU32::get),
            Some(12_500)
        );
        assert_eq!(kbps_to_bytes_per_second(None), None);
    }

    #[test]
    fn network_policy_maps_to_librqbit_without_direct_proxy_fallback() {
        let directory = tempfile::tempdir().expect("temporary engine paths");
        let mut config = EngineConfig::new(directory.path(), directory.path());
        config.enable_dht = false;
        config.enable_pex = false;
        config.enable_lsd = false;
        config.listen_port = None;
        config.socks_proxy_url = Some("socks5h://proxy.example:1080".into());
        config.disable_udp_trackers = true;
        config.protocol_encryption = crate::ProtocolEncryptionMode::Require;
        config.peer_limit_per_torrent = 80;
        config.peer_limit_total = 200;

        let options = session_options(&config);

        assert!(options.dht.is_none());
        assert!(options.listen.is_none());
        assert!(options.disable_local_service_discovery);
        assert!(options.disable_pex);
        assert!(options.disable_udp_trackers);
        assert_eq!(
            options.protocol_encryption,
            crate::ProtocolEncryptionMode::Require
        );
        assert_eq!(options.peer_limit, Some(80));
        assert_eq!(options.total_peer_limit, Some(200));
        assert_eq!(
            options
                .connect
                .as_ref()
                .and_then(|value| value.proxy_url.as_deref()),
            Some("socks5h://proxy.example:1080")
        );
        assert!(!options.connect.expect("connection options").enable_tcp);
    }

    #[test]
    fn tracker_previews_omit_credentials_paths_and_queries() {
        let trackers = vec![
            "https://user:secret@tracker.example/private?token=secret#fragment".to_owned(),
            "https://tracker.example/duplicate".to_owned(),
            "udp://tracker.example:6969/announce".to_owned(),
            "file:///not-a-network-tracker".to_owned(),
        ];

        assert_eq!(
            display_tracker_origins(&trackers),
            ["https://tracker.example", "udp://tracker.example:6969"]
        );
    }

    #[test]
    fn protocol_validation_rejects_librqbit_parseable_piece_count_mismatch() {
        let bytes = b"d4:infod6:lengthi4e4:name8:file.bin12:piece lengthi4e6:pieces40:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaee";
        assert!(torrent_from_bytes(bytes).is_ok());

        let error = inspect_torrent(bytes).unwrap_err();

        assert!(error.contains("BitQuarry metainfo validation failed"));
        assert!(error.contains("piece hash count mismatch"));
    }

    #[test]
    fn protocol_and_backend_paths_are_consistent_after_root_normalization() {
        let bytes = b"d4:infod5:filesld6:lengthi1e4:pathl5:a.txteed6:lengthi2e4:pathl3:dir5:b.txteee4:name4:root12:piece lengthi4e6:pieces20:aaaaaaaaaaaaaaaaaaaaee";

        let inspected = inspect_torrent(bytes).unwrap();

        assert_eq!(inspected.name, "root");
        assert_eq!(inspected.total_bytes, 3);
        assert_eq!(inspected.files.len(), 2);
        assert_eq!(inspected.files[0].path, "a.txt");
        assert_eq!(inspected.files[1].path, "dir/b.txt");
    }

    #[tokio::test]
    async fn failed_description_runs_cleanup_before_returning() {
        let cleaned = Arc::new(AtomicBool::new(false));
        let cleanup_flag = cleaned.clone();

        let result: Result<(), BackendAddError> =
            cleanup_failed_added(Err("details unavailable".into()), async move {
                cleanup_flag.store(true, Ordering::SeqCst);
                Ok(())
            })
            .await;

        assert!(cleaned.load(Ordering::SeqCst));
        assert!(
            matches!(result, Err(BackendAddError::Other(message)) if message.contains("torrent was removed"))
        );
    }

    #[tokio::test]
    async fn successful_description_does_not_run_cleanup() {
        let cleaned = Arc::new(AtomicBool::new(false));
        let cleanup_flag = cleaned.clone();

        let result = cleanup_failed_added(Ok(7_u8), async move {
            cleanup_flag.store(true, Ordering::SeqCst);
            Ok(())
        })
        .await
        .unwrap();

        assert_eq!(result, 7);
        assert!(!cleaned.load(Ordering::SeqCst));
    }

    #[derive(Debug)]
    struct ChainedTestError {
        context: &'static str,
        source: std::io::Error,
    }

    impl std::fmt::Display for ChainedTestError {
        fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str(self.context)
        }
    }

    impl std::error::Error for ChainedTestError {
        fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
            Some(&self.source)
        }
    }

    #[test]
    fn only_persistent_dht_addr_in_use_is_recoverable() {
        let dht_conflict = ChainedTestError {
            context: PERSISTENT_DHT_STARTUP_CONTEXT,
            source: std::io::Error::from(std::io::ErrorKind::AddrInUse),
        };
        assert!(is_persistent_dht_addr_in_use(&dht_conflict));

        let tcp_conflict = ChainedTestError {
            context: "error listening on TCP",
            source: std::io::Error::from(std::io::ErrorKind::AddrInUse),
        };
        assert!(!is_persistent_dht_addr_in_use(&tcp_conflict));

        let dht_permission_error = ChainedTestError {
            context: PERSISTENT_DHT_STARTUP_CONTEXT,
            source: std::io::Error::from(std::io::ErrorKind::PermissionDenied),
        };
        assert!(!is_persistent_dht_addr_in_use(&dht_permission_error));
    }

    #[tokio::test]
    async fn dht_conflict_removes_only_its_cache_and_retries_once() {
        let directory = tempfile::tempdir().expect("temporary DHT state");
        let dht_state = directory.path().join(DHT_STATE_FILENAME);
        let sibling = directory.path().join("keep.json");
        std::fs::write(&dht_state, b"stale routing state").expect("write DHT state");
        std::fs::write(&sibling, b"keep me").expect("write sibling state");
        let attempts = AtomicUsize::new(0);

        let value = start_with_dht_recovery(
            Some(&dht_state),
            || {
                let attempt = attempts.fetch_add(1, Ordering::SeqCst);
                async move {
                    if attempt == 0 {
                        Err("persistent DHT address conflict")
                    } else {
                        Ok(17_u8)
                    }
                }
            },
            |error| *error == "persistent DHT address conflict",
        )
        .await
        .expect("recover DHT startup");

        assert_eq!(value, 17);
        assert_eq!(attempts.load(Ordering::SeqCst), 2);
        assert!(!dht_state.exists());
        assert_eq!(std::fs::read(&sibling).unwrap(), b"keep me");
    }

    #[tokio::test]
    async fn unrelated_startup_error_preserves_cache_and_is_not_retried() {
        let directory = tempfile::tempdir().expect("temporary DHT state");
        let dht_state = directory.path().join(DHT_STATE_FILENAME);
        std::fs::write(&dht_state, b"routing state").expect("write DHT state");
        let attempts = AtomicUsize::new(0);

        let result: Result<(), String> = start_with_dht_recovery(
            Some(&dht_state),
            || {
                attempts.fetch_add(1, Ordering::SeqCst);
                async { Err("unrelated startup failure") }
            },
            |_| false,
        )
        .await;

        assert!(result.unwrap_err().contains("unrelated startup failure"));
        assert_eq!(attempts.load(Ordering::SeqCst), 1);
        assert!(dht_state.exists());
    }

    #[tokio::test]
    async fn dht_recovery_never_retries_more_than_once() {
        let directory = tempfile::tempdir().expect("temporary DHT state");
        let dht_state = directory.path().join(DHT_STATE_FILENAME);
        std::fs::write(&dht_state, b"stale routing state").expect("write DHT state");
        let attempts = AtomicUsize::new(0);

        let result: Result<(), String> = start_with_dht_recovery(
            Some(&dht_state),
            || {
                attempts.fetch_add(1, Ordering::SeqCst);
                async { Err("persistent DHT address conflict") }
            },
            |_| true,
        )
        .await;

        assert!(
            result
                .unwrap_err()
                .contains("after resetting persistent DHT state")
        );
        assert_eq!(attempts.load(Ordering::SeqCst), 2);
        assert!(!dht_state.exists());
    }
}
