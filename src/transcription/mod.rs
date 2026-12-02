use std::{sync::Arc, time::Duration};

use tokio::sync::OwnedSemaphorePermit;
use zeroize::Zeroize;

use axum::extract::ws::{Message as ClientMessage, WebSocket};
use futures_util::{
    SinkExt, StreamExt,
    stream::{SplitSink, SplitStream},
};
use serde::Deserialize;
use tokio::net::TcpStream;
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, connect_async,
    tungstenite::{
        Message as UpstreamMessage,
        http::{HeaderValue, header::HeaderName},
    },
};

use crate::config::{
    Config, MAX_AUDIO_FRAME_BYTES, MAX_CONTROL_MESSAGE_BYTES, SESSION_TIMEOUT_SECONDS,
    START_MESSAGE_TIMEOUT_SECONDS, UPSTREAM_CONNECT_TIMEOUT_SECONDS,
};

const MAX_TOKEN_BYTES: usize = 8192;

#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct StartMessage {
    #[serde(rename = "type")]
    message_type: String,
    token: String,
    #[serde(rename = "ownerToken")]
    owner_token: String,
}

impl Drop for StartMessage {
    fn drop(&mut self) {
        self.token.zeroize();
        self.owner_token.zeroize();
    }
}

impl StartMessage {
    fn parse(raw: &str) -> Result<Self, &'static str> {
        let message: Self = serde_json::from_str(raw).map_err(|_| "invalid_control_message")?;
        if message.message_type != "start" {
            return Err("expected_start_message");
        }
        if message.token.trim().is_empty()
            || message.token.len() > MAX_TOKEN_BYTES
            || message.owner_token.trim().is_empty()
            || message.owner_token.len() > MAX_TOKEN_BYTES
        {
            return Err("invalid_token");
        }
        Ok(message)
    }
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    let mut difference = left.len() ^ right.len();
    let length = left.len().max(right.len());
    for index in 0..length {
        difference |= usize::from(
            left.get(index).copied().unwrap_or(0) ^ right.get(index).copied().unwrap_or(0),
        );
    }
    difference == 0
}

fn authorization_value(token: &str) -> String {
    token.strip_prefix("Bearer ").unwrap_or(token).to_string()
}

pub async fn handle_socket(
    mut client: WebSocket,
    config: Arc<Config>,
    _session_permit: OwnedSemaphorePermit,
) {
    let first_message = tokio::time::timeout(
        Duration::from_secs(START_MESSAGE_TIMEOUT_SECONDS),
        client.next(),
    )
    .await;
    let Some(Ok(ClientMessage::Text(raw))) = first_message.ok().flatten() else {
        send_error(&mut client, "expected_start_message").await;
        return;
    };

    if raw.len() > MAX_CONTROL_MESSAGE_BYTES {
        send_error(&mut client, "control_message_too_large").await;
        return;
    }

    let mut start = match StartMessage::parse(raw.as_str()) {
        Ok(message) => message,
        Err(code) => {
            send_error(&mut client, code).await;
            return;
        }
    };

    let Some(expected_owner_token) = config.owner_access_token.as_deref() else {
        send_error(&mut client, "owner_access_not_configured").await;
        return;
    };
    if !constant_time_eq(
        expected_owner_token.as_bytes(),
        start.owner_token.as_bytes(),
    ) {
        send_error(&mut client, "unauthorized").await;
        return;
    }
    start.owner_token.zeroize();

    let url = match config.transcription_url() {
        Ok(url) => url,
        Err(_) => {
            send_error(&mut client, "transcription_not_configured").await;
            return;
        }
    };

    let mut request = match url.into_client_request() {
        Ok(request) => request,
        Err(_) => {
            send_error(&mut client, "invalid_upstream_url").await;
            return;
        }
    };
    let mut token = authorization_value(&start.token);
    let auth_name = HeaderName::from_static("cf-aig-authorization");
    let auth_value = match HeaderValue::from_str(&token) {
        Ok(value) => value,
        Err(_) => {
            token.zeroize();
            send_error(&mut client, "invalid_token").await;
            return;
        }
    };
    request.headers_mut().insert(auth_name, auth_value);
    // Do not persist audio or transcript payloads in AI Gateway request logs.
    request.headers_mut().insert(
        HeaderName::from_static("cf-aig-collect-log-payload"),
        HeaderValue::from_static("false"),
    );
    token.zeroize();
    start.token.zeroize();

    let upstream_result = tokio::time::timeout(
        Duration::from_secs(UPSTREAM_CONNECT_TIMEOUT_SECONDS),
        connect_async(request),
    )
    .await;
    let (upstream, _) = match upstream_result {
        Ok(Ok(connection)) => connection,
        Ok(Err(_)) | Err(_) => {
            send_error(&mut client, "upstream_connection_failed").await;
            return;
        }
    };

    let (client_sink, client_stream) = client.split();
    let (upstream_sink, upstream_stream) = upstream.split();
    relay_audio(client_sink, client_stream, upstream_sink, upstream_stream).await;
}

async fn relay_audio(
    mut client_sink: SplitSink<WebSocket, ClientMessage>,
    mut client_stream: SplitStream<WebSocket>,
    mut upstream_sink: SplitSink<WebSocketStream<MaybeTlsStream<TcpStream>>, UpstreamMessage>,
    mut upstream_stream: SplitStream<WebSocketStream<MaybeTlsStream<TcpStream>>>,
) {
    let session_deadline = tokio::time::sleep(Duration::from_secs(SESSION_TIMEOUT_SECONDS));
    tokio::pin!(session_deadline);
    loop {
        tokio::select! {
            _ = &mut session_deadline => {
                send_error_sink(&mut client_sink, "session_timeout").await;
                let _ = upstream_sink.send(UpstreamMessage::Close(None)).await;
                let _ = client_sink.send(ClientMessage::Close(None)).await;
                break;
            }
            client_message = client_stream.next() => {
                match client_message {
                    Some(Ok(ClientMessage::Binary(audio))) => {
                        if audio.len() > MAX_AUDIO_FRAME_BYTES {
                            send_error_sink(&mut client_sink, "audio_frame_too_large").await;
                            let _ = upstream_sink.send(UpstreamMessage::Close(None)).await;
                            let _ = client_sink.send(ClientMessage::Close(None)).await;
                            break;
                        }
                        if upstream_sink.send(UpstreamMessage::Binary(audio.into())).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(ClientMessage::Close(_))) | None => {
                        let _ = upstream_sink.send(UpstreamMessage::Close(None)).await;
                        break;
                    }
                    Some(Ok(ClientMessage::Ping(_))) | Some(Ok(ClientMessage::Pong(_))) => {}
                    Some(Ok(ClientMessage::Text(_))) => {
                        send_error_sink(&mut client_sink, "audio_frames_must_be_binary").await;
                        let _ = upstream_sink.send(UpstreamMessage::Close(None)).await;
                        break;
                    }
                    Some(Err(_)) => {
                        let _ = upstream_sink.send(UpstreamMessage::Close(None)).await;
                        break;
                    }
                }
            }
            upstream_message = upstream_stream.next() => {
                match upstream_message {
                    Some(Ok(UpstreamMessage::Text(text))) => {
                        if client_sink.send(ClientMessage::Text(text.to_string().into())).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(UpstreamMessage::Binary(audio))) => {
                        if client_sink.send(ClientMessage::Binary(audio.into())).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(UpstreamMessage::Ping(data))) => {
                        let _ = upstream_sink.send(UpstreamMessage::Pong(data)).await;
                    }
                    Some(Ok(UpstreamMessage::Pong(_))) => {}
                    Some(Ok(UpstreamMessage::Close(_))) | None => {
                        let _ = client_sink.send(ClientMessage::Close(None)).await;
                        break;
                    }
                    Some(Err(_)) => {
                        send_error_sink(&mut client_sink, "upstream_stream_failed").await;
                        let _ = client_sink.send(ClientMessage::Close(None)).await;
                        break;
                    }
                    Some(Ok(UpstreamMessage::Frame(_))) => {}
                }
            }
        }
    }
}

async fn send_error(client: &mut WebSocket, code: &str) {
    let body = serde_json::json!({ "type": "error", "code": code }).to_string();
    let _ = client.send(ClientMessage::Text(body.into())).await;
    let _ = client.send(ClientMessage::Close(None)).await;
}

async fn send_error_sink(sink: &mut SplitSink<WebSocket, ClientMessage>, code: &str) {
    let body = serde_json::json!({ "type": "error", "code": code }).to_string();
    let _ = sink.send(ClientMessage::Text(body.into())).await;
}

use tokio_tungstenite::tungstenite::client::IntoClientRequest;

#[cfg(test)]
mod tests {
    use std::{net::SocketAddr, sync::Arc};

    use axum::{
        Router,
        extract::{State, WebSocketUpgrade},
        response::Response,
        routing::get,
    };
    use futures_util::{SinkExt, StreamExt};
    use tokio::{net::TcpListener, sync::Semaphore};
    use tokio_tungstenite::tungstenite::Message;

    use super::{StartMessage, authorization_value, constant_time_eq, handle_socket};
    use crate::config::Config;

    #[test]
    fn owner_token_comparison_matches_only_equal_values() {
        assert!(constant_time_eq(b"same-token", b"same-token"));
        assert!(!constant_time_eq(b"same-token", b"other-token"));
        assert!(!constant_time_eq(b"short", b"shorter"));
    }

    #[test]
    fn accepts_valid_start_control_message() {
        let message =
            StartMessage::parse(r#"{"type":"start","token":"secret","ownerToken":"owner-secret"}"#)
                .unwrap();
        assert_eq!(message.message_type, "start");
        assert_eq!(message.token, "secret");
        assert_eq!(message.owner_token, "owner-secret");
    }

    #[test]
    fn rejects_missing_token() {
        assert_eq!(
            StartMessage::parse(r#"{"type":"start"}"#).unwrap_err(),
            "invalid_control_message"
        );
    }

    #[test]
    fn rejects_empty_token() {
        assert_eq!(
            StartMessage::parse(r#"{"type":"start","token":"  ","ownerToken":"owner-secret"}"#)
                .unwrap_err(),
            "invalid_token"
        );
    }

    #[test]
    fn rejects_oversized_token() {
        let token = "x".repeat(8193);
        let message =
            format!(r#"{{"type":"start","token":"{token}","ownerToken":"owner-secret"}}"#);
        assert_eq!(StartMessage::parse(&message).unwrap_err(), "invalid_token");
    }

    #[test]
    fn rejects_wrong_control_type_and_unknown_fields() {
        assert_eq!(
            StartMessage::parse(r#"{"type":"stop","token":"secret","ownerToken":"owner-secret"}"#)
                .unwrap_err(),
            "expected_start_message"
        );
        assert_eq!(
            StartMessage::parse(
                r#"{"type":"start","token":"secret","ownerToken":"owner-secret","extra":true}"#,
            )
            .unwrap_err(),
            "invalid_control_message"
        );
    }

    #[test]
    fn authorization_header_matches_cloudflare_realtime_example() {
        assert_eq!(authorization_value("secret"), "secret");
        assert_eq!(authorization_value("Bearer secret"), "secret");
    }

    fn test_config(url: Option<&str>) -> Arc<Config> {
        Arc::new(Config {
            bind_address: "127.0.0.1".to_string(),
            port: 0,
            owner_access_token: Some("owner-secret".to_string()),
            cloudflare_account_id: None,
            cloudflare_gateway_name: None,
            cloudflare_websocket_url: url.map(str::to_string),
        })
    }

    async fn start_test_server(config: Arc<Config>) -> (SocketAddr, tokio::task::JoinHandle<()>) {
        let app = Router::new()
            .route("/transcribe", get(test_transcribe))
            .with_state(config);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let task = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        (address, task)
    }

    async fn test_transcribe(
        State(config): State<Arc<Config>>,
        websocket: WebSocketUpgrade,
    ) -> Response {
        websocket.on_upgrade(move |socket| async move {
            let semaphore = Arc::new(Semaphore::new(1));
            let permit = semaphore.acquire_owned().await.unwrap();
            handle_socket(socket, config, permit).await;
        })
    }

    async fn read_error(
        socket: &mut tokio_tungstenite::WebSocketStream<
            tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
        >,
    ) -> String {
        match socket.next().await.unwrap().unwrap() {
            Message::Text(text) => text.to_string(),
            other => panic!("expected JSON error frame, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn local_websocket_rejects_non_text_initial_frame() {
        let (address, server) = start_test_server(test_config(None)).await;
        let (mut socket, _) =
            tokio_tungstenite::connect_async(format!("ws://{address}/transcribe"))
                .await
                .unwrap();
        socket
            .send(Message::Binary(vec![1, 2, 3].into()))
            .await
            .unwrap();
        let error = read_error(&mut socket).await;
        assert!(error.contains("expected_start_message"));
        server.abort();
    }

    #[tokio::test]
    async fn local_websocket_rejects_oversized_control_message() {
        let (address, server) = start_test_server(test_config(None)).await;
        let (mut socket, _) =
            tokio_tungstenite::connect_async(format!("ws://{address}/transcribe"))
                .await
                .unwrap();
        let message = format!(
            r#"{{"type":"start","token":"x","extra":"{}"}}"#,
            "x".repeat(17 * 1024)
        );
        socket.send(Message::Text(message.into())).await.unwrap();
        let error = read_error(&mut socket).await;
        assert!(error.contains("control_message_too_large"));
        server.abort();
    }

    #[tokio::test]
    async fn local_websocket_rejects_invalid_owner_token_before_upstream_connection() {
        let (address, server) = start_test_server(test_config(None)).await;
        let (mut socket, _) =
            tokio_tungstenite::connect_async(format!("ws://{address}/transcribe"))
                .await
                .unwrap();
        socket
            .send(Message::Text(
                r#"{"type":"start","token":"test-token","ownerToken":"wrong-owner-token"}"#.into(),
            ))
            .await
            .unwrap();
        let error = read_error(&mut socket).await;
        assert!(error.contains("unauthorized"));
        server.abort();
    }

    #[tokio::test]
    async fn local_websocket_reports_missing_cloudflare_configuration() {
        let (address, server) = start_test_server(test_config(None)).await;
        let (mut socket, _) =
            tokio_tungstenite::connect_async(format!("ws://{address}/transcribe"))
                .await
                .unwrap();
        socket
            .send(Message::Text(
                r#"{"type":"start","token":"test-token","ownerToken":"owner-secret"}"#.into(),
            ))
            .await
            .unwrap();
        let error = read_error(&mut socket).await;
        assert!(error.contains("transcription_not_configured"));
        server.abort();
    }

    #[tokio::test]
    async fn local_websocket_reports_upstream_connection_failure() {
        let (address, server) = start_test_server(test_config(Some("wss://127.0.0.1:1"))).await;
        let (mut socket, _) =
            tokio_tungstenite::connect_async(format!("ws://{address}/transcribe"))
                .await
                .unwrap();
        socket
            .send(Message::Text(
                r#"{"type":"start","token":"test-token","ownerToken":"owner-secret"}"#.into(),
            ))
            .await
            .unwrap();
        let error = read_error(&mut socket).await;
        assert!(error.contains("upstream_connection_failed"));
        server.abort();
    }

    #[tokio::test]
    async fn local_websocket_handles_client_disconnect_before_start() {
        let (address, server) = start_test_server(test_config(None)).await;
        let (mut socket, _) =
            tokio_tungstenite::connect_async(format!("ws://{address}/transcribe"))
                .await
                .unwrap();
        socket.close(None).await.unwrap();
        server.abort();
    }
}
