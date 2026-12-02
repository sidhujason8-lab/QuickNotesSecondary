use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::pin::pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::task::Poll;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use endpoint_libs::libs::peer::PeerIdentity;
use endpoint_libs::libs::toolbox::{ArcToolbox, RequestContext};
use endpoint_libs::libs::ws::{
    ConnectionId, OnDisconnect, WsResponseValue, WsStreamResponseGeneric,
};
use nago_wss::client::{ClientOptions, Url, connect_secure};
use nago_wss::proto::message::Message as UpstreamMessage;
use nagoya::reactor::{Reactor, block_on_with};
use nagoya::sync::Notify;
use secrecy::{ExposeSecret, SecretString};
use serde_json::Value;
use subtle::ConstantTimeEq;
use tracing::{debug, warn};

use crate::codegen::model::TranscriptEvent;
use crate::config::{SESSION_TIMEOUT_SECONDS, UPSTREAM_CONNECT_TIMEOUT_SECONDS};

pub const MAX_TOKEN_BYTES: usize = 8192;

pub fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    bool::from(left.ct_eq(right))
}

pub fn authorization_value(token: &str) -> String {
    token.strip_prefix("Bearer ").unwrap_or(token).to_string()
}

pub fn validate_token(token: &str) -> bool {
    !token.trim().is_empty() && token.len() <= MAX_TOKEN_BYTES
}

pub fn is_valid_header_value(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|byte| byte == b'\t' || (0x20..=0x7e).contains(&byte))
}

pub fn parse_deepgram_transcript(raw: &str) -> Option<TranscriptEvent> {
    let value: Value = serde_json::from_str(raw).ok()?;

    let is_final = value
        .get("is_final")
        .or_else(|| value.get("isFinal"))
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let text = value
        .get("channel")
        .and_then(|channel| channel.get("alternatives"))
        .and_then(Value::as_array)
        .and_then(|alternatives| alternatives.first())
        .and_then(|alternative| alternative.get("transcript"))
        .and_then(Value::as_str)
        .or_else(|| value.get("text").and_then(Value::as_str))?;

    if text.is_empty() {
        return None;
    }

    Some(TranscriptEvent {
        text: text.to_string(),
        is_final,
    })
}

enum UpstreamCommand {
    Audio(Vec<u8>),
    Stop,
}

pub struct SessionHandle {
    queue: Mutex<VecDeque<UpstreamCommand>>,
    notify: Notify,
    closed: AtomicBool,
}

impl SessionHandle {
    pub fn new() -> Self {
        Self {
            queue: Mutex::new(VecDeque::new()),
            notify: Notify::new(),
            closed: AtomicBool::new(false),
        }
    }

    pub fn send_audio(&self, pcm: Vec<u8>) -> bool {
        if self.closed.load(Ordering::Acquire) {
            return false;
        }
        let Ok(mut queue) = self.queue.lock() else {
            return false;
        };
        if self.closed.load(Ordering::Acquire) {
            return false;
        }
        queue.push_back(UpstreamCommand::Audio(pcm));
        drop(queue);
        self.notify.notify_one();
        true
    }

    pub fn stop(&self) {
        if self.closed.swap(true, Ordering::AcqRel) {
            return;
        }
        if let Ok(mut queue) = self.queue.lock() {
            queue.push_back(UpstreamCommand::Stop);
        }
        self.notify.notify_one();
    }

    fn pop_command(&self) -> Option<UpstreamCommand> {
        self.queue.lock().ok()?.pop_front()
    }

    fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }
}

impl Default for SessionHandle {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Default)]
pub struct SessionRegistry {
    sessions: Mutex<HashMap<ConnectionId, Arc<SessionHandle>>>,
}

impl SessionRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&self, connection_id: ConnectionId, handle: Arc<SessionHandle>) {
        let previous = self
            .sessions
            .lock()
            .ok()
            .and_then(|mut map| map.insert(connection_id, handle));
        if let Some(old) = previous {
            old.stop();
        }
    }

    pub fn get(&self, connection_id: ConnectionId) -> Option<Arc<SessionHandle>> {
        self.sessions.lock().ok()?.get(&connection_id).cloned()
    }

    pub fn remove_and_stop(&self, connection_id: ConnectionId) -> bool {
        let removed = self
            .sessions
            .lock()
            .ok()
            .and_then(|mut map| map.remove(&connection_id));
        if let Some(handle) = removed {
            handle.stop();
            true
        } else {
            false
        }
    }

    fn remove_if_same(&self, connection_id: ConnectionId, expected: &Arc<SessionHandle>) {
        if let Ok(mut map) = self.sessions.lock()
            && map
                .get(&connection_id)
                .is_some_and(|current| Arc::ptr_eq(current, expected))
        {
            map.remove(&connection_id);
        }
    }
}

pub struct SessionDisconnectCleanup {
    pub registry: Arc<SessionRegistry>,
}

#[async_trait(?Send)]
impl OnDisconnect for SessionDisconnectCleanup {
    async fn on_disconnect(&self, connection_id: ConnectionId, _peer: &PeerIdentity) {
        self.registry.remove_and_stop(connection_id);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpstreamStartError {
    InvalidUrl,
    InvalidToken,
    ConnectionFailed,
}

pub fn parse_wss_url(raw: &str) -> Result<Url, UpstreamStartError> {
    let normalized = if let Some((scheme, rest)) = raw.split_once("://") {
        match (rest.find('/'), rest.find('?')) {
            (None, Some(query_at)) => {
                format!("{scheme}://{}/{}", &rest[..query_at], &rest[query_at..])
            }
            (Some(slash_at), Some(query_at)) if query_at < slash_at => {
                format!("{scheme}://{}/{}", &rest[..query_at], &rest[query_at..])
            }
            _ => raw.to_string(),
        }
    } else {
        raw.to_string()
    };
    let parsed = Url::parse(&normalized).map_err(|_| UpstreamStartError::InvalidUrl)?;
    if !parsed.secure {
        return Err(UpstreamStartError::InvalidUrl);
    }
    Ok(parsed)
}

pub async fn start_upstream_session(
    ctx: RequestContext,
    toolbox: ArcToolbox,
    registry: Arc<SessionRegistry>,
    url: String,
    cloudflare_token: SecretString,
) -> Result<(), UpstreamStartError> {
    let parsed_url = parse_wss_url(&url)?;

    let auth_value = SecretString::from(authorization_value(cloudflare_token.expose_secret()));
    drop(cloudflare_token);
    if !is_valid_header_value(auth_value.expose_secret()) {
        return Err(UpstreamStartError::InvalidToken);
    }

    let handle = Arc::new(SessionHandle::new());
    registry.insert(ctx.connection_id, Arc::clone(&handle));

    let connect_result: Arc<Mutex<Option<Result<(), UpstreamStartError>>>> =
        Arc::new(Mutex::new(None));
    let connect_notify = Arc::new(Notify::new());

    let thread_result = Arc::clone(&connect_result);
    let thread_notify = Arc::clone(&connect_notify);
    let thread_handle = Arc::clone(&handle);
    let thread_registry = Arc::clone(&registry);
    let connection_id = ctx.connection_id;

    let spawned = std::thread::Builder::new()
        .name(format!("upstream-ws-{connection_id}"))
        .spawn(move || {
            let reactor = match Reactor::local() {
                Ok(reactor) => reactor,
                Err(error) => {
                    warn!(connection_id, %error, "failed to create upstream reactor");
                    finish_connect(
                        &thread_result,
                        &thread_notify,
                        Err(UpstreamStartError::ConnectionFailed),
                    );
                    thread_registry.remove_if_same(connection_id, &thread_handle);
                    return;
                }
            };
            let reactor_handle = reactor.handle();
            block_on_with(&reactor, async move {
                let connected = {
                    let headers = [
                        ("cf-aig-authorization", auth_value.expose_secret()),
                        ("cf-aig-collect-log-payload", "false"),
                    ];
                    let options = ClientOptions {
                        headers: &headers,
                        entropy: handshake_entropy(connection_id),
                        ..ClientOptions::default()
                    };
                    nagoya::timeout(
                        Duration::from_secs(UPSTREAM_CONNECT_TIMEOUT_SECONDS),
                        connect_secure(&parsed_url, &reactor_handle, options),
                    )
                    .await
                };
                // Drop the secret header value immediately after the handshake.
                drop(auth_value);

                let mut upstream = match connected {
                    Ok(Ok(connected)) => {
                        finish_connect(&thread_result, &thread_notify, Ok(()));
                        connected.connection
                    }
                    Ok(Err(error)) => {
                        debug!(connection_id, %error, "upstream websocket connect failed");
                        finish_connect(
                            &thread_result,
                            &thread_notify,
                            Err(UpstreamStartError::ConnectionFailed),
                        );
                        thread_handle.stop();
                        thread_registry.remove_if_same(connection_id, &thread_handle);
                        return;
                    }
                    Err(_) => {
                        debug!(connection_id, "upstream websocket connect timed out");
                        finish_connect(
                            &thread_result,
                            &thread_notify,
                            Err(UpstreamStartError::ConnectionFailed),
                        );
                        thread_handle.stop();
                        thread_registry.remove_if_same(connection_id, &thread_handle);
                        return;
                    }
                };

                relay_upstream(
                    &mut upstream,
                    &ctx,
                    &toolbox,
                    &thread_handle,
                    Duration::from_secs(SESSION_TIMEOUT_SECONDS),
                )
                .await;

                thread_handle.stop();
                thread_registry.remove_if_same(connection_id, &thread_handle);
            });
        });

    if spawned.is_err() {
        handle.stop();
        registry.remove_if_same(connection_id, &handle);
        return Err(UpstreamStartError::ConnectionFailed);
    }

    loop {
        if let Some(result) = connect_result.lock().ok().and_then(|mut slot| slot.take()) {
            return result;
        }
        connect_notify.notified().await;
    }
}

fn finish_connect(
    slot: &Mutex<Option<Result<(), UpstreamStartError>>>,
    notify: &Notify,
    result: Result<(), UpstreamStartError>,
) {
    if let Ok(mut guard) = slot.lock() {
        *guard = Some(result);
    }
    notify.notify_one();
}

fn handshake_entropy(connection_id: ConnectionId) -> [u8; 16] {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let mut entropy = [0u8; 16];
    entropy[..8].copy_from_slice(&nanos.to_ne_bytes());
    let addr = (&entropy as *const [u8; 16]) as u64 ^ u64::from(connection_id);
    entropy[8..].copy_from_slice(&addr.to_ne_bytes());
    entropy
}

enum RelayEvent {
    CommandReady,
    Upstream(Result<Option<UpstreamMessage>, nago_wss::conn::Error>),
    Timeout,
}

async fn relay_upstream<S: nago_wss::stream::ByteStream + nago_wss::stream::StreamExt>(
    upstream: &mut nago_wss::conn::Connection<S>,
    ctx: &RequestContext,
    toolbox: &ArcToolbox,
    handle: &SessionHandle,
    session_timeout: Duration,
) {
    let deadline = Instant::now() + session_timeout;
    let mut stream_seq: u32 = 0;

    loop {
        while let Some(command) = handle.pop_command() {
            match command {
                UpstreamCommand::Audio(pcm) => {
                    if upstream
                        .write(UpstreamMessage::Binary(pcm.into()))
                        .await
                        .is_err()
                    {
                        return;
                    }
                }
                UpstreamCommand::Stop => {
                    let _ = upstream.close(None).await;
                    return;
                }
            }
        }

        if handle.is_closed() {
            let _ = upstream.close(None).await;
            return;
        }

        let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
            let _ = upstream.close(None).await;
            return;
        };

        let event = {
            let mut command_fut = pin!(handle.notify.notified());
            let mut read_fut = pin!(upstream.read());
            let mut timeout_fut = pin!(nagoya::sleep(remaining));

            std::future::poll_fn(|cx| {
                if command_fut.as_mut().poll(cx).is_ready() {
                    return Poll::Ready(RelayEvent::CommandReady);
                }
                if let Poll::Ready(message) = read_fut.as_mut().poll(cx) {
                    return Poll::Ready(RelayEvent::Upstream(message));
                }
                if timeout_fut.as_mut().poll(cx).is_ready() {
                    return Poll::Ready(RelayEvent::Timeout);
                }
                Poll::Pending
            })
            .await
        };

        match event {
            RelayEvent::CommandReady => {}
            RelayEvent::Timeout => {
                let _ = upstream.close(None).await;
                return;
            }
            RelayEvent::Upstream(Ok(Some(UpstreamMessage::Text(bytes)))) => {
                if let Ok(raw) = std::str::from_utf8(&bytes)
                    && let Some(transcript) = parse_deepgram_transcript(raw)
                    && !send_transcript_event(toolbox, ctx, &mut stream_seq, &transcript)
                {
                    let _ = upstream.close(None).await;
                    return;
                }
            }
            RelayEvent::Upstream(Ok(Some(UpstreamMessage::Ping(payload)))) => {
                if upstream.pong(payload).await.is_err() {
                    return;
                }
            }
            RelayEvent::Upstream(Ok(Some(UpstreamMessage::Pong(_))))
            | RelayEvent::Upstream(Ok(Some(UpstreamMessage::Binary(_)))) => {}
            RelayEvent::Upstream(Ok(Some(UpstreamMessage::Close(_))))
            | RelayEvent::Upstream(Ok(None))
            | RelayEvent::Upstream(Err(_)) => {
                return;
            }
        }
    }
}

fn send_transcript_event(
    toolbox: &ArcToolbox,
    ctx: &RequestContext,
    stream_seq: &mut u32,
    event: &TranscriptEvent,
) -> bool {
    let Ok(data) = serde_json::value::to_raw_value(event) else {
        return false;
    };
    let seq = *stream_seq;
    *stream_seq = stream_seq.wrapping_add(1);
    toolbox.send(
        ctx.connection_id,
        WsResponseValue::Stream(WsStreamResponseGeneric {
            original_seq: ctx.seq,
            method: ctx.method,
            stream_seq: seq,
            stream_code: ctx.method,
            data,
        }),
    )
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use endpoint_libs::libs::peer::PeerIdentity;
    use endpoint_libs::libs::ws::OnDisconnect;

    use super::{
        MAX_TOKEN_BYTES, SessionDisconnectCleanup, SessionHandle, SessionRegistry,
        authorization_value, constant_time_eq, is_valid_header_value, parse_deepgram_transcript,
        validate_token,
    };

    #[test]
    fn owner_token_comparison_matches_only_equal_values() {
        assert!(constant_time_eq(b"same-token", b"same-token"));
        assert!(!constant_time_eq(b"same-token", b"other-token"));
        assert!(!constant_time_eq(b"short", b"shorter"));
    }

    #[test]
    fn authorization_header_matches_cloudflare_realtime_example() {
        assert_eq!(authorization_value("secret"), "secret");
        assert_eq!(authorization_value("Bearer secret"), "secret");
    }

    #[test]
    fn token_validation_rejects_empty_and_oversized_values() {
        assert!(validate_token("secret"));
        assert!(!validate_token(""));
        assert!(!validate_token("   "));
        assert!(validate_token(&"x".repeat(MAX_TOKEN_BYTES)));
        assert!(!validate_token(&"x".repeat(MAX_TOKEN_BYTES + 1)));
    }

    #[test]
    fn header_value_validation_rejects_crlf_and_control_bytes() {
        assert!(is_valid_header_value("valid-token_123"));
        assert!(!is_valid_header_value(""));
        assert!(!is_valid_header_value("bad\r\nX-Injected: 1"));
        assert!(!is_valid_header_value("bad\0token"));
    }

    #[test]
    fn parses_deepgram_interim_and_final_results() {
        let interim = parse_deepgram_transcript(
            r#"{"type":"Results","is_final":false,"channel":{"alternatives":[{"transcript":"hello"}]}}"#,
        )
        .unwrap();
        assert_eq!(interim.text, "hello");
        assert!(!interim.is_final);

        let final_event = parse_deepgram_transcript(
            r#"{"type":"Results","is_final":true,"channel":{"alternatives":[{"transcript":"hello world"}]}}"#,
        )
        .unwrap();
        assert_eq!(final_event.text, "hello world");
        assert!(final_event.is_final);
    }

    #[test]
    fn ignores_empty_and_metadata_deepgram_frames() {
        assert!(
            parse_deepgram_transcript(r#"{"type":"Metadata","request_id":"abc","duration":1.5}"#)
                .is_none()
        );
        assert!(
            parse_deepgram_transcript(
                r#"{"type":"Results","is_final":false,"channel":{"alternatives":[{"transcript":""}]}}"#
            )
            .is_none()
        );
    }

    #[test]
    fn disconnect_cleanup_stops_and_removes_only_ended_connection() {
        nagoya::block_on(async {
            let registry = Arc::new(SessionRegistry::new());
            let first = Arc::new(SessionHandle::new());
            let second = Arc::new(SessionHandle::new());
            registry.insert(1, Arc::clone(&first));
            registry.insert(2, Arc::clone(&second));

            let cleanup = SessionDisconnectCleanup {
                registry: Arc::clone(&registry),
            };
            cleanup.on_disconnect(1, &PeerIdentity::Unknown).await;

            assert!(registry.get(1).is_none());
            assert!(first.is_closed());
            assert!(registry.get(2).is_some());
            assert!(!second.is_closed());
        });
    }
}
