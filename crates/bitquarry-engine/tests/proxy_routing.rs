use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bitquarry_engine::{AddRequest, DownloadSource, Engine, EngineConfig, ProtocolEncryptionMode};
use librqbit::{CreateTorrentOptions, create_torrent, spawn_utils::BlockingSpawner};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream, UdpSocket};

const STEP_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, PartialEq, Eq)]
struct ConnectRecord {
    atyp: u8,
    host: String,
    port: u16,
}

async fn tiny_torrent(temp: &TempDir, trackers: Vec<String>) -> (Vec<u8>, String) {
    let source = temp.path().join("strict-routing.bin");
    tokio::fs::write(&source, b"BitQuarry strict routing fixture")
        .await
        .unwrap();
    let torrent = create_torrent(
        &source,
        CreateTorrentOptions {
            name: None,
            trackers,
            piece_length: Some(16 * 1024),
        },
        &BlockingSpawner::new(1),
    )
    .await
    .unwrap();
    (
        torrent.as_bytes().unwrap().to_vec(),
        torrent.info_hash().as_string(),
    )
}

async fn run_tracker(listener: TcpListener, peer_port: u16) {
    let Ok((mut socket, _)) = listener.accept().await else {
        return;
    };
    let mut request = [0_u8; 4096];
    let _ = socket.read(&mut request).await;
    let mut body = b"d8:completei1e10:incompletei0e8:intervali60e5:peers6:".to_vec();
    body.extend_from_slice(&[127, 0, 0, 1]);
    body.extend_from_slice(&peer_port.to_be_bytes());
    body.push(b'e');
    let mut response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )
    .into_bytes();
    response.extend_from_slice(&body);
    let _ = socket.write_all(&response).await;
}

async fn run_socks_proxy(
    listener: TcpListener,
    tracker_address: SocketAddr,
    records: Arc<Mutex<Vec<ConnectRecord>>>,
) {
    loop {
        let Ok((stream, _)) = listener.accept().await else {
            return;
        };
        let records = records.clone();
        tokio::spawn(async move {
            let _ = handle_socks_connection(stream, tracker_address, records).await;
        });
    }
}

async fn handle_socks_connection(
    mut stream: TcpStream,
    tracker_address: SocketAddr,
    records: Arc<Mutex<Vec<ConnectRecord>>>,
) -> std::io::Result<()> {
    let mut greeting = [0_u8; 2];
    stream.read_exact(&mut greeting).await?;
    if greeting[0] != 0x05 {
        return Ok(());
    }
    let mut methods = vec![0; usize::from(greeting[1])];
    stream.read_exact(&mut methods).await?;
    if !methods.contains(&0x00) {
        stream.write_all(&[0x05, 0xff]).await?;
        return Ok(());
    }
    stream.write_all(&[0x05, 0x00]).await?;

    let mut header = [0_u8; 4];
    stream.read_exact(&mut header).await?;
    if header[0] != 0x05 || header[1] != 0x01 {
        return Ok(());
    }
    let (host, port) = match header[3] {
        0x01 => {
            let mut address = [0_u8; 4];
            stream.read_exact(&mut address).await?;
            let port = stream.read_u16().await?;
            (std::net::Ipv4Addr::from(address).to_string(), port)
        }
        0x03 => {
            let length = stream.read_u8().await?;
            let mut address = vec![0; usize::from(length)];
            stream.read_exact(&mut address).await?;
            let port = stream.read_u16().await?;
            (String::from_utf8_lossy(&address).into_owned(), port)
        }
        0x04 => {
            let mut address = [0_u8; 16];
            stream.read_exact(&mut address).await?;
            let port = stream.read_u16().await?;
            (std::net::Ipv6Addr::from(address).to_string(), port)
        }
        _ => return Ok(()),
    };
    records.lock().unwrap().push(ConnectRecord {
        atyp: header[3],
        host: host.clone(),
        port,
    });

    if host != "tracker.bitquarry.invalid" {
        stream
            .write_all(&[0x05, 0x05, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
            .await?;
        return Ok(());
    }
    let mut upstream = TcpStream::connect(tracker_address).await?;
    stream
        .write_all(&[0x05, 0x00, 0x00, 0x01, 127, 0, 0, 1, 0, 0])
        .await?;
    let _ = tokio::io::copy_bidirectional(&mut stream, &mut upstream).await;
    Ok(())
}

fn strict_config(temp: &TempDir, proxy_port: u16) -> EngineConfig {
    let mut config = EngineConfig::new(temp.path().join("downloads"), temp.path().join("state"));
    config.enable_dht = false;
    config.enable_pex = true;
    config.enable_lsd = false;
    config.listen_port = None;
    config.socks_proxy_url = Some(format!("socks5h://127.0.0.1:{proxy_port}"));
    config.disable_udp_trackers = true;
    config.resume_on_start = false;
    config.metadata_timeout = Duration::from_millis(600);
    config.stats_poll_interval = Duration::from_millis(20);
    config
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn strict_proxy_routes_domains_and_peers_without_tcp_or_udp_fallback() {
    let temp = TempDir::new().unwrap();
    let direct_peer = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let peer_port = direct_peer.local_addr().unwrap().port();
    let udp = UdpSocket::bind(("127.0.0.1", 0)).await.unwrap();
    let udp_port = udp.local_addr().unwrap().port();
    let tracker = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let tracker_address = tracker.local_addr().unwrap();
    let tracker_task = tokio::spawn(run_tracker(tracker, peer_port));
    let proxy = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let proxy_port = proxy.local_addr().unwrap().port();
    let records = Arc::new(Mutex::new(Vec::new()));
    let proxy_task = tokio::spawn(run_socks_proxy(proxy, tracker_address, records.clone()));
    let (tracked, _) = tiny_torrent(
        &temp,
        vec![
            format!(
                "http://tracker.bitquarry.invalid:{}/announce",
                tracker_address.port()
            ),
            format!("udp://127.0.0.1:{udp_port}/announce"),
        ],
    )
    .await;

    let mut engine = Engine::start(strict_config(&temp, proxy_port))
        .await
        .unwrap();
    engine
        .handle()
        .add(AddRequest::from_torrent_bytes(tracked))
        .await
        .unwrap();

    tokio::time::timeout(STEP_TIMEOUT, async {
        loop {
            let current = records.lock().unwrap().clone();
            let tracker_seen = current
                .iter()
                .any(|record| record.atyp == 0x03 && record.host == "tracker.bitquarry.invalid");
            let peer_seen = current
                .iter()
                .any(|record| record.host == "127.0.0.1" && record.port == peer_port);
            if tracker_seen && peer_seen {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("proxy did not observe both tracker and peer destinations");

    assert!(
        tokio::time::timeout(Duration::from_millis(200), direct_peer.accept())
            .await
            .is_err(),
        "peer TCP bypassed the SOCKS5 proxy"
    );
    let mut datagram = [0_u8; 2048];
    assert!(
        tokio::time::timeout(Duration::from_millis(200), udp.recv_from(&mut datagram))
            .await
            .is_err(),
        "a UDP tracker was contacted in strict mode"
    );

    engine.shutdown().await.unwrap();
    tracker_task.await.unwrap();
    proxy_task.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unavailable_proxy_receives_attempts_without_direct_target_fallback() {
    let temp = TempDir::new().unwrap();
    let direct_tracker = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let tracker_port = direct_tracker.local_addr().unwrap().port();
    let direct_peer = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let peer_port = direct_peer.local_addr().unwrap().port();
    let proxy = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let proxy_port = proxy.local_addr().unwrap().port();
    let proxy_attempts = Arc::new(AtomicUsize::new(0));
    let observed = proxy_attempts.clone();
    let proxy_task = tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = proxy.accept().await else {
                return;
            };
            observed.fetch_add(1, Ordering::SeqCst);
            drop(stream);
        }
    });

    let mut engine = Engine::start(strict_config(&temp, proxy_port))
        .await
        .unwrap();
    let handle = engine.handle();
    let (tracked, info_hash) = tiny_torrent(
        &temp,
        vec![
            format!("http://127.0.0.1:{tracker_port}/announce"),
            "udp://127.0.0.1:9/announce".into(),
        ],
    )
    .await;
    handle
        .add(AddRequest::from_torrent_bytes(tracked))
        .await
        .unwrap();
    let magnet =
        format!("magnet:?xt=urn:btih:{info_hash}&dn=strict-routing.bin&x.pe=127.0.0.1:{peer_port}");
    let _ = handle.inspect(DownloadSource::Magnet(magnet)).await;
    tokio::time::sleep(Duration::from_millis(150)).await;

    assert!(proxy_attempts.load(Ordering::SeqCst) > 0);
    assert!(
        tokio::time::timeout(Duration::from_millis(150), direct_tracker.accept())
            .await
            .is_err(),
        "HTTP tracker bypassed the unavailable proxy"
    );
    assert!(
        tokio::time::timeout(Duration::from_millis(150), direct_peer.accept())
            .await
            .is_err(),
        "explicit peer bypassed the unavailable proxy"
    );

    engine.shutdown().await.unwrap();
    proxy_task.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn preferred_encryption_retries_plaintext_through_the_same_socks_proxy() {
    let temp = TempDir::new().unwrap();
    let direct_peer = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let peer_port = direct_peer.local_addr().unwrap().port();
    let proxy = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let proxy_port = proxy.local_addr().unwrap().port();
    let encrypted_attempts = Arc::new(AtomicUsize::new(0));
    let plaintext_attempts = Arc::new(AtomicUsize::new(0));
    let encrypted_observed = encrypted_attempts.clone();
    let plaintext_observed = plaintext_attempts.clone();
    let proxy_task = tokio::spawn(async move {
        for attempt in 0..2 {
            let (mut stream, _) = proxy.accept().await.unwrap();
            let mut greeting = [0u8; 2];
            stream.read_exact(&mut greeting).await.unwrap();
            let mut methods = vec![0u8; usize::from(greeting[1])];
            stream.read_exact(&mut methods).await.unwrap();
            stream.write_all(&[0x05, 0x00]).await.unwrap();

            let mut header = [0u8; 4];
            stream.read_exact(&mut header).await.unwrap();
            assert_eq!(&header, &[0x05, 0x01, 0x00, 0x01]);
            let mut destination = [0u8; 6];
            stream.read_exact(&mut destination).await.unwrap();
            assert_eq!(&destination[..4], &[127, 0, 0, 1]);
            assert_eq!(
                u16::from_be_bytes([destination[4], destination[5]]),
                peer_port
            );
            stream
                .write_all(&[0x05, 0x00, 0x00, 0x01, 127, 0, 0, 1, 0, 0])
                .await
                .unwrap();

            if attempt == 0 {
                let mut dh_public = [0u8; 96];
                stream.read_exact(&mut dh_public).await.unwrap();
                assert_ne!(&dh_public[..20], b"\x13BitTorrent protocol");
                encrypted_observed.fetch_add(1, Ordering::SeqCst);
            } else {
                let mut protocol = [0u8; 20];
                stream.read_exact(&mut protocol).await.unwrap();
                assert_eq!(&protocol, b"\x13BitTorrent protocol");
                plaintext_observed.fetch_add(1, Ordering::SeqCst);
            }
        }
    });

    let (_, info_hash) = tiny_torrent(&temp, Vec::new()).await;
    let mut config = strict_config(&temp, proxy_port);
    config.protocol_encryption = ProtocolEncryptionMode::Prefer;
    config.metadata_timeout = Duration::from_secs(3);
    let mut engine = Engine::start(config).await.unwrap();
    let magnet =
        format!("magnet:?xt=urn:btih:{info_hash}&dn=proxy-fallback.bin&x.pe=127.0.0.1:{peer_port}");
    let _ = engine
        .handle()
        .inspect(DownloadSource::Magnet(magnet))
        .await;

    tokio::time::timeout(STEP_TIMEOUT, proxy_task)
        .await
        .expect("SOCKS proxy did not receive both peer attempts")
        .unwrap();
    assert_eq!(encrypted_attempts.load(Ordering::SeqCst), 1);
    assert_eq!(plaintext_attempts.load(Ordering::SeqCst), 1);
    assert!(
        tokio::time::timeout(Duration::from_millis(150), direct_peer.accept())
            .await
            .is_err(),
        "plaintext retry bypassed the SOCKS5 proxy"
    );

    engine.shutdown().await.unwrap();
}
