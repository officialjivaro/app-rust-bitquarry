use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use tempfile::TempDir;
use tokio::time::timeout;

use super::*;

fn config(temp: &TempDir) -> EngineConfig {
    let mut config = EngineConfig::new(temp.path().join("downloads"), temp.path().join("state"));
    config.stats_poll_interval = Duration::from_millis(5);
    config.metadata_timeout = Duration::from_secs(1);
    config.shutdown_timeout = Duration::from_secs(1);
    config.resume_on_start = false;
    config
}

fn magnet() -> &'static str {
    "magnet:?xt=urn:btih:2123456789abcdef0123456789abcdef01234567&dn=Hardening"
}

fn actor_with_downloads(
    temp: &TempDir,
    downloads: HashMap<DownloadId, DownloadEntry>,
) -> EngineActor {
    let engine_config = config(temp);
    let backend = Backend::simulated(1, 1);
    let (_command_tx, command_rx) = mpsc::channel(8);
    let (internal_tx, internal_rx) = mpsc::unbounded_channel();
    let (event_tx, _) = broadcast::channel(16);
    let (snapshot_tx, _) = watch::channel(make_engine_snapshot(&downloads, 0));
    let (_shutdown_tx, shutdown_rx) = watch::channel(false);
    EngineActor {
        config: engine_config,
        backend,
        downloads,
        command_rx,
        internal_tx,
        internal_rx,
        event_tx,
        snapshot_tx,
        shutdown_rx,
        revision: 0,
        next_generation: 2,
        add_jobs: HashMap::new(),
        cleanup_jobs: HashMap::new(),
        metadata_path: temp.path().join("state").join(QUEUE_METADATA_FILE),
    }
}

#[test]
fn attached_and_restored_errors_are_non_retryable_without_losing_backend_identity() {
    let temp = TempDir::new().unwrap();
    let engine_config = config(&temp);
    let request = AddRequest::from_magnet(magnet());
    let prepared = prepare_add(&engine_config, request).unwrap();
    let id = DownloadId::from_info_hash(&prepared.info_hash);

    let mut attached = DownloadEntry::pending(&prepared, AddRequest::from_magnet(magnet()), 1);
    let backend_id = BackendId::Simulated(91);
    attached.backend_id = Some(backend_id);
    attached.snapshot.status = DownloadStatus::Error;
    let mut downloads = HashMap::new();
    downloads.insert(id.clone(), attached);
    let mut actor = actor_with_downloads(&temp, downloads);

    assert!(matches!(
        actor.begin_retry(&id, CollisionPolicy::Reject),
        Err(EngineError::InvalidState { .. })
    ));
    assert_eq!(actor.downloads[&id].backend_id, Some(backend_id));

    actor.downloads.get_mut(&id).unwrap().retry_request = None;
    assert!(matches!(
        actor.begin_retry(&id, CollisionPolicy::Reject),
        Err(EngineError::InvalidState { .. })
    ));
    assert_eq!(actor.downloads[&id].backend_id, Some(backend_id));
}

#[tokio::test]
async fn timeout_failure_is_published_before_tracked_cleanup_is_reaped() {
    let temp = TempDir::new().unwrap();
    let engine_config = config(&temp);
    let request = AddRequest::from_magnet(magnet());
    let prepared = prepare_add(&engine_config, request.clone()).unwrap();
    let id = DownloadId::from_info_hash(&prepared.info_hash);
    let mut downloads = HashMap::new();
    downloads.insert(id.clone(), DownloadEntry::pending(&prepared, request, 1));
    let mut actor = actor_with_downloads(&temp, downloads);
    let mut events = actor.event_tx.subscribe();
    actor.add_jobs.insert(
        id.clone(),
        AddJob {
            generation: 1,
            handle: tokio::spawn(async {}),
        },
    );

    actor
        .handle_add_finished(id.clone(), 1, AddOutcome::TimedOut)
        .await;

    assert_eq!(actor.downloads[&id].snapshot.status, DownloadStatus::Error);
    assert!(actor.cleanup_jobs.contains_key(&id));
    assert!(matches!(
        actor.begin_retry(&id, CollisionPolicy::Reject),
        Err(EngineError::InvalidState { .. })
    ));
    let published = timeout(Duration::from_millis(100), async {
        loop {
            if let EngineEvent::DownloadFailed {
                id: failed,
                failure,
            } = events.recv().await.unwrap()
                && failed == id
            {
                return failure;
            }
        }
    })
    .await
    .expect("timeout failure was not published promptly");
    assert!(matches!(published, DownloadFailure::MetadataTimeout { .. }));
    assert!(!actor.finish_background_work().await);
}

#[test]
fn engine_rejects_destination_overlap_with_its_state_directory() {
    let temp = TempDir::new().unwrap();
    let engine_config = config(&temp);
    fs::create_dir_all(&engine_config.state_dir).unwrap();
    for destination in [
        engine_config.state_dir.clone(),
        engine_config.state_dir.join("nested"),
        temp.path().to_path_buf(),
    ] {
        let result = prepare_add(
            &engine_config,
            AddRequest::from_magnet(magnet()).with_download_dir(destination),
        );
        assert!(matches!(result, Err(EngineError::InvalidRequest(_))));
    }
}

#[test]
fn engine_rejects_reparse_or_symlink_destination_ancestors() {
    let temp = TempDir::new().unwrap();
    let engine_config = config(&temp);
    fs::create_dir_all(&engine_config.state_dir).unwrap();
    let real = temp.path().join("real-destination");
    let link = temp.path().join("linked-destination");
    fs::create_dir_all(&real).unwrap();

    #[cfg(windows)]
    if std::os::windows::fs::symlink_dir(&real, &link).is_err() {
        return;
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(&real, &link).unwrap();

    let result = prepare_add(
        &engine_config,
        AddRequest::from_magnet(magnet()).with_download_dir(link.join("child")),
    );
    assert!(matches!(result, Err(EngineError::InvalidRequest(_))));
}

#[tokio::test]
async fn command_pressure_does_not_starve_add_completion_or_polling() {
    let temp = TempDir::new().unwrap();
    let mut engine =
        Engine::start_simulated_delayed(config(&temp), 8, 1024, Duration::from_millis(10)).unwrap();
    let handle = engine.handle();
    let id = handle.add(AddRequest::from_magnet(magnet())).await.unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let mut floods = Vec::new();
    for _ in 0..24 {
        let flood_handle = handle.clone();
        let stop = stop.clone();
        floods.push(tokio::spawn(async move {
            while !stop.load(Ordering::Acquire) {
                let _ = flood_handle.snapshot().await;
            }
        }));
    }

    timeout(Duration::from_secs(1), async {
        loop {
            let snapshot = handle.latest_snapshot();
            if snapshot.get(&id).is_some_and(|download| {
                download.status == DownloadStatus::Downloading
                    && download.progress.downloaded_bytes > 0
            }) {
                return;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("command pressure starved internal completion or polling");
    stop.store(true, Ordering::Release);
    for flood in floods {
        let _ = flood.await;
    }
    engine.shutdown().await.unwrap();
}
