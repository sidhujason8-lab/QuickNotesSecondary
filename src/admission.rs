use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::io::{Cursor, Read};
use std::net::{IpAddr, SocketAddr};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use endpoint_libs::eyre;
use endpoint_libs::libs::ws::{
    BoxedStream, MessageStream, NagoWssUpgrader, RawStream, StreamError, UpgradeEvent,
    WebsocketServer, WsMessage, WsServerConfig, WsUpgrader,
};
use nago_wss::proto::handshake::{DEFAULT_MAX_HEAD, Parsed, head_end, parse_request};

use crate::config::{MAX_CONCURRENT_SESSIONS, SESSION_TIMEOUT_SECONDS};

pub const CONNECTION_WINDOW: Duration = Duration::from_secs(60);
pub const MAX_CONNECTION_ATTEMPTS_PER_WINDOW: usize = 10;
pub const MAX_TRACKED_CLIENT_IPS: usize = 2048;

const TOO_MANY_REQUESTS_RESPONSE: &[u8] = b"HTTP/1.1 429 Too Many Requests\r\n\
    Connection: close\r\n\
    Cache-Control: no-store\r\n\
    Content-Length: 0\r\n\r\n";

pub fn client_ip<K: AsRef<str>, V: AsRef<str>>(
    headers: &[(K, V)],
    remote: SocketAddr,
    trust_fly_proxy: bool,
) -> IpAddr {
    // Fly Proxy supplies the original client address. Trust the header only when
    // the process is running on Fly; otherwise a direct caller could spoof it.
    if trust_fly_proxy {
        headers
            .iter()
            .find(|(name, _)| name.as_ref().eq_ignore_ascii_case("fly-client-ip"))
            .and_then(|(_, value)| value.as_ref().trim().parse::<IpAddr>().ok())
            .unwrap_or_else(|| remote.ip())
    } else {
        remote.ip()
    }
}

pub fn owner_access_is_configured(token: Option<&str>) -> bool {
    token.is_some_and(|value| value.len() >= 32)
}

#[derive(Default)]
pub struct ConnectionRateLimiter {
    attempts_by_ip: Mutex<HashMap<IpAddr, VecDeque<Instant>>>,
}

impl ConnectionRateLimiter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn allow_connection_attempt(&self, ip: IpAddr) -> bool {
        let Ok(mut attempts_by_ip) = self.attempts_by_ip.lock() else {
            return false;
        };
        let now = Instant::now();
        attempts_by_ip.retain(|_, attempts| {
            while attempts
                .front()
                .is_some_and(|time| now.duration_since(*time) >= CONNECTION_WINDOW)
            {
                attempts.pop_front();
            }
            !attempts.is_empty()
        });
        if !attempts_by_ip.contains_key(&ip) && attempts_by_ip.len() >= MAX_TRACKED_CLIENT_IPS {
            return false;
        }
        let attempts = attempts_by_ip.entry(ip).or_default();
        if attempts.len() >= MAX_CONNECTION_ATTEMPTS_PER_WINDOW {
            return false;
        }
        attempts.push_back(now);
        true
    }
}

struct SessionSlot {
    active: Arc<Mutex<usize>>,
}

impl SessionSlot {
    fn acquire(active: &Arc<Mutex<usize>>, limit: usize) -> Option<Self> {
        let mut count = active.lock().ok()?;
        if *count >= limit {
            return None;
        }
        *count += 1;
        Some(Self {
            active: Arc::clone(active),
        })
    }
}

impl Drop for SessionSlot {
    fn drop(&mut self) {
        if let Ok(mut count) = self.active.lock() {
            *count = count.saturating_sub(1);
        }
    }
}

pub fn install(server: &mut WebsocketServer, trust_fly_proxy: bool) {
    server.set_upgrader(Arc::new(Notes123Upgrader::new(
        MAX_CONCURRENT_SESSIONS,
        Duration::from_secs(SESSION_TIMEOUT_SECONDS),
        trust_fly_proxy,
    )));
}

pub struct Notes123Upgrader {
    rate_limiter: Arc<ConnectionRateLimiter>,
    active_sessions: Arc<Mutex<usize>>,
    max_sessions: usize,
    max_session_duration: Duration,
    trust_fly_proxy: bool,
}

impl Notes123Upgrader {
    pub fn new(max_sessions: usize, max_session_duration: Duration, trust_fly_proxy: bool) -> Self {
        Self {
            rate_limiter: Arc::new(ConnectionRateLimiter::new()),
            active_sessions: Arc::new(Mutex::new(0)),
            max_sessions,
            max_session_duration,
            trust_fly_proxy,
        }
    }
}

#[async_trait(?Send)]
impl WsUpgrader for Notes123Upgrader {
    async fn upgrade_stream(
        &self,
        mut stream: BoxedStream,
        addr: SocketAddr,
        config: &WsServerConfig,
    ) -> eyre::Result<Option<UpgradeEvent>> {
        let mut bytes = Vec::new();
        let mut chunk = [0u8; 2048];
        let mut peer_ip = addr.ip();

        loop {
            if let Some(end) = head_end(&bytes) {
                if let Ok(Parsed::Upgrade(request)) = parse_request(&bytes[..end], DEFAULT_MAX_HEAD)
                {
                    peer_ip = client_ip(&request.headers, addr, self.trust_fly_proxy);
                }
                break;
            }
            if bytes.len() > DEFAULT_MAX_HEAD {
                break;
            }
            let count = stream.read(&mut chunk).await?;
            if count == 0 {
                break;
            }
            bytes.extend_from_slice(&chunk[..count]);
        }

        if !self.rate_limiter.allow_connection_attempt(peer_ip) {
            stream.write_all(TOO_MANY_REQUESTS_RESPONSE).await?;
            return Ok(None);
        }

        let Some(slot) = SessionSlot::acquire(&self.active_sessions, self.max_sessions) else {
            stream.write_all(TOO_MANY_REQUESTS_RESPONSE).await?;
            return Ok(None);
        };

        let event = NagoWssUpgrader
            .upgrade_stream(
                Box::new(ReplayStream {
                    prefix: Cursor::new(bytes),
                    stream,
                }),
                addr,
                config,
            )
            .await?;

        Ok(event.map(|event| UpgradeEvent {
            stream: Box::new(AdmittedStream {
                stream: event.stream,
                _slot: slot,
                deadline: Instant::now() + self.max_session_duration,
            }),
            protocol: event.protocol,
        }))
    }
}

struct ReplayStream {
    prefix: Cursor<Vec<u8>>,
    stream: BoxedStream,
}

impl RawStream for ReplayStream {
    fn read<'a>(
        &'a mut self,
        buffer: &'a mut [u8],
    ) -> Pin<Box<dyn Future<Output = Result<usize, StreamError>> + 'a>> {
        Box::pin(async move {
            let count = self.prefix.read(buffer).expect("cursor read cannot fail");
            if count != 0 {
                return Ok(count);
            }
            self.prefix = Cursor::new(Vec::new());
            self.stream.read(buffer).await
        })
    }

    fn write_all<'a>(
        &'a mut self,
        buffer: &'a [u8],
    ) -> Pin<Box<dyn Future<Output = Result<(), StreamError>> + 'a>> {
        self.stream.write_all(buffer)
    }
}

struct AdmittedStream {
    stream: Box<dyn MessageStream>,
    _slot: SessionSlot,
    deadline: Instant,
}

#[async_trait(?Send)]
impl MessageStream for AdmittedStream {
    async fn send(&mut self, msg: WsMessage) -> Result<(), StreamError> {
        self.stream.send(msg).await
    }

    async fn recv(&mut self) -> Option<Result<WsMessage, StreamError>> {
        let Some(remaining) = self.deadline.checked_duration_since(Instant::now()) else {
            let _ = self.stream.send(WsMessage::Close(None)).await;
            return None;
        };
        match nagoya::timeout(remaining, self.stream.recv()).await {
            Ok(item) => item,
            Err(_) => {
                let _ = self.stream.send(WsMessage::Close(None)).await;
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::future::Future;
    use std::net::{IpAddr, SocketAddr};
    use std::pin::Pin;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use endpoint_libs::libs::ws::{
        BoxedStream, RawStream, StreamError, WsServerConfig, WsUpgrader,
    };

    use super::{
        ConnectionRateLimiter, MAX_CONNECTION_ATTEMPTS_PER_WINDOW, Notes123Upgrader, client_ip,
        owner_access_is_configured,
    };

    struct HttpInput {
        remaining: Vec<u8>,
        offset: usize,
        written: Arc<Mutex<Vec<u8>>>,
    }

    impl RawStream for HttpInput {
        fn read<'a>(
            &'a mut self,
            buffer: &'a mut [u8],
        ) -> Pin<Box<dyn Future<Output = Result<usize, StreamError>> + 'a>> {
            Box::pin(async move {
                let rest = &self.remaining[self.offset..];
                let count = rest.len().min(buffer.len());
                buffer[..count].copy_from_slice(&rest[..count]);
                self.offset += count;
                Ok(count)
            })
        }

        fn write_all<'a>(
            &'a mut self,
            buffer: &'a [u8],
        ) -> Pin<Box<dyn Future<Output = Result<(), StreamError>> + 'a>> {
            Box::pin(async move {
                self.written.lock().unwrap().extend_from_slice(buffer);
                Ok(())
            })
        }
    }

    fn http_input(bytes: &[u8]) -> (BoxedStream, Arc<Mutex<Vec<u8>>>) {
        let written = Arc::new(Mutex::new(Vec::new()));
        (
            Box::new(HttpInput {
                remaining: bytes.to_vec(),
                offset: 0,
                written: Arc::clone(&written),
            }),
            written,
        )
    }

    const UPGRADE_REQUEST: &[u8] = b"GET / HTTP/1.1\r\nHost: localhost\r\nConnection: Upgrade\r\n\
        Upgrade: websocket\r\nSec-WebSocket-Version: 13\r\n\
        Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n";

    #[test]
    fn fly_client_ip_header_is_used_for_per_user_rate_limiting() {
        let remote: SocketAddr = "10.0.0.1:1234".parse().unwrap();
        let headers = vec![("fly-client-ip", "203.0.113.7")];
        assert_eq!(client_ip(&headers, remote, true).to_string(), "203.0.113.7");
    }

    #[test]
    fn invalid_fly_client_ip_falls_back_to_socket_peer() {
        let remote: SocketAddr = "10.0.0.1:1234".parse().unwrap();
        let headers = vec![("fly-client-ip", "not-an-ip")];
        assert_eq!(client_ip(&headers, remote, true), remote.ip());
    }

    #[test]
    fn does_not_trust_fly_client_ip_header_outside_fly() {
        let remote: SocketAddr = "10.0.0.1:1234".parse().unwrap();
        let headers = vec![("fly-client-ip", "203.0.113.7")];
        assert_eq!(client_ip(&headers, remote, false), remote.ip());
    }

    #[test]
    fn owner_access_requires_at_least_32_characters() {
        assert!(!owner_access_is_configured(None));
        assert!(!owner_access_is_configured(Some("short-token")));
        assert!(owner_access_is_configured(Some(&"x".repeat(32))));
    }

    #[test]
    fn connection_attempts_are_rate_limited_per_ip() {
        let limiter = ConnectionRateLimiter::new();
        let ip: IpAddr = "192.0.2.10".parse().unwrap();
        for _ in 0..MAX_CONNECTION_ATTEMPTS_PER_WINDOW {
            assert!(limiter.allow_connection_attempt(ip));
        }
        assert!(!limiter.allow_connection_attempt(ip));
    }

    #[test]
    fn concurrent_session_limit_rejects_excess_and_releases_on_drop() {
        nagoya::block_on(async {
            let upgrader = Notes123Upgrader::new(1, Duration::from_secs(60), false);
            let config = WsServerConfig {
                handshake_timeout: None,
                ..WsServerConfig::default()
            };
            let peer: SocketAddr = "192.0.2.1:1000".parse().unwrap();

            let (stream, reply) = http_input(UPGRADE_REQUEST);
            let admitted = upgrader
                .upgrade_stream(stream, peer, &config)
                .await
                .unwrap()
                .unwrap();
            assert!(reply.lock().unwrap().starts_with(b"HTTP/1.1 101 "));

            let (stream, reply) = http_input(UPGRADE_REQUEST);
            assert!(
                upgrader
                    .upgrade_stream(stream, peer, &config)
                    .await
                    .unwrap()
                    .is_none()
            );
            assert!(reply.lock().unwrap().starts_with(b"HTTP/1.1 429 "));

            drop(admitted);

            let (stream, reply) = http_input(UPGRADE_REQUEST);
            assert!(
                upgrader
                    .upgrade_stream(stream, peer, &config)
                    .await
                    .unwrap()
                    .is_some()
            );
            assert!(reply.lock().unwrap().starts_with(b"HTTP/1.1 101 "));
        });
    }
}
