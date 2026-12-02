pub mod send_audio;
pub mod start_transcription;
pub mod stop_transcription;

use std::sync::Arc;

use endpoint_libs::libs::ws::WebsocketServer;

use crate::config::Config;
use crate::handlers::send_audio::MethodSendAudio;
use crate::handlers::start_transcription::MethodStartTranscription;
use crate::handlers::stop_transcription::MethodStopTranscription;
use crate::session::{SessionDisconnectCleanup, SessionRegistry};

pub fn register_handlers(
    server: &mut WebsocketServer,
    config: Arc<Config>,
    sessions: Arc<SessionRegistry>,
) {
    let toolbox = server.toolbox.clone();
    server.add_on_disconnect_hook(SessionDisconnectCleanup {
        registry: Arc::clone(&sessions),
    });
    server.add_handler(MethodStartTranscription {
        config,
        sessions: Arc::clone(&sessions),
        toolbox,
    });
    server.add_handler(MethodSendAudio {
        sessions: Arc::clone(&sessions),
    });
    server.add_handler(MethodStopTranscription { sessions });
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use endpoint_libs::libs::peer::PeerIdentity;
    use endpoint_libs::libs::toolbox::{RequestContext, Toolbox};
    use endpoint_libs::libs::ws::OnDisconnect;
    use endpoint_libs::libs::ws::handler::{HandlerError, RequestHandler};

    use crate::codegen::model::{
        EnumErrorCode, SendAudioRequest, StartTranscriptionRequest, StopTranscriptionRequest,
    };
    use crate::config::{Config, MAX_AUDIO_FRAME_BYTES};
    use crate::handlers::send_audio::MethodSendAudio;
    use crate::handlers::start_transcription::MethodStartTranscription;
    use crate::handlers::stop_transcription::MethodStopTranscription;
    use crate::session::{
        MAX_TOKEN_BYTES, SessionDisconnectCleanup, SessionHandle, SessionRegistry,
    };

    fn valid_owner_token() -> String {
        "o".repeat(32)
    }

    fn test_config(owner_token: Option<String>, url: Option<&str>) -> Arc<Config> {
        Arc::new(Config {
            bind_address: "127.0.0.1".to_string(),
            port: 0,
            owner_access_token: owner_token,
            cloudflare_account_id: None,
            cloudflare_gateway_name: None,
            cloudflare_websocket_url: url.map(str::to_string),
        })
    }

    fn test_ctx(connection_id: u32) -> RequestContext {
        let mut ctx = RequestContext::empty();
        ctx.connection_id = connection_id;
        ctx
    }

    fn public_error_code_and_message<
        E: Into<endpoint_libs::libs::toolbox::CustomError> + std::fmt::Debug,
    >(
        err: HandlerError<E>,
    ) -> (u32, String) {
        match err {
            HandlerError::Public(err) => {
                let err = err.into();
                let message = err
                    .params
                    .get("message")
                    .and_then(|value| value.as_str())
                    .unwrap_or_default()
                    .to_string();
                (err.code.to_u32(), message)
            }
            other => panic!("expected Public error, got {other:?}"),
        }
    }

    #[test]
    fn accepts_valid_start_request_json() {
        let req: StartTranscriptionRequest =
            serde_json::from_str(r#"{"ownerToken":"owner-secret","cloudflareToken":"cf-secret"}"#)
                .unwrap();
        assert_eq!(req.owner_token, "owner-secret");
        assert_eq!(req.cloudflare_token, "cf-secret");
    }

    #[test]
    fn rejects_missing_token_fields_in_start_request() {
        assert!(serde_json::from_str::<StartTranscriptionRequest>(r#"{}"#).is_err());
        assert!(
            serde_json::from_str::<StartTranscriptionRequest>(r#"{"ownerToken":"only-owner"}"#)
                .is_err()
        );
    }

    #[test]
    fn rejects_empty_and_oversized_tokens() {
        nagoya::block_on(async {
            let handler = MethodStartTranscription {
                config: test_config(Some(valid_owner_token()), None),
                sessions: Arc::new(SessionRegistry::new()),
                toolbox: Toolbox::new(),
            };

            let err = handler
                .handle(
                    test_ctx(1),
                    StartTranscriptionRequest {
                        owner_token: valid_owner_token(),
                        cloudflare_token: "   ".to_string(),
                    },
                )
                .await
                .unwrap_err();
            let (code, message) = public_error_code_and_message(err);
            assert_eq!(code, EnumErrorCode::BadRequest as u32);
            assert_eq!(message, "invalid_token");

            let err = handler
                .handle(
                    test_ctx(1),
                    StartTranscriptionRequest {
                        owner_token: valid_owner_token(),
                        cloudflare_token: "x".repeat(MAX_TOKEN_BYTES + 1),
                    },
                )
                .await
                .unwrap_err();
            let (code, message) = public_error_code_and_message(err);
            assert_eq!(code, EnumErrorCode::BadRequest as u32);
            assert_eq!(message, "invalid_token");
        });
    }

    #[test]
    fn rejects_when_owner_access_token_is_unconfigured_or_too_short() {
        nagoya::block_on(async {
            for token in [None, Some("short-token".to_string())] {
                let handler = MethodStartTranscription {
                    config: test_config(token, None),
                    sessions: Arc::new(SessionRegistry::new()),
                    toolbox: Toolbox::new(),
                };
                let err = handler
                    .handle(
                        test_ctx(1),
                        StartTranscriptionRequest {
                            owner_token: valid_owner_token(),
                            cloudflare_token: "test-token".to_string(),
                        },
                    )
                    .await
                    .unwrap_err();
                let (code, message) = public_error_code_and_message(err);
                assert_eq!(code, EnumErrorCode::ServiceUnavailable as u32);
                assert_eq!(message, "owner_access_not_configured");
            }
        });
    }

    #[test]
    fn rejects_invalid_owner_token_before_upstream_connection() {
        nagoya::block_on(async {
            let handler = MethodStartTranscription {
                config: test_config(Some(valid_owner_token()), None),
                sessions: Arc::new(SessionRegistry::new()),
                toolbox: Toolbox::new(),
            };
            let err = handler
                .handle(
                    test_ctx(1),
                    StartTranscriptionRequest {
                        owner_token: "wrong-owner-token-that-is-long-enough".to_string(),
                        cloudflare_token: "test-token".to_string(),
                    },
                )
                .await
                .unwrap_err();
            let (code, message) = public_error_code_and_message(err);
            assert_eq!(code, EnumErrorCode::Unauthorized as u32);
            assert_eq!(message, "unauthorized");
        });
    }

    #[test]
    fn reports_missing_cloudflare_configuration() {
        nagoya::block_on(async {
            let handler = MethodStartTranscription {
                config: test_config(Some(valid_owner_token()), None),
                sessions: Arc::new(SessionRegistry::new()),
                toolbox: Toolbox::new(),
            };
            let err = handler
                .handle(
                    test_ctx(1),
                    StartTranscriptionRequest {
                        owner_token: valid_owner_token(),
                        cloudflare_token: "test-token".to_string(),
                    },
                )
                .await
                .unwrap_err();
            let (code, message) = public_error_code_and_message(err);
            assert_eq!(code, EnumErrorCode::ServiceUnavailable as u32);
            assert_eq!(message, "transcription_not_configured");
        });
    }

    #[test]
    fn reports_upstream_connection_failure() {
        let _ = nago_rustls::rustls::crypto::ring::default_provider().install_default();
        nagoya::block_on(async {
            let sessions = Arc::new(SessionRegistry::new());
            let handler = MethodStartTranscription {
                config: test_config(Some(valid_owner_token()), Some("wss://127.0.0.1:1")),
                sessions: Arc::clone(&sessions),
                toolbox: Toolbox::new(),
            };
            let err = handler
                .handle(
                    test_ctx(1),
                    StartTranscriptionRequest {
                        owner_token: valid_owner_token(),
                        cloudflare_token: "test-token".to_string(),
                    },
                )
                .await
                .unwrap_err();
            let (code, message) = public_error_code_and_message(err);
            assert_eq!(code, EnumErrorCode::BadGateway as u32);
            assert_eq!(message, "upstream_connection_failed");
            assert!(sessions.get(1).is_none());
        });
    }

    #[test]
    fn send_audio_enforces_frame_size_and_active_session() {
        nagoya::block_on(async {
            let sessions = Arc::new(SessionRegistry::new());
            let handler = MethodSendAudio {
                sessions: Arc::clone(&sessions),
            };

            let err = handler
                .handle(
                    test_ctx(7),
                    SendAudioRequest {
                        pcm: vec![0u8; MAX_AUDIO_FRAME_BYTES + 1],
                    },
                )
                .await
                .unwrap_err();
            let (code, message) = public_error_code_and_message(err);
            assert_eq!(code, EnumErrorCode::PayloadTooLarge as u32);
            assert_eq!(message, "audio_frame_too_large");

            let err = handler
                .handle(
                    test_ctx(7),
                    SendAudioRequest {
                        pcm: vec![1, 2, 3, 4],
                    },
                )
                .await
                .unwrap_err();
            let (code, message) = public_error_code_and_message(err);
            assert_eq!(code, EnumErrorCode::PreconditionFailed as u32);
            assert_eq!(message, "no_active_session");

            let session = Arc::new(SessionHandle::new());
            sessions.insert(7, session);
            let resp = handler
                .handle(
                    test_ctx(7),
                    SendAudioRequest {
                        pcm: vec![1, 2, 3, 4],
                    },
                )
                .await
                .unwrap();
            assert!(resp.accepted);
        });
    }

    #[test]
    fn stop_transcription_and_disconnect_before_start() {
        nagoya::block_on(async {
            let sessions = Arc::new(SessionRegistry::new());
            let stop = MethodStopTranscription {
                sessions: Arc::clone(&sessions),
            };
            let cleanup = SessionDisconnectCleanup {
                registry: Arc::clone(&sessions),
            };

            cleanup.on_disconnect(9, &PeerIdentity::Unknown).await;
            let resp = stop
                .handle(test_ctx(9), StopTranscriptionRequest {})
                .await
                .unwrap();
            assert!(!resp.stopped);

            let session = Arc::new(SessionHandle::new());
            sessions.insert(9, session);
            let resp = stop
                .handle(test_ctx(9), StopTranscriptionRequest {})
                .await
                .unwrap();
            assert!(resp.stopped);
            assert!(sessions.get(9).is_none());
        });
    }
}
