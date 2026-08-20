use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use tempfile::TempDir;
use tokio::time::timeout;

use super::*;

fn config(temp: &TempDir) -> EngineConfig {
    let mut config = EngineConfig::new(temp.path().join("downloads"), temp.path().join("state"));
    config.stats_poll_interval = Duration::from_millis(10);
    config.metadata_timeout = Duration::from_secs(1);
    config.shutdown_timeout = Duration::from_secs(1);
    config.resume_on_start = false;
    config
}

fn magnet() -> &'static str {
    "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567&dn=Critical"
}

fn torrent() -> Vec<u8> {
    b"d8:announce14:http://tracker4:infod6:lengthi4e4:name8:file.bin12:piece lengthi4e6:pieces20:aaaaaaaaaaaaaaaaaaaaee"
        .to_vec()
}

async fn wait_status(
    snapshots: &mut watch::Receiver<EngineSnapshot>,
    id: &DownloadId,
    wanted: DownloadStatus,
) {
    timeout(Duration::from_secs(2), async {
        loop {
            let snapshot = snapshots.borrow_and_update().clone();
            if snapshot.get(id).is_some_and(|item| item.status == wanted) {
                return;
            }
            snapshots.changed().await.expect("engine stopped early");
        }
    })
    .await
    .expect("timed out waiting for status");
}

#[tokio::test]
async fn reject_policy_preserves_existing_destination_bytes() {
    let temp = TempDir::new().unwrap();
    let downloads = temp.path().join("downloads");
    fs::create_dir_all(&downloads).unwrap();
    let sentinel = downloads.join("file.bin");
    fs::write(&sentinel, b"do not overwrite").unwrap();

    let mut engine = Engine::start_simulated(config(&temp), 1, 1).unwrap();
    let handle = engine.handle();
    let mut events = handle.subscribe();
    let id = handle
        .add(AddRequest::from_torrent_bytes(torrent()))
        .await
        .unwrap();
    let failure = timeout(Duration::from_secs(1), async {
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
    .unwrap();
    assert!(matches!(
        failure,
        DownloadFailure::DestinationConflict { .. }
    ));
    assert_eq!(fs::read(&sentinel).unwrap(), b"do not overwrite");
    engine.shutdown().await.unwrap();
}

#[tokio::test]
async fn completed_download_can_pause_and_resume_seeding() {
    let temp = TempDir::new().unwrap();
    let mut engine_config = config(&temp);
    engine_config.stop_seeding_when_complete = false;
    let mut engine = Engine::start_simulated(engine_config, 128, 256).unwrap();
    let handle = engine.handle();
    let mut snapshots = handle.watch_snapshots();
    let id = handle.add(AddRequest::from_magnet(magnet())).await.unwrap();
    wait_status(&mut snapshots, &id, DownloadStatus::Seeding).await;
    handle.pause(id.clone()).await.unwrap();
    assert_eq!(
        handle.snapshot().await.unwrap().get(&id).unwrap().status,
        DownloadStatus::Paused
    );
    handle.resume(id.clone()).await.unwrap();
    assert_eq!(
        handle.snapshot().await.unwrap().get(&id).unwrap().status,
        DownloadStatus::Seeding
    );
    engine.shutdown().await.unwrap();
}

#[tokio::test]
async fn cancel_immediate_readd_never_creates_duplicate_managed_entries() {
    let temp = TempDir::new().unwrap();
    let mut engine =
        Engine::start_simulated_delayed(config(&temp), 1, 1, Duration::from_millis(500)).unwrap();
    let handle = engine.handle();
    let request = AddRequest::from_magnet(magnet());
    let id = handle.add(request.clone()).await.unwrap();
    handle.cancel(id).await.unwrap();

    let new_id = match handle.add(request.clone()).await {
        Ok(id) => id,
        Err(EngineError::DuplicateDownload(_)) => timeout(Duration::from_secs(1), async {
            loop {
                match handle.add(request.clone()).await {
                    Ok(id) => return id,
                    Err(EngineError::DuplicateDownload(_)) => tokio::task::yield_now().await,
                    Err(error) => panic!("unexpected re-add error: {error}"),
                }
            }
        })
        .await
        .expect("cleanup tombstone was never released"),
        Err(error) => panic!("unexpected immediate re-add error: {error}"),
    };
    let snapshot = handle.snapshot().await.unwrap();
    assert_eq!(snapshot.downloads.len(), 1);
    assert_eq!(snapshot.downloads[0].id, new_id);
    engine.shutdown().await.unwrap();
}

#[tokio::test]
async fn graceful_shutdown_waits_for_inflight_cleanup_tasks() {
    let temp = TempDir::new().unwrap();
    let engine_config = config(&temp);
    let backend = Backend::simulated(1, 1);
    let (_command_tx, command_rx) = mpsc::channel(1);
    let (internal_tx, internal_rx) = mpsc::unbounded_channel();
    let (event_tx, _) = broadcast::channel(1);
    let (snapshot_tx, _) = watch::channel(EngineSnapshot::default());
    let (_shutdown_tx, shutdown_rx) = watch::channel(false);
    let finished = Arc::new(AtomicBool::new(false));
    let task_finished = finished.clone();
    let cleanup_handle = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(30)).await;
        task_finished.store(true, Ordering::Release);
    });
    let id = DownloadId::from_info_hash("0123456789abcdef0123456789abcdef01234567");
    let mut cleanup_jobs = HashMap::new();
    cleanup_jobs.insert(
        id,
        CleanupJob {
            generation: 1,
            handle: cleanup_handle,
        },
    );
    let mut actor = EngineActor {
        config: engine_config,
        backend,
        downloads: HashMap::new(),
        command_rx,
        internal_tx,
        internal_rx,
        event_tx,
        snapshot_tx,
        shutdown_rx,
        revision: 0,
        next_generation: 1,
        add_jobs: HashMap::new(),
        cleanup_jobs,
        metadata_path: temp.path().join("state").join(QUEUE_METADATA_FILE),
    };

    assert!(!actor.finish_background_work().await);
    assert!(finished.load(Ordering::Acquire));
    assert!(actor.cleanup_jobs.is_empty());
}
