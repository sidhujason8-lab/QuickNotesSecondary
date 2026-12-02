mod admission;
mod codegen;
mod config;
mod handlers;
mod session;

use std::future::Future;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use endpoint_libs::eyre::{self, Result};
use endpoint_libs::libs::toolbox::ArcToolbox;
use endpoint_libs::libs::ws::mcp::McpServerInfo;
use endpoint_libs::libs::ws::{
    AuthController, AuthReply, WebsocketServer, WsConnection, WsServerConfig,
};

use crate::codegen::model::{UserRole, type_registry};
use crate::config::{Config, SESSION_TIMEOUT_SECONDS, START_MESSAGE_TIMEOUT_SECONDS};
use crate::session::SessionRegistry;

struct PublicAuthController;

impl AuthController for PublicAuthController {
    fn auth_reply(
        self: Arc<Self>,
        _toolbox: &ArcToolbox,
        _header: String,
        conn: Arc<WsConnection>,
    ) -> Pin<Box<dyn Future<Output = Result<AuthReply>> + 'static>> {
        conn.set_roles(Arc::new(vec![UserRole::Public as u32]));
        Box::pin(async move { Ok(AuthReply::Accepted(None)) })
    }
}

pub(crate) fn build_server(config: Arc<Config>, trust_fly_proxy: bool) -> Result<WebsocketServer> {
    let ws_config = WsServerConfig {
        name: "notes123-api".to_string(),
        address: config.socket_address(),
        request_timeout: Some(Duration::from_secs(START_MESSAGE_TIMEOUT_SECONDS)),
        idle_timeout: Some(Duration::from_secs(SESSION_TIMEOUT_SECONDS)),
        ..WsServerConfig::default()
    };

    let mut server = WebsocketServer::new(ws_config);
    server.set_auth_controller(PublicAuthController);
    admission::install(&mut server, trust_fly_proxy);

    let sessions = Arc::new(SessionRegistry::new());
    handlers::register_handlers(&mut server, config, sessions);

    server.enable_mcp(
        &type_registry(),
        McpServerInfo {
            name: "notes123-api".into(),
            version: env!("CARGO_PKG_VERSION").into(),
        },
    )?;

    Ok(server)
}

fn main() -> Result<()> {
    nago_rustls::rustls::crypto::ring::default_provider()
        .install_default()
        .map_err(|_| eyre::eyre!("Failed to install rustls crypto provider"))?;

    let config = Config::from_env().map_err(|error| eyre::eyre!("configuration error: {error}"))?;
    let address: SocketAddr = config
        .socket_address()
        .parse()
        .map_err(|error| eyre::eyre!("invalid bind address: {error}"))?;
    let trust_fly_proxy = std::env::var_os("FLY_APP_NAME").is_some();

    let server = build_server(Arc::new(config), trust_fly_proxy)?;
    println!("123notes.now API listening on {address}");
    server.listen()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::build_server;
    use crate::codegen::model::EnumEndpoint;
    use crate::config::Config;

    #[test]
    fn server_registers_all_three_transcription_endpoints_and_mcp() {
        let config = Arc::new(Config {
            bind_address: "127.0.0.1".to_string(),
            port: 8080,
            owner_access_token: Some("x".repeat(32)),
            cloudflare_account_id: Some("account".to_string()),
            cloudflare_gateway_name: Some("gateway".to_string()),
            cloudflare_websocket_url: None,
        });
        let server = build_server(config, false).unwrap();
        assert!(
            server
                .handlers
                .contains_key(&(EnumEndpoint::StartTranscription as u32))
        );
        assert!(
            server
                .handlers
                .contains_key(&(EnumEndpoint::SendAudio as u32))
        );
        assert!(
            server
                .handlers
                .contains_key(&(EnumEndpoint::StopTranscription as u32))
        );
        assert!(server.mcp.is_some());
    }
}
