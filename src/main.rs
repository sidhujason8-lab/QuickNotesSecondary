mod config;
mod transcription;

use std::{
    collections::{HashMap, VecDeque},
    net::{IpAddr, SocketAddr},
    process,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use axum::{
    Router,
    extract::{ConnectInfo, State, WebSocketUpgrade},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
};
use config::{Config, MAX_AUDIO_FRAME_BYTES};

const CONNECTION_WINDOW: Duration = Duration::from_secs(60);
const MAX_CONNECTION_ATTEMPTS_PER_WINDOW: usize = 10;
const MAX_TRACKED_CLIENT_IPS: usize = 2048;

fn client_ip(headers: &HeaderMap, remote: SocketAddr, trust_fly_proxy: bool) -> IpAddr {
    // Fly Proxy supplies the original client address. Trust the header only when
    // the process is running on Fly; otherwise a direct caller could spoof it.
    if trust_fly_proxy {
        headers
            .get("fly-client-ip")
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.parse::<IpAddr>().ok())
            .unwrap_or(remote.ip())
    } else {
        remote.ip()
    }
}

fn owner_access_is_configured(token: Option<&str>) -> bool {
    token.is_some_and(|value| value.len() >= 32)
}
use transcription::handle_socket;

#[derive(Clone)]
struct AppState {
    config: Arc<Config>,
    sessions: Arc<Semaphore>,
    connection_attempts: Arc<Mutex<HashMap<IpAddr, VecDeque<Instant>>>>,
}

impl AppState {
    fn allow_connection_attempt(&self, ip: IpAddr) -> bool {
        let Ok(mut attempts_by_ip) = self.connection_attempts.lock() else {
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

#[tokio::main]
async fn main() {
    let config = Config::from_env().unwrap_or_else(|error| {
        eprintln!("configuration error: {error}");
        process::exit(1);
    });
    let address: SocketAddr = config.socket_address().parse().unwrap_or_else(|error| {
        eprintln!("invalid bind address: {error}");
        process::exit(1);
    });
    let state = AppState {
        config: Arc::new(config),
        sessions: Arc::new(Semaphore::new(config::MAX_CONCURRENT_SESSIONS)),
        connection_attempts: Arc::new(Mutex::new(HashMap::new())),
    };
    let app = Router::new()
        .route("/healthz", get(health))
        .route("/transcribe", get(transcribe))
        .with_state(state);

    let listener = tokio::net::TcpListener::bind(address)
        .await
        .unwrap_or_else(|error| {
            eprintln!("could not bind to {address}: {error}");
            process::exit(1);
        });
    println!("QuickNotes API listening on {address}");
    if let Err(error) = axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await
    {
        eprintln!("HTTP server error: {error}");
        process::exit(1);
    }
}

async fn health() -> impl IntoResponse {
    (
        StatusCode::OK,
        [(axum::http::header::CONTENT_TYPE, "application/json")],
        r#"{"status":"ok"}"#,
    )
}

async fn transcribe(
    State(state): State<AppState>,
    ConnectInfo(remote): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    websocket: WebSocketUpgrade,
) -> Response {
    if !state.allow_connection_attempt(client_ip(
        &headers,
        remote,
        std::env::var_os("FLY_APP_NAME").is_some(),
    )) {
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    }
    if !owner_access_is_configured(state.config.owner_access_token.as_deref()) {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }

    let permit: OwnedSemaphorePermit = match state.sessions.clone().try_acquire_owned() {
        Ok(permit) => permit,
        Err(_) => return StatusCode::TOO_MANY_REQUESTS.into_response(),
    };

    websocket
        .max_message_size(MAX_AUDIO_FRAME_BYTES)
        .max_frame_size(MAX_AUDIO_FRAME_BYTES)
        .on_upgrade(move |socket| handle_socket(socket, state.config, permit))
}

#[cfg(test)]
mod tests {
    use std::{
        collections::HashMap,
        net::{IpAddr, SocketAddr},
        sync::{Arc, Mutex},
    };
    use tokio::sync::Semaphore;

    use super::{
        AppState, MAX_CONNECTION_ATTEMPTS_PER_WINDOW, client_ip, owner_access_is_configured,
    };
    use crate::config::Config;

    use axum::http::HeaderMap;

    #[test]
    fn fly_client_ip_header_is_used_for_per_user_rate_limiting() {
        let remote: SocketAddr = "10.0.0.1:1234".parse().unwrap();
        let mut headers = HeaderMap::new();
        headers.insert("fly-client-ip", "203.0.113.7".parse().unwrap());
        assert_eq!(client_ip(&headers, remote, true).to_string(), "203.0.113.7");
    }

    #[test]
    fn invalid_fly_client_ip_falls_back_to_socket_peer() {
        let remote: SocketAddr = "10.0.0.1:1234".parse().unwrap();
        let mut headers = HeaderMap::new();
        headers.insert("fly-client-ip", "not-an-ip".parse().unwrap());
        assert_eq!(client_ip(&headers, remote, true), remote.ip());
    }

    #[test]
    fn does_not_trust_fly_client_ip_header_outside_fly() {
        let remote: SocketAddr = "10.0.0.1:1234".parse().unwrap();
        let mut headers = HeaderMap::new();
        headers.insert("fly-client-ip", "203.0.113.7".parse().unwrap());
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
        let state = AppState {
            config: Arc::new(Config {
                bind_address: "127.0.0.1".to_string(),
                port: 8080,
                owner_access_token: Some("owner-secret".to_string()),
                cloudflare_account_id: None,
                cloudflare_gateway_name: None,
                cloudflare_websocket_url: None,
            }),
            sessions: Arc::new(Semaphore::new(4)),
            connection_attempts: Arc::new(Mutex::new(HashMap::new())),
        };
        let ip: IpAddr = "192.0.2.10".parse().unwrap();
        for _ in 0..MAX_CONNECTION_ATTEMPTS_PER_WINDOW {
            assert!(state.allow_connection_attempt(ip));
        }
        assert!(!state.allow_connection_attempt(ip));
    }
}
