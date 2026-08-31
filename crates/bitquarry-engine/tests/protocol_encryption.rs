use std::{
    net::{TcpListener, UdpSocket},
    process::{Child, Command, Stdio},
    time::Duration,
};

use bitquarry_engine::{AddRequest, DownloadStatus, Engine, EngineConfig, RemoveOptions};
use librqbit::{
    AddTorrent, AddTorrentOptions, ConnectionOptions, CreateTorrentOptions, ListenerMode,
    ListenerOptions, ProtocolEncryptionMode, Session, SessionOptions, create_torrent,
    spawn_utils::BlockingSpawner,
};
use tempfile::TempDir;
use tokio::time::timeout;

const TEST_TIMEOUT: Duration = Duration::from_secs(20);

fn available_tcp_port() -> u16 {
    let listener = TcpListener::bind(("127.0.0.1", 0)).expect("reserve loopback TCP port");
    listener
        .local_addr()
        .expect("read loopback TCP port")
        .port()
}

fn available_udp_port() -> u16 {
    let socket = UdpSocket::bind(("127.0.0.1", 0)).expect("reserve loopback UDP port");
    socket.local_addr().expect("read loopback UDP port").port()
}

fn utp_session_options(port: u16) -> SessionOptions {
    SessionOptions {
        dht: None,
        persistence: None,
        listen: Some(ListenerOptions {
            mode: ListenerMode::UtpOnly,
            listen_addr: ([127, 0, 0, 1], port).into(),
            announce_port: Some(port),
            ipv4_only: true,
            ..ListenerOptions::default()
        }),
        connect: Some(ConnectionOptions {
            enable_tcp: false,
            ..ConnectionOptions::default()
        }),
        protocol_encryption: ProtocolEncryptionMode::Require,
        ..SessionOptions::default()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn required_protocol_encryption_transfers_a_verified_piece_over_utp() {
    timeout(TEST_TIMEOUT, exercise_required_utp_transfer())
        .await
        .expect("encrypted uTP transfer timed out");
}

async fn exercise_required_utp_transfer() {
    let temp = TempDir::new().expect("create protocol-encryption test directory");
    let seed_dir = temp.path().join("seed");
    let download_dir = temp.path().join("download");
    tokio::fs::create_dir_all(&seed_dir)
        .await
        .expect("create seed directory");
    let expected = (0..20_003)
        .map(|index| ((index * 17 + 11) % 251) as u8)
        .collect::<Vec<_>>();
    let source = seed_dir.join("encrypted-utp.bin");
    tokio::fs::write(&source, &expected)
        .await
        .expect("write deterministic payload");
    let torrent = create_torrent(
        &source,
        CreateTorrentOptions {
            name: None,
            trackers: Vec::new(),
            piece_length: Some(4 * 1024),
        },
        &BlockingSpawner::new(1),
    )
    .await
    .expect("create deterministic torrent");
    let torrent_bytes = torrent.as_bytes().expect("serialize torrent");

    let seeder_port = available_udp_port();
    let downloader_port = loop {
        let candidate = available_udp_port();
        if candidate != seeder_port {
            break candidate;
        }
    };
    let seeder = Session::new_with_opts(seed_dir.clone(), utp_session_options(seeder_port))
        .await
        .expect("start encrypted uTP seeder");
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
        .expect("add seed torrent")
        .into_handle()
        .expect("seeder handle");
    seed_handle
        .wait_until_completed()
        .await
        .expect("verify seed payload");

    let downloader =
        Session::new_with_opts(download_dir.clone(), utp_session_options(downloader_port))
            .await
            .expect("start encrypted uTP downloader");
    let download_handle = downloader
        .add_torrent(
            AddTorrent::from_bytes(torrent_bytes),
            Some(AddTorrentOptions {
                output_folder: Some(download_dir.to_string_lossy().into_owned()),
                overwrite: true,
                initial_peers: Some(vec![([127, 0, 0, 1], seeder_port).into()]),
                ..AddTorrentOptions::default()
            }),
        )
        .await
        .expect("add encrypted uTP download")
        .into_handle()
        .expect("downloader handle");
    download_handle
        .wait_until_completed()
        .await
        .expect("download and verify encrypted uTP payload");

    assert_eq!(
        tokio::fs::read(download_dir.join("encrypted-utp.bin"))
            .await
            .expect("read downloaded payload"),
        expected
    );

    downloader.stop().await;
    seeder.stop().await;
}

struct ChildGuard(Option<Child>);

impl Drop for ChildGuard {
    fn drop(&mut self) {
        if let Some(child) = self.0.as_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[cfg(windows)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "manual reference-client interoperability check"]
async fn transmission_required_encryption_interoperates_without_retained_payload() {
    let daemon_path = std::env::var_os("BITQUARRY_TRANSMISSION_DAEMON")
        .expect("BITQUARRY_TRANSMISSION_DAEMON must name a verified executable");
    let remote_path = std::env::var_os("BITQUARRY_TRANSMISSION_REMOTE")
        .expect("BITQUARRY_TRANSMISSION_REMOTE must name a verified executable");
    timeout(
        Duration::from_secs(40),
        exercise_transmission_interoperability(&daemon_path, &remote_path),
    )
    .await
    .expect("Transmission interoperability test timed out");
}

#[cfg(windows)]
async fn exercise_transmission_interoperability(
    daemon_path: &std::ffi::OsStr,
    remote_path: &std::ffi::OsStr,
) {
    let temp = TempDir::new().expect("create Transmission interoperability directory");
    let seed_dir = temp.path().join("seed");
    let download_dir = temp.path().join("download");
    let state_dir = temp.path().join("state");
    let transmission_config = temp.path().join("transmission");
    tokio::fs::create_dir_all(&seed_dir)
        .await
        .expect("create Transmission seed directory");
    let expected = (0..24_019)
        .map(|index| ((index * 29 + 7) % 251) as u8)
        .collect::<Vec<_>>();
    let source = seed_dir.join("transmission-mse.bin");
    tokio::fs::write(&source, &expected)
        .await
        .expect("write Transmission seed payload");
    let torrent = create_torrent(
        &source,
        CreateTorrentOptions {
            name: None,
            trackers: Vec::new(),
            piece_length: Some(4 * 1024),
        },
        &BlockingSpawner::new(1),
    )
    .await
    .expect("create Transmission test torrent");
    let torrent_path = temp.path().join("transmission-mse.torrent");
    tokio::fs::write(
        &torrent_path,
        torrent
            .as_bytes()
            .expect("serialize Transmission test torrent"),
    )
    .await
    .expect("write Transmission test torrent");

    let peer_port = available_tcp_port();
    let rpc_port = loop {
        let candidate = available_tcp_port();
        if candidate != peer_port {
            break candidate;
        }
    };
    let child = Command::new(daemon_path)
        .args([
            "--foreground",
            "--no-auth",
            "--no-dht",
            "--no-lpd",
            "--no-portmap",
            "--encryption-required",
            "--preferred-transports",
            "tcp",
            "--log-level",
            "warn",
            "--config-dir",
        ])
        .arg(&transmission_config)
        .arg("--download-dir")
        .arg(&seed_dir)
        .arg("--peerport")
        .arg(peer_port.to_string())
        .arg("--port")
        .arg(rpc_port.to_string())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("start verified Transmission daemon");
    let mut daemon = ChildGuard(Some(child));
    let rpc = format!("127.0.0.1:{rpc_port}");

    let mut ready = false;
    for _ in 0..50 {
        let status = Command::new(remote_path)
            .args([&rpc, "--list"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .expect("probe Transmission RPC");
        if status.success() {
            ready = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(ready, "Transmission RPC did not become ready");

    let add = Command::new(remote_path)
        .arg(&rpc)
        .arg("--download-dir")
        .arg(&seed_dir)
        .arg("--add")
        .arg(&torrent_path)
        .output()
        .expect("add torrent to Transmission");
    assert!(
        add.status.success(),
        "Transmission rejected the test torrent: {}",
        String::from_utf8_lossy(&add.stderr)
    );

    let mut seeding = false;
    for _ in 0..100 {
        let list = Command::new(remote_path)
            .args([&rpc, "--list"])
            .output()
            .expect("read Transmission torrent status");
        let output = String::from_utf8_lossy(&list.stdout);
        if output.contains("100%") {
            seeding = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(
        seeding,
        "Transmission did not verify the local seed payload"
    );

    let mut config = EngineConfig::new(&download_dir, &state_dir);
    config.enable_dht = false;
    config.enable_pex = false;
    config.enable_lsd = false;
    config.listen_port = None;
    config.resume_on_start = false;
    config.stop_seeding_when_complete = true;
    config.stats_poll_interval = Duration::from_millis(20);
    config.protocol_encryption = ProtocolEncryptionMode::Require;
    let mut engine = Engine::start(config).await.expect("start BitQuarry engine");
    let magnet = format!(
        "magnet:?xt=urn:btih:{}&dn=transmission-mse.bin&x.pe=127.0.0.1:{peer_port}",
        torrent.info_hash().as_string()
    );
    let handle = engine.handle();
    let id = handle
        .add(AddRequest::from_magnet(magnet))
        .await
        .expect("BitQuarry rejected the Transmission magnet");
    let mut snapshots = handle.watch_snapshots();
    loop {
        let snapshot = snapshots.borrow_and_update().clone();
        if let Some(download) = snapshot.get(&id) {
            if download.status == DownloadStatus::Completed {
                break;
            }
            assert_ne!(
                download.status,
                DownloadStatus::Error,
                "Transmission interoperability failed: {:?}",
                download.error
            );
        }
        snapshots
            .changed()
            .await
            .expect("BitQuarry stopped before the Transmission transfer completed");
    }
    assert_eq!(
        tokio::fs::read(download_dir.join("transmission-mse.bin"))
            .await
            .expect("read Transmission interoperability payload"),
        expected
    );
    engine.shutdown().await.expect("stop BitQuarry engine");

    let _ = Command::new(remote_path).args([&rpc, "--exit"]).status();
    if let Some(mut child) = daemon.0.take() {
        let _ = child.wait();
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "manual bounded legal public-swarm check"]
async fn public_swarm_required_encryption_downloads_a_verified_piece_then_deletes_it() {
    let torrent_path = std::env::var_os("BITQUARRY_PUBLIC_TORRENT")
        .expect("BITQUARRY_PUBLIC_TORRENT must name an approved legal .torrent file");
    timeout(
        Duration::from_secs(120),
        exercise_bounded_public_swarm(&torrent_path),
    )
    .await
    .expect("public-swarm encryption check timed out");
}

async fn exercise_bounded_public_swarm(torrent_path: &std::ffi::OsStr) {
    let temp = TempDir::new().expect("create public-swarm test directory");
    let torrent_bytes = tokio::fs::read(torrent_path)
        .await
        .expect("read approved public torrent");
    assert!(torrent_bytes.len() <= 2 * 1024 * 1024);

    let mut config = EngineConfig::new(temp.path().join("download"), temp.path().join("state"));
    config.enable_dht = true;
    config.enable_pex = true;
    config.enable_lsd = false;
    config.listen_port = None;
    config.resume_on_start = false;
    config.stop_seeding_when_complete = true;
    config.stats_poll_interval = Duration::from_millis(100);
    config.protocol_encryption = ProtocolEncryptionMode::Require;
    let mut engine = Engine::start(config).await.expect("start BitQuarry engine");
    let handle = engine.handle();
    let id = handle
        .add(AddRequest::from_torrent_bytes(torrent_bytes))
        .await
        .expect("add approved public torrent");
    let mut snapshots = handle.watch_snapshots();
    let verified_bytes = loop {
        let snapshot = snapshots.borrow_and_update().clone();
        if let Some(download) = snapshot.get(&id) {
            if download.progress.downloaded_bytes > 0 {
                break download.progress.downloaded_bytes;
            }
            assert_ne!(
                download.status,
                DownloadStatus::Error,
                "public-swarm encryption check failed: {:?}",
                download.error
            );
        }
        snapshots
            .changed()
            .await
            .expect("BitQuarry stopped during public-swarm check");
    };
    assert!(verified_bytes > 0);

    handle
        .remove(id, RemoveOptions { delete_data: true })
        .await
        .expect("delete bounded public-swarm payload");
    engine.shutdown().await.expect("stop BitQuarry engine");
}
