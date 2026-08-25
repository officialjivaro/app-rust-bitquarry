use std::future::Future;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use serde::Serialize;
use tokio::sync::watch;
use tokio::task::JoinHandle;

const UPNP_LEASE_SECONDS: u32 = 3_600;
const NAT_PMP_LEASE_SECONDS: u32 = 7_200;
const RETRY_DELAY: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum MappingState {
    #[default]
    Disabled,
    Pending,
    Active,
    Error,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProtocolMappingStatus {
    pub state: MappingState,
    pub message: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PortMappingStatus {
    pub upnp: ProtocolMappingStatus,
    pub nat_pmp: ProtocolMappingStatus,
}

#[derive(Clone, Copy)]
enum Kind {
    Upnp,
    NatPmp,
}

pub struct PortMappingController {
    cancel: watch::Sender<bool>,
    tasks: Vec<JoinHandle<()>>,
}

impl PortMappingController {
    pub fn start(upnp: bool, nat_pmp: bool, port: u16) -> (Self, Arc<RwLock<PortMappingStatus>>) {
        let status = Arc::new(RwLock::new(PortMappingStatus::default()));
        let (cancel, receiver) = watch::channel(false);
        let mut tasks = Vec::new();
        if upnp {
            set_status(
                &status,
                Kind::Upnp,
                MappingState::Pending,
                "UPnP mapping pending.",
            );
            tasks.push(tokio::spawn(run_upnp(
                port,
                status.clone(),
                receiver.clone(),
            )));
        }
        if nat_pmp {
            set_status(
                &status,
                Kind::NatPmp,
                MappingState::Pending,
                "NAT-PMP mapping pending.",
            );
            tasks.push(tokio::spawn(run_nat_pmp(port, status.clone(), receiver)));
        }
        (Self { cancel, tasks }, status)
    }

    pub async fn shutdown(&mut self) {
        let _ = self.cancel.send(true);
        for task in self.tasks.drain(..) {
            let _ = tokio::time::timeout(Duration::from_secs(4), task).await;
        }
    }
}

async fn run_upnp(
    port: u16,
    status: Arc<RwLock<PortMappingStatus>>,
    mut cancel: watch::Receiver<bool>,
) {
    loop {
        let gateway = match igd_next::aio::tokio::search_gateway(igd_next::SearchOptions {
            timeout: Some(Duration::from_secs(8)),
            single_search_timeout: Some(Duration::from_secs(3)),
            ..igd_next::SearchOptions::default()
        })
        .await
        {
            Ok(gateway) => Arc::new(gateway),
            Err(_) => {
                set_status(
                    &status,
                    Kind::Upnp,
                    MappingState::Error,
                    "UPnP gateway not found; retrying.",
                );
                if wait_or_cancel(RETRY_DELAY, &mut cancel).await {
                    return;
                }
                continue;
            }
        };
        let local_ip = match local_ip_for(gateway.addr).await {
            Ok(ip) => ip,
            Err(_) => {
                set_status(
                    &status,
                    Kind::Upnp,
                    MappingState::Error,
                    "UPnP local address could not be determined; retrying.",
                );
                if wait_or_cancel(RETRY_DELAY, &mut cancel).await {
                    return;
                }
                continue;
            }
        };
        let local_addr = SocketAddr::new(local_ip, port);
        let refresh_gateway = gateway.clone();
        let remove_gateway = gateway;
        maintain_mapping(
            Kind::Upnp,
            status,
            &mut cancel,
            Duration::from_secs(u64::from(UPNP_LEASE_SECONDS / 2)),
            RETRY_DELAY,
            "UPnP mapping active.",
            "UPnP mapping failed; retrying.",
            move || {
                let gateway = refresh_gateway.clone();
                async move {
                    gateway
                        .add_port(
                            igd_next::PortMappingProtocol::TCP,
                            port,
                            local_addr,
                            UPNP_LEASE_SECONDS,
                            "BitQuarry",
                        )
                        .await
                        .is_ok()
                }
            },
            move || {
                let gateway = remove_gateway.clone();
                async move {
                    let _ = gateway
                        .remove_port(igd_next::PortMappingProtocol::TCP, port)
                        .await;
                }
            },
        )
        .await;
        return;
    }
}

async fn run_nat_pmp(
    port: u16,
    status: Arc<RwLock<PortMappingStatus>>,
    mut cancel: watch::Receiver<bool>,
) {
    loop {
        let client = match natpmp::new_tokio_natpmp().await {
            Ok(client) => Arc::new(client),
            Err(_) => {
                set_status(
                    &status,
                    Kind::NatPmp,
                    MappingState::Error,
                    "NAT-PMP gateway not found; retrying.",
                );
                if wait_or_cancel(RETRY_DELAY, &mut cancel).await {
                    return;
                }
                continue;
            }
        };
        let refresh_client = client.clone();
        let remove_client = client;
        maintain_mapping(
            Kind::NatPmp,
            status,
            &mut cancel,
            Duration::from_secs(u64::from(NAT_PMP_LEASE_SECONDS / 2)),
            RETRY_DELAY,
            "NAT-PMP mapping active.",
            "NAT-PMP mapping failed; retrying.",
            move || {
                let client = refresh_client.clone();
                async move { request_nat_pmp_mapping(&client, port, NAT_PMP_LEASE_SECONDS).await }
            },
            move || {
                let client = remove_client.clone();
                async move {
                    let _ = request_nat_pmp_mapping(&client, port, 0).await;
                }
            },
        )
        .await;
        return;
    }
}

#[allow(clippy::too_many_arguments)]
async fn maintain_mapping<Refresh, RefreshFuture, Remove, RemoveFuture>(
    kind: Kind,
    status: Arc<RwLock<PortMappingStatus>>,
    cancel: &mut watch::Receiver<bool>,
    renew_delay: Duration,
    retry_delay: Duration,
    active_message: &'static str,
    failure_message: &'static str,
    mut refresh: Refresh,
    mut remove: Remove,
) where
    Refresh: FnMut() -> RefreshFuture,
    RefreshFuture: Future<Output = bool>,
    Remove: FnMut() -> RemoveFuture,
    RemoveFuture: Future<Output = ()>,
{
    loop {
        let active = refresh().await;
        set_status(
            &status,
            kind,
            if active {
                MappingState::Active
            } else {
                MappingState::Error
            },
            if active {
                active_message
            } else {
                failure_message
            },
        );
        let delay = if active { renew_delay } else { retry_delay };
        if wait_or_cancel(delay, cancel).await {
            remove().await;
            return;
        }
    }
}

async fn request_nat_pmp_mapping<S>(
    client: &natpmp::NatpmpAsync<S>,
    port: u16,
    lifetime: u32,
) -> bool
where
    S: natpmp::AsyncUdpSocket,
{
    if client
        .send_port_mapping_request(natpmp::Protocol::TCP, port, port, lifetime)
        .await
        .is_err()
    {
        return false;
    }
    matches!(
        tokio::time::timeout(Duration::from_secs(4), client.read_response_or_retry()).await,
        Ok(Ok(natpmp::Response::TCP(response)))
            if response.private_port() == port
                && (lifetime == 0 || response.public_port() != 0)
    )
}

async fn local_ip_for(gateway: SocketAddr) -> std::io::Result<IpAddr> {
    let bind = if gateway.is_ipv4() {
        "0.0.0.0:0"
    } else {
        "[::]:0"
    };
    let socket = tokio::net::UdpSocket::bind(bind).await?;
    socket.connect(gateway).await?;
    Ok(socket.local_addr()?.ip())
}

async fn wait_or_cancel(delay: Duration, cancel: &mut watch::Receiver<bool>) -> bool {
    if *cancel.borrow() {
        return true;
    }
    tokio::select! {
        _ = tokio::time::sleep(delay) => false,
        changed = cancel.changed() => changed.is_err() || *cancel.borrow(),
    }
}

fn set_status(status: &RwLock<PortMappingStatus>, kind: Kind, state: MappingState, message: &str) {
    let mut status = status
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let target = match kind {
        Kind::Upnp => &mut status.upnp,
        Kind::NatPmp => &mut status.nat_pmp,
    };
    target.state = state;
    target.message = message.to_owned();
}

#[cfg(test)]
fn status_is_active(status: &RwLock<PortMappingStatus>, kind: Kind) -> bool {
    let status = status
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    match kind {
        Kind::Upnp => status.upnp.state == MappingState::Active,
        Kind::NatPmp => status.nat_pmp.state == MappingState::Active,
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Kind, MappingState, PortMappingStatus, maintain_mapping, set_status, status_is_active,
    };
    use std::collections::VecDeque;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex, RwLock};
    use std::time::Duration;
    use tokio::sync::watch;

    #[test]
    fn statuses_are_independent() {
        let status = RwLock::new(PortMappingStatus::default());
        set_status(&status, Kind::Upnp, MappingState::Active, "active");
        assert!(status_is_active(&status, Kind::Upnp));
        assert!(!status_is_active(&status, Kind::NatPmp));
    }

    #[tokio::test]
    async fn mapping_lease_retries_renews_and_is_removed_on_shutdown() {
        let status = Arc::new(RwLock::new(PortMappingStatus::default()));
        let outcomes = Arc::new(Mutex::new(VecDeque::from([false, true, true])));
        let refreshes = Arc::new(AtomicUsize::new(0));
        let removals = Arc::new(AtomicUsize::new(0));
        let (cancel_tx, mut cancel_rx) = watch::channel(false);
        let task_status = status.clone();
        let task_outcomes = outcomes.clone();
        let task_refreshes = refreshes.clone();
        let task_removals = removals.clone();
        let task = tokio::spawn(async move {
            maintain_mapping(
                Kind::Upnp,
                task_status,
                &mut cancel_rx,
                Duration::from_millis(10),
                Duration::from_millis(10),
                "active",
                "retrying",
                move || {
                    task_refreshes.fetch_add(1, Ordering::SeqCst);
                    let outcome = task_outcomes.lock().unwrap().pop_front().unwrap_or(true);
                    async move { outcome }
                },
                move || {
                    task_removals.fetch_add(1, Ordering::SeqCst);
                    async {}
                },
            )
            .await;
        });

        tokio::time::timeout(Duration::from_secs(1), async {
            while refreshes.load(Ordering::SeqCst) < 3 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("mapping did not retry and renew");
        assert!(status_is_active(&status, Kind::Upnp));
        cancel_tx.send(true).unwrap();
        task.await.unwrap();
        assert_eq!(removals.load(Ordering::SeqCst), 1);
    }
}
