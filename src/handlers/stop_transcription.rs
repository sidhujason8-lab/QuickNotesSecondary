use std::sync::Arc;

use async_trait::async_trait;
use endpoint_libs::libs::toolbox::{CustomError, RequestContext};
use endpoint_libs::libs::ws::handler::{RequestHandler, Response};

use crate::codegen::model::{StopTranscriptionRequest, StopTranscriptionResponse};
use crate::session::SessionRegistry;

#[derive(Clone)]
pub struct MethodStopTranscription {
    pub sessions: Arc<SessionRegistry>,
}

#[async_trait(?Send)]
impl RequestHandler for MethodStopTranscription {
    type Request = StopTranscriptionRequest;
    type Error = CustomError;

    async fn handle(&self, ctx: RequestContext, _req: Self::Request) -> Response<Self::Request> {
        let stopped = self.sessions.remove_and_stop(ctx.connection_id);
        Ok(StopTranscriptionResponse { stopped })
    }
}
