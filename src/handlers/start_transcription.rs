use std::sync::Arc;

use async_trait::async_trait;
use endpoint_libs::libs::toolbox::{ArcToolbox, CustomError, RequestContext};
use endpoint_libs::libs::ws::handler::{RequestHandler, Response};
use secrecy::{ExposeSecret, SecretString};

use crate::admission::owner_access_is_configured;
use crate::codegen::model::{EnumErrorCode, StartTranscriptionRequest, StartTranscriptionResponse};
use crate::config::{Config, MAX_CONTROL_MESSAGE_BYTES};
use crate::session::{
    SessionRegistry, UpstreamStartError, constant_time_eq, start_upstream_session, validate_token,
};

#[derive(Clone)]
pub struct MethodStartTranscription {
    pub config: Arc<Config>,
    pub sessions: Arc<SessionRegistry>,
    pub toolbox: ArcToolbox,
}

#[async_trait(?Send)]
impl RequestHandler for MethodStartTranscription {
    type Request = StartTranscriptionRequest;
    type Error = CustomError;

    async fn handle(&self, ctx: RequestContext, req: Self::Request) -> Response<Self::Request> {
        let owner_token = SecretString::from(req.owner_token);
        let cloudflare_token = SecretString::from(req.cloudflare_token);

        if owner_token
            .expose_secret()
            .len()
            .saturating_add(cloudflare_token.expose_secret().len())
            > MAX_CONTROL_MESSAGE_BYTES
        {
            return Err(CustomError::new(EnumErrorCode::PayloadTooLarge)
                .with_message("control_message_too_large")
                .into());
        }

        if !validate_token(owner_token.expose_secret())
            || !validate_token(cloudflare_token.expose_secret())
        {
            return Err(CustomError::new(EnumErrorCode::BadRequest)
                .with_message("invalid_token")
                .into());
        }

        let Some(expected_owner_token) = self
            .config
            .owner_access_token
            .as_deref()
            .filter(|token| owner_access_is_configured(Some(token)))
        else {
            return Err(CustomError::new(EnumErrorCode::ServiceUnavailable)
                .with_message("owner_access_not_configured")
                .into());
        };

        if !constant_time_eq(
            expected_owner_token.as_bytes(),
            owner_token.expose_secret().as_bytes(),
        ) {
            return Err(CustomError::new(EnumErrorCode::Unauthorized)
                .with_message("unauthorized")
                .into());
        }
        drop(owner_token);

        let url = self.config.transcription_url().map_err(|_| {
            CustomError::new(EnumErrorCode::ServiceUnavailable)
                .with_message("transcription_not_configured")
        })?;

        start_upstream_session(
            ctx,
            Arc::clone(&self.toolbox),
            Arc::clone(&self.sessions),
            url,
            cloudflare_token,
        )
        .await
        .map_err(|error| match error {
            UpstreamStartError::InvalidUrl => {
                CustomError::new(EnumErrorCode::InternalError).with_message("invalid_upstream_url")
            }
            UpstreamStartError::InvalidToken => {
                CustomError::new(EnumErrorCode::BadRequest).with_message("invalid_token")
            }
            UpstreamStartError::ConnectionFailed => CustomError::new(EnumErrorCode::BadGateway)
                .with_message("upstream_connection_failed"),
        })?;

        Ok(StartTranscriptionResponse { started: true })
    }
}
