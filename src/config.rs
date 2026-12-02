use std::env;

pub const DEFAULT_PORT: u16 = 8080;
pub const MAX_CONTROL_MESSAGE_BYTES: usize = 16 * 1024;
pub const MAX_AUDIO_FRAME_BYTES: usize = 64 * 1024;
pub const SESSION_TIMEOUT_SECONDS: u64 = 60;
pub const START_MESSAGE_TIMEOUT_SECONDS: u64 = 30;
pub const MAX_CONCURRENT_SESSIONS: usize = 4;
pub const UPSTREAM_CONNECT_TIMEOUT_SECONDS: u64 = 15;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub bind_address: String,
    pub port: u16,
    pub owner_access_token: Option<String>,
    pub cloudflare_account_id: Option<String>,
    pub cloudflare_gateway_name: Option<String>,
    pub cloudflare_websocket_url: Option<String>,
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        let port = match env::var("PORT") {
            Ok(value) => value
                .parse::<u16>()
                .map_err(|_| "PORT must be a valid TCP port number".to_string())?,
            Err(env::VarError::NotPresent) => DEFAULT_PORT,
            Err(error) => return Err(format!("could not read PORT: {error}")),
        };
        if port == 0 {
            return Err("PORT must be greater than zero".to_string());
        }

        Ok(Self {
            bind_address: env::var("BIND_ADDRESS").unwrap_or_else(|_| "0.0.0.0".to_string()),
            port,
            owner_access_token: optional_env("QUICKNOTES_OWNER_TOKEN"),
            cloudflare_account_id: optional_env("CLOUDFLARE_ACCOUNT_ID"),
            cloudflare_gateway_name: optional_env("CLOUDFLARE_AI_GATEWAY_NAME"),
            cloudflare_websocket_url: optional_env("CLOUDFLARE_WEBSOCKET_URL"),
        })
    }

    pub fn socket_address(&self) -> String {
        format!("{}:{}", self.bind_address, self.port)
    }

    pub fn transcription_url(&self) -> Result<String, String> {
        if let Some(url) = &self.cloudflare_websocket_url {
            if url.starts_with("wss://") {
                return Ok(with_transcription_parameters(url));
            }
            return Err("CLOUDFLARE_WEBSOCKET_URL must use wss://".to_string());
        }

        let account = self
            .cloudflare_account_id
            .as_deref()
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(|| "CLOUDFLARE_ACCOUNT_ID is required for transcription".to_string())?;
        let gateway = self
            .cloudflare_gateway_name
            .as_deref()
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(|| {
                "CLOUDFLARE_AI_GATEWAY_NAME is required for transcription".to_string()
            })?;
        Ok(format!(
            "wss://gateway.ai.cloudflare.com/v1/{account}/{gateway}/workers-ai?model=%40cf%2Fdeepgram%2Fnova-3&encoding=linear16&sample_rate=16000&interim_results=true"
        ))
    }
}

fn with_transcription_parameters(url: &str) -> String {
    let mut result = url.to_string();
    let mut separator = if url.contains('?') {
        if url.ends_with('?') || url.ends_with('&') {
            ""
        } else {
            "&"
        }
    } else {
        "?"
    };

    for (key, value) in [
        ("model", "%40cf%2Fdeepgram%2Fnova-3"),
        ("encoding", "linear16"),
        ("sample_rate", "16000"),
        ("interim_results", "true"),
    ] {
        if !result.contains(&format!("{key}=")) {
            result.push_str(separator);
            result.push_str(key);
            result.push('=');
            result.push_str(value);
            separator = "&";
        }
    }
    result
}

fn optional_env(key: &str) -> Option<String> {
    env::var(key)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

#[cfg(test)]
mod tests {
    use super::{Config, DEFAULT_PORT, with_transcription_parameters};

    fn empty_config() -> Config {
        Config {
            bind_address: "127.0.0.1".to_string(),
            port: DEFAULT_PORT,
            owner_access_token: None,
            cloudflare_account_id: None,
            cloudflare_gateway_name: None,
            cloudflare_websocket_url: None,
        }
    }

    #[test]
    fn default_port_matches_fly_http_service_port() {
        assert_eq!(DEFAULT_PORT, 8080);
        assert_eq!(empty_config().socket_address(), "127.0.0.1:8080");
    }

    #[test]
    fn missing_transcription_configuration_is_reported() {
        assert!(
            empty_config()
                .transcription_url()
                .unwrap_err()
                .contains("CLOUDFLARE_ACCOUNT_ID")
        );
    }

    #[test]
    fn custom_url_must_use_tls() {
        let mut config = empty_config();
        config.cloudflare_websocket_url = Some("ws://localhost:9000".to_string());
        assert!(config.transcription_url().unwrap_err().contains("wss://"));
    }

    #[test]
    fn generated_url_enables_interim_results_and_pcm_audio() {
        let mut config = empty_config();
        config.cloudflare_account_id = Some("account".to_string());
        config.cloudflare_gateway_name = Some("gateway".to_string());
        let url = config.transcription_url().unwrap();
        assert!(url.contains("model=%40cf%2Fdeepgram%2Fnova-3"));
        assert!(url.contains("encoding=linear16"));
        assert!(url.contains("sample_rate=16000"));
        assert!(url.contains("interim_results=true"));
    }

    #[test]
    fn custom_url_without_query_uses_one_question_mark() {
        assert_eq!(
            with_transcription_parameters("wss://example.test/transcribe"),
            "wss://example.test/transcribe?model=%40cf%2Fdeepgram%2Fnova-3&encoding=linear16&sample_rate=16000&interim_results=true"
        );
    }

    #[test]
    fn custom_url_with_existing_query_uses_ampersands() {
        assert_eq!(
            with_transcription_parameters("wss://example.test/transcribe?region=us"),
            "wss://example.test/transcribe?region=us&model=%40cf%2Fdeepgram%2Fnova-3&encoding=linear16&sample_rate=16000&interim_results=true"
        );
    }

    #[test]
    fn custom_url_preserves_existing_transcription_parameters() {
        assert_eq!(
            with_transcription_parameters(
                "wss://example.test/transcribe?model=custom&encoding=linear16"
            ),
            "wss://example.test/transcribe?model=custom&encoding=linear16&sample_rate=16000&interim_results=true"
        );
    }

    #[test]
    fn custom_url_with_empty_query_appends_without_extra_separator() {
        assert_eq!(
            with_transcription_parameters("wss://example.test/transcribe?"),
            "wss://example.test/transcribe?model=%40cf%2Fdeepgram%2Fnova-3&encoding=linear16&sample_rate=16000&interim_results=true"
        );
    }
}
