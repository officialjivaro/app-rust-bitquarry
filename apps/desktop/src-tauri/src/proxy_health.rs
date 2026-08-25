use std::sync::{Arc, RwLock};
use std::time::Duration;

use serde::Serialize;
use tauri::AppHandle;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::watch;
use tokio::task::JoinHandle;
use zeroize::Zeroizing;

use crate::settings::ProxySettings;

const PROBE_TIMEOUT: Duration = Duration::from_secs(4);
const HEALTHY_REFRESH: Duration = Duration::from_secs(30);
const FAILURE_RETRY: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProxyHealthState {
    #[default]
    Disabled,
    Checking,
    Available,
    AuthenticationFailed,
    Unreachable,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyHealthStatus {
    pub state: ProxyHealthState,
    pub message: String,
}

#[derive(Clone)]
struct ProxyEndpoint {
    host: String,
    port: u16,
    username: String,
    password: Zeroizing<String>,
}

pub struct ProxyHealthController {
    cancel: watch::Sender<bool>,
    task: Option<JoinHandle<()>>,
}

impl ProxyHealthController {
    pub fn start(
        settings: &ProxySettings,
        password: Option<String>,
        app: AppHandle,
    ) -> (Self, Arc<RwLock<ProxyHealthStatus>>) {
        let status = Arc::new(RwLock::new(ProxyHealthStatus::default()));
        let (cancel, receiver) = watch::channel(false);
        if !settings.enabled {
            return (Self { cancel, task: None }, status);
        }

        set_status(
            &status,
            ProxyHealthState::Checking,
            "Checking the SOCKS5 proxy.",
        );
        let endpoint = ProxyEndpoint {
            host: settings.host.trim().to_owned(),
            port: settings.port,
            username: settings.username.clone(),
            password: Zeroizing::new(password.unwrap_or_default()),
        };
        let task = tokio::spawn(run_monitor(
            endpoint,
            status.clone(),
            receiver,
            Some(app),
            HEALTHY_REFRESH,
            FAILURE_RETRY,
        ));
        (
            Self {
                cancel,
                task: Some(task),
            },
            status,
        )
    }

    pub async fn shutdown(&mut self) {
        let _ = self.cancel.send(true);
        if let Some(task) = self.task.take() {
            let _ = tokio::time::timeout(Duration::from_secs(2), task).await;
        }
    }
}

async fn run_monitor(
    endpoint: ProxyEndpoint,
    status: Arc<RwLock<ProxyHealthStatus>>,
    mut cancel: watch::Receiver<bool>,
    app: Option<AppHandle>,
    healthy_refresh: Duration,
    failure_retry: Duration,
) {
    loop {
        let result = tokio::select! {
            result = tokio::time::timeout(PROBE_TIMEOUT, probe(&endpoint)) => result,
            changed = cancel.changed() => {
                let _ = changed;
                return;
            }
        };
        let healthy = match result {
            Ok(Ok(())) => {
                set_status(
                    &status,
                    ProxyHealthState::Available,
                    "SOCKS5 proxy is available.",
                );
                emit_status(app.as_ref(), &status);
                true
            }
            Ok(Err(ProbeError::Authentication)) => {
                set_status(
                    &status,
                    ProxyHealthState::AuthenticationFailed,
                    "SOCKS5 proxy authentication failed.",
                );
                emit_status(app.as_ref(), &status);
                false
            }
            Ok(Err(ProbeError::Unavailable)) | Err(_) => {
                set_status(
                    &status,
                    ProxyHealthState::Unreachable,
                    "SOCKS5 proxy is unreachable; retrying.",
                );
                emit_status(app.as_ref(), &status);
                false
            }
        };
        let delay = if healthy {
            healthy_refresh
        } else {
            failure_retry
        };
        if wait_or_cancel(delay, &mut cancel).await {
            return;
        }
    }
}

async fn probe(endpoint: &ProxyEndpoint) -> Result<(), ProbeError> {
    let mut stream = TcpStream::connect((endpoint.host.as_str(), endpoint.port))
        .await
        .map_err(|_| ProbeError::Unavailable)?;
    let uses_auth = !endpoint.username.is_empty() || !endpoint.password.is_empty();
    stream
        .write_all(if uses_auth {
            &[0x05, 0x01, 0x02]
        } else {
            &[0x05, 0x01, 0x00]
        })
        .await
        .map_err(|_| ProbeError::Unavailable)?;
    let mut selection = [0_u8; 2];
    stream
        .read_exact(&mut selection)
        .await
        .map_err(|_| ProbeError::Unavailable)?;
    if selection[0] != 0x05 {
        return Err(ProbeError::Unavailable);
    }
    match selection[1] {
        0x00 if !uses_auth => Ok(()),
        0x02 if uses_auth => authenticate(&mut stream, endpoint).await,
        0xff | 0x00 | 0x02 => Err(ProbeError::Authentication),
        _ => Err(ProbeError::Unavailable),
    }
}

async fn authenticate(stream: &mut TcpStream, endpoint: &ProxyEndpoint) -> Result<(), ProbeError> {
    let username = endpoint.username.as_bytes();
    let password = endpoint.password.as_bytes();
    if username.len() > u8::MAX as usize || password.len() > u8::MAX as usize {
        return Err(ProbeError::Authentication);
    }
    let mut request = Vec::with_capacity(username.len() + password.len() + 3);
    request.extend_from_slice(&[0x01, username.len() as u8]);
    request.extend_from_slice(username);
    request.push(password.len() as u8);
    request.extend_from_slice(password);
    stream
        .write_all(&request)
        .await
        .map_err(|_| ProbeError::Unavailable)?;
    let mut response = [0_u8; 2];
    stream
        .read_exact(&mut response)
        .await
        .map_err(|_| ProbeError::Unavailable)?;
    if response == [0x01, 0x00] {
        Ok(())
    } else {
        Err(ProbeError::Authentication)
    }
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

fn set_status(status: &RwLock<ProxyHealthStatus>, state: ProxyHealthState, message: &str) {
    let mut status = status
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    status.state = state;
    status.message = message.to_owned();
}

fn current_status(status: &RwLock<ProxyHealthStatus>) -> ProxyHealthStatus {
    status
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}

fn emit_status(app: Option<&AppHandle>, status: &RwLock<ProxyHealthStatus>) {
    if let Some(app) = app {
        crate::events::emit_proxy_health(app, current_status(status));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ProbeError {
    Authentication,
    Unavailable,
}

#[cfg(test)]
mod tests {
    use super::{ProbeError, ProxyEndpoint, probe};
    use std::time::Duration;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use zeroize::Zeroizing;

    async fn fake_proxy(
        expected: Option<(&'static str, &'static str)>,
    ) -> (u16, tokio::task::JoinHandle<()>) {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let task = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut greeting = [0_u8; 3];
            stream.read_exact(&mut greeting).await.unwrap();
            if let Some((username, password)) = expected {
                assert_eq!(greeting, [0x05, 0x01, 0x02]);
                stream.write_all(&[0x05, 0x02]).await.unwrap();
                let mut prefix = [0_u8; 2];
                stream.read_exact(&mut prefix).await.unwrap();
                assert_eq!(prefix[0], 0x01);
                let mut received_username = vec![0; usize::from(prefix[1])];
                stream.read_exact(&mut received_username).await.unwrap();
                let password_len = stream.read_u8().await.unwrap();
                let mut received_password = vec![0; usize::from(password_len)];
                stream.read_exact(&mut received_password).await.unwrap();
                let accepted = received_username == username.as_bytes()
                    && received_password == password.as_bytes();
                stream
                    .write_all(&[0x01, if accepted { 0x00 } else { 0x01 }])
                    .await
                    .unwrap();
            } else {
                assert_eq!(greeting, [0x05, 0x01, 0x00]);
                stream.write_all(&[0x05, 0x00]).await.unwrap();
            }
        });
        (port, task)
    }

    fn endpoint(port: u16, username: &str, password: &str) -> ProxyEndpoint {
        ProxyEndpoint {
            host: "127.0.0.1".into(),
            port,
            username: username.into(),
            password: Zeroizing::new(password.into()),
        }
    }

    #[tokio::test]
    async fn no_auth_and_password_auth_are_detected_without_connecting_to_a_target() {
        let (port, task) = fake_proxy(None).await;
        assert_eq!(probe(&endpoint(port, "", "")).await, Ok(()));
        task.await.unwrap();

        let (port, task) = fake_proxy(Some(("user", "secret"))).await;
        assert_eq!(probe(&endpoint(port, "user", "secret")).await, Ok(()));
        task.await.unwrap();
    }

    #[tokio::test]
    async fn wrong_credentials_and_unreachable_endpoints_are_distinct() {
        let (port, task) = fake_proxy(Some(("user", "right"))).await;
        assert_eq!(
            probe(&endpoint(port, "user", "wrong")).await,
            Err(ProbeError::Authentication)
        );
        task.await.unwrap();

        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let result =
            tokio::time::timeout(Duration::from_secs(1), probe(&endpoint(port, "", ""))).await;
        assert!(matches!(result, Ok(Err(ProbeError::Unavailable)) | Err(_)));
    }
}
