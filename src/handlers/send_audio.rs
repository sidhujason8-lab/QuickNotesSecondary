use std::sync::Arc;

use async_trait::async_trait;
use endpoint_libs::libs::toolbox::{CustomError, RequestContext};
use endpoint_libs::libs::ws::handler::{RequestHandler, Response};

use crate::codegen::model::{EnumErrorCode, SendAudioRequest, SendAudioResponse};
use crate::config::MAX_AUDIO_FRAME_BYTES;
use crate::session::SessionRegistry;

#[derive(Clone)]
pub struct MethodSendAudio {
    pub sessions: Arc<SessionRegistry>,
}

#[async_trait(?Send)]
impl RequestHandler for MethodSendAudio {
    type Request = SendAudioRequest;
    type Error = CustomError;

    async fn handle(&self, ctx: RequestContext, req: Self::Request) -> Response<Self::Request> {
        if req.pcm.len() > MAX_AUDIO_FRAME_BYTES {
            return Err(CustomError::new(EnumErrorCode::PayloadTooLarge)
                .with_message("audio_frame_too_large")
                .into());
        }

        let Some(session) = self.sessions.get(ctx.connection_id) else {
            return Err(CustomError::new(EnumErrorCode::PreconditionFailed)
                .with_message("no_active_session")
                .into());
        };

        if !session.send_audio(req.pcm) {
            return Err(CustomError::new(EnumErrorCode::Gone)
                .with_message("session_closed")
                .into());
        }

        Ok(SendAudioResponse { accepted: true })
    }
}
