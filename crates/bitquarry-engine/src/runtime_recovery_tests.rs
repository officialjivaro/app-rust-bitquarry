use std::str::FromStr;

use tempfile::TempDir;
use tokio::time::timeout;

use super::*;

fn test_config(temp: &TempDir) -> EngineConfig {
    let mut config = EngineConfig::new(temp.path().join("downloads"), temp.path().join("state"));
    config.stats_poll_interval = Duration::from_millis(10);
    config.shutdown_timeout = Duration::from_secs(1);
    config.resume_on_start = false;
    config
}

fn magnet(hash: &str, name: &str) -> String {
    format!("magnet:?xt=urn:btih:{hash}&dn={name}")
}

fn primary_magnet() -> String {
    magnet("0123456789abcdef0123456789abcdef01234567", "Lifecycle")
}

fn minimal_torrent() -> Vec<u8> {
    b"d8:announce14:http://tracker4:infod6:lengthi4e4:name8:file.bin12:piece lengthi4e6:pieces20:aaaaaaaaaaaaaaaaaaaaee"
        .to_vec()
}

async fn wait_for(
    snapshots: &mut watch::Receiver<EngineSnapshot>,
    id: &DownloadId,
    predicate: impl Fn(&DownloadSnapshot) -> bool,
) -> DownloadSnapshot {
    timeout(Duration::from_secs(2), async {
        loop {
            let snapshot = snapshots.borrow_and_update().clone();
            if let Some(download) = snapshot.get(id)
                && predicate(download)
            {
                return download.clone();
            }
            snapshots.changed().await.expect("engine stopped early");
        }
    })
    .await
    .expect("timed out waiting for engine state")
}

#[test]
fn request_collision_policy_is_explicit_and_safe_by_default() {
    assert_eq!(
        AddRequest::from_magnet(primary_magnet()).collision_policy,
        CollisionPolicy::Reject
    );
    assert_eq!(
        AddRequest::from_magnet(primary_magnet())
            .reuse_existing()
            .collision_policy,
        CollisionPolicy::ReuseAndVerify
    );
}

#[test]
fn magnet_explicit_peers_cross_the_backend_boundary() {
    let temp = TempDir::new().unwrap();
    let request = AddRequest::from_magnet(format!(
        "{}&x.pe=127.0.0.1:51413&x.pe=%5B::1%5D:51414",
        primary_magnet()
    ));
    let prepared = prepare_add(&test_config(&temp), request).unwrap();
    assert_eq!(prepared.initial_peers.len(), 2);
    assert_eq!(prepared.initial_peers[0].host, "127.0.0.1");
    assert_eq!(prepared.initial_peers[1].host, "::1");
}

#[tokio::test]
async fn slow_metadata_does_not_block_snapshot_cancel_or_shutdown() {
    let temp = TempDir::new().unwrap();
    let mut config = test_config(&temp);
    config.metadata_timeout = Duration::from_secs(2);
    let mut engine =
        Engine::start_simulated_delayed(config, 1, 1, Duration::from_millis(500)).unwrap();
    let handle = engine.handle();
    let id = timeout(
        Duration::from_millis(100),
        handle.add(AddRequest::from_magnet(primary_magnet())),
    )
    .await
    .expect("add command blocked")
    .unwrap();
    timeout(Duration::from_millis(100), handle.snapshot())
        .await
        .expect("snapshot command blocked")
        .unwrap();
    timeout(Duration::from_millis(100), handle.cancel(id))
        .await
        .expect("cancel command blocked")
        .unwrap();
    timeout(Duration::from_secs(1), engine.shutdown())
        .await
        .expect("shutdown exceeded its deadline")
        .unwrap();
}

#[tokio::test]
async fn lifecycle_and_file_paging_work_with_compact_snapshots() {
    let temp = TempDir::new().unwrap();
    let mut engine = Engine::start_simulated(test_config(&temp), 128, 1024).unwrap();
    let handle = engine.handle();
    let mut snapshots = handle.watch_snapshots();
    let id = handle
        .add(AddRequest::from_magnet(primary_magnet()))
        .await
        .unwrap();
    wait_for(&mut snapshots, &id, |download| {
        download.progress.downloaded_bytes >= 128
    })
    .await;
    handle.pause(id.clone()).await.unwrap();
    handle.resume(id.clone()).await.unwrap();
    wait_for(&mut snapshots, &id, |download| {
        download.status == DownloadStatus::Completed
    })
    .await;
    handle.remove(id, RemoveOptions::default()).await.unwrap();

    let torrent_id = handle
        .add(AddRequest::from_torrent_bytes(minimal_torrent()).paused())
        .await
        .unwrap();
    let summary = handle
        .snapshot()
        .await
        .unwrap()
        .get(&torrent_id)
        .unwrap()
        .clone();
    assert_eq!(summary.file_count, 1);
    let page = handle.file_page(torrent_id, 0, 25).await.unwrap();
    assert_eq!(page.total, 1);
    assert_eq!(page.files[0].path, "file.bin");
    engine.shutdown().await.unwrap();
    engine.shutdown().await.unwrap();
}

#[tokio::test]
async fn metadata_timeout_is_structured_and_retryable() {
    let temp = TempDir::new().unwrap();
    let mut config = test_config(&temp);
    config.metadata_timeout = Duration::from_millis(20);
    let mut engine =
        Engine::start_simulated_delayed(config, 1, 1, Duration::from_millis(100)).unwrap();
    let handle = engine.handle();
    let mut events = handle.subscribe();
    let id = handle
        .add(AddRequest::from_magnet(primary_magnet()))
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
                break failure;
            }
        }
    })
    .await
    .unwrap();
    assert!(matches!(
        failure,
        DownloadFailure::MetadataTimeout { timeout_seconds: 1 }
    ));
    handle.retry(id.clone()).await.unwrap();
    assert_eq!(
        handle.snapshot().await.unwrap().get(&id).unwrap().status,
        DownloadStatus::FetchingMetadata
    );
    engine.shutdown().await.unwrap();
}

#[tokio::test]
async fn refresh_batches_multiple_updates_into_one_snapshot_revision() {
    let temp = TempDir::new().unwrap();
    let mut config = test_config(&temp);
    config.stats_poll_interval = Duration::from_secs(60);
    let mut engine = Engine::start_simulated(config, 10, 1000).unwrap();
    let handle = engine.handle();
    let first = handle
        .add(AddRequest::from_magnet(magnet(
            "0123456789abcdef0123456789abcdef01234567",
            "First",
        )))
        .await
        .unwrap();
    let second = handle
        .add(AddRequest::from_magnet(magnet(
            "1123456789abcdef0123456789abcdef01234567",
            "Second",
        )))
        .await
        .unwrap();
    let mut snapshots = handle.watch_snapshots();
    wait_for(&mut snapshots, &first, |item| {
        item.status == DownloadStatus::Downloading
    })
    .await;
    wait_for(&mut snapshots, &second, |item| {
        item.status == DownloadStatus::Downloading
    })
    .await;
    let before = handle.snapshot().await.unwrap().revision;
    handle.refresh_for_test().await.unwrap();
    let after = handle.snapshot().await.unwrap().revision;
    assert_eq!(after, before + 1);
    engine.shutdown().await.unwrap();
}

#[test]
fn queue_metadata_round_trip_has_source_but_no_raw_magnet() {
    let temp = TempDir::new().unwrap();
    let config = test_config(&temp);
    let backend = Backend::simulated(1, 1);
    let request = AddRequest::from_magnet(primary_magnet()).with_display_name("Private name");
    let prepared = prepare_add(&config, request.clone()).unwrap();
    let id = DownloadId::from_info_hash(&prepared.info_hash);
    let mut downloads = HashMap::new();
    downloads.insert(id.clone(), DownloadEntry::pending(&prepared, request, 1));
    let path = config.state_dir.join(QUEUE_METADATA_FILE);
    write_queue_metadata(&path, &downloads).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert!(!text.contains("magnet:?"));
    let loaded = read_queue_metadata(&path).unwrap();
    assert_eq!(
        loaded.entries[id.as_str()].source,
        DownloadSourceKind::Magnet
    );
    backend.simulate_restored_source_loss(&id);
}

#[tokio::test]
async fn duplicates_and_unknown_ids_are_rejected() {
    let temp = TempDir::new().unwrap();
    let mut engine =
        Engine::start_simulated_delayed(test_config(&temp), 1, 1, Duration::from_millis(50))
            .unwrap();
    let handle = engine.handle();
    let request = AddRequest::from_magnet(primary_magnet());
    handle.add(request.clone()).await.unwrap();
    assert!(matches!(
        handle.add(request).await,
        Err(EngineError::DuplicateDownload(_))
    ));
    let missing = DownloadId::from_str("ffffffffffffffffffffffffffffffffffffffff").unwrap();
    assert!(matches!(
        handle.pause(missing).await,
        Err(EngineError::DownloadNotFound(_))
    ));
    engine.shutdown().await.unwrap();
}
