use std::net::TcpListener;
use std::ops::Range;
use std::time::Duration;

use bitquarry_engine::{AddRequest, DownloadStatus, Engine, EngineConfig, RemoveOptions};
use librqbit::{
    AddTorrent, AddTorrentOptions, CreateTorrentOptions, ListenerMode, ListenerOptions,
    ProtocolEncryptionMode, Session, SessionOptions, create_torrent, spawn_utils::BlockingSpawner,
};
use tempfile::TempDir;
use tokio::time::timeout;

const TEST_TIMEOUT: Duration = Duration::from_secs(20);
const STEP_TIMEOUT: Duration = Duration::from_secs(8);

fn available_listen_port() -> Range<u16> {
    loop {
        let listener = TcpListener::bind(("0.0.0.0", 0)).expect("reserve a loopback test port");
        let port = listener.local_addr().expect("read test port").port();
        drop(listener);
        if port < u16::MAX {
            return port..port + 1;
        }
    }
}

fn payload() -> Vec<u8> {
    // Avoid an exact piece boundary: librqbit's test torrent builder emits an
    // extra empty-piece hash for exact multiples, which strict BEP 3 parsing
    // correctly rejects.
    (0..(32 * 1024 + 17))
        .map(|index| ((index * 31 + 17) % 251) as u8)
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn downloads_from_magnet_and_torrent_inputs_with_local_peer_discovery() {
    timeout(TEST_TIMEOUT, exercise_local_download())
        .await
        .expect("local BitTorrent transfer timed out");
}

fn torrent_with_announce(torrent: &[u8], announce: &str) -> Vec<u8> {
    assert_eq!(torrent.first(), Some(&b'd'));
    let mut result = format!("d8:announce{}:{announce}", announce.len()).into_bytes();
    result.extend_from_slice(&torrent[1..]);
    result
}

async fn run_compact_tracker(listener: tokio::net::TcpListener, peer_port: u16) {
    loop {
        let Ok((socket, _)) = listener.accept().await else {
            return;
        };
        if socket.readable().await.is_err() {
            continue;
        }
        let mut request = [0_u8; 4096];
        if socket.try_read(&mut request).is_err() {
            continue;
        }
        let mut body = b"d8:completei1e10:incompletei0e8:intervali1e5:peers6:".to_vec();
        body.extend_from_slice(&[127, 0, 0, 1]);
        body.extend_from_slice(&peer_port.to_be_bytes());
        body.push(b'e');
        let mut response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .into_bytes();
        response.extend_from_slice(&body);
        let mut written = 0;
        while written < response.len() {
            if socket.writable().await.is_err() {
                break;
            }
            match socket.try_write(&response[written..]) {
                Ok(0) => break,
                Ok(count) => written += count,
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(_) => break,
            }
        }
    }
}

async fn exercise_local_download() {
    let temp = TempDir::new().expect("create integration-test directory");
    let seed_dir = temp.path().join("seed");
    let download_dir = temp.path().join("download");
    let state_dir = temp.path().join("state");
    tokio::fs::create_dir_all(&seed_dir)
        .await
        .expect("create seed directory");

    let expected = payload();
    let source_path = seed_dir.join("bitquarry-xpe.bin");
    tokio::fs::write(&source_path, &expected)
        .await
        .expect("write deterministic seed data");
    let torrent = create_torrent(
        &source_path,
        CreateTorrentOptions {
            name: None,
            trackers: Vec::new(),
            piece_length: Some(4 * 1024),
        },
        &BlockingSpawner::new(1),
    )
    .await
    .expect("create tiny torrent");
    let torrent_bytes = torrent.as_bytes().expect("serialize tiny torrent");

    let listen_port = available_listen_port().start;
    let seeder = Session::new_with_opts(
        seed_dir.clone(),
        SessionOptions {
            dht: None,
            persistence: None,
            protocol_encryption: ProtocolEncryptionMode::Require,
            listen: Some(ListenerOptions {
                mode: ListenerMode::TcpOnly,
                listen_addr: ([127, 0, 0, 1], listen_port).into(),
                announce_port: Some(listen_port),
                ipv4_only: true,
                ..ListenerOptions::default()
            }),
            ..SessionOptions::default()
        },
    )
    .await
    .expect("start local seeder");
    let seed_handle = seeder
        .add_torrent(
            AddTorrent::from_bytes(torrent_bytes.clone()),
            Some(AddTorrentOptions {
                output_folder: Some(seed_dir.to_string_lossy().into_owned()),
                overwrite: true,
                ..AddTorrentOptions::default()
            }),
        )
        .await
        .expect("add torrent to local seeder")
        .into_handle()
        .expect("seeder returned a managed torrent");
    timeout(STEP_TIMEOUT, seed_handle.wait_until_completed())
        .await
        .expect("seeder did not verify its data in time")
        .expect("seeder failed while verifying its data");

    let peer_port = seeder
        .announce_port()
        .expect("seeder did not open a peer listener");
    let magnet = format!(
        "magnet:?xt=urn:btih:{}&dn=bitquarry-xpe.bin&x.pe=127.0.0.1:{peer_port}",
        torrent.info_hash().as_string()
    );

    let mut config = EngineConfig::new(&download_dir, &state_dir);
    config.enable_dht = false;
    config.resume_on_start = false;
    config.listen_port = None;
    config.stats_poll_interval = Duration::from_millis(20);
    config.stop_seeding_when_complete = true;
    config.protocol_encryption = ProtocolEncryptionMode::Require;
    let mut engine = Engine::start(config).await.expect("start BitQuarry engine");
    let handle = engine.handle();
    let id = timeout(STEP_TIMEOUT, handle.add(AddRequest::from_magnet(magnet)))
        .await
        .expect("BitQuarry did not resolve the explicit peer in time")
        .expect("BitQuarry rejected the local magnet");

    let mut snapshots = handle.watch_snapshots();
    let completed = timeout(STEP_TIMEOUT, async {
        loop {
            let snapshot = snapshots.borrow_and_update().clone();
            if let Some(download) = snapshot.get(&id) {
                if download.status == DownloadStatus::Completed {
                    break download.clone();
                }
                assert_ne!(
                    download.status,
                    DownloadStatus::Error,
                    "real transfer failed: {:?}",
                    download.error
                );
            }
            snapshots
                .changed()
                .await
                .expect("BitQuarry engine stopped before completion");
        }
    })
    .await
    .expect("BitQuarry did not finish the local transfer in time");

    assert_eq!(completed.info_hash, torrent.info_hash().as_string());
    assert_eq!(completed.progress.downloaded_bytes, expected.len() as u64);
    assert_eq!(completed.progress.total_bytes, expected.len() as u64);
    assert_eq!(completed.progress.fraction, 1.0);
    assert_eq!(
        tokio::fs::read(download_dir.join("bitquarry-xpe.bin"))
            .await
            .expect("read downloaded payload"),
        expected
    );

    handle
        .remove(id, RemoveOptions::default())
        .await
        .expect("remove completed magnet transfer before direct torrent add");

    let tracker_listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("bind deterministic local tracker");
    let tracker_address = tracker_listener
        .local_addr()
        .expect("read local tracker address");
    let tracker_task = tokio::spawn(run_compact_tracker(tracker_listener, peer_port));
    let tracked_torrent = torrent_with_announce(
        &torrent_bytes,
        &format!("http://{tracker_address}/announce"),
    );
    let torrent_download_dir = temp.path().join("torrent-download");
    let torrent_id = handle
        .add(
            AddRequest::from_torrent_bytes(tracked_torrent)
                .with_download_dir(&torrent_download_dir),
        )
        .await
        .expect("accept direct .torrent input");
    let direct_completed = timeout(STEP_TIMEOUT, async {
        loop {
            let snapshot = snapshots.borrow_and_update().clone();
            if let Some(download) = snapshot.get(&torrent_id) {
                if download.status == DownloadStatus::Completed {
                    break download.clone();
                }
                assert_ne!(
                    download.status,
                    DownloadStatus::Error,
                    "direct .torrent transfer failed: {:?}",
                    download.error
                );
            }
            snapshots
                .changed()
                .await
                .expect("engine stopped during direct .torrent transfer");
        }
    })
    .await
    .expect("direct .torrent transfer timed out");
    assert_eq!(direct_completed.info_hash, torrent.info_hash().as_string());
    assert_eq!(
        tokio::fs::read(torrent_download_dir.join("bitquarry-xpe.bin"))
            .await
            .expect("read direct .torrent payload"),
        expected
    );
    tracker_task.abort();

    engine.shutdown().await.expect("stop BitQuarry engine");
    seeder.stop().await;
}
