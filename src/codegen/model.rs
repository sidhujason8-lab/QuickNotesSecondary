use endpoint_libs::libs::error_code::ErrorCode;
use endpoint_libs::libs::types::*;
use endpoint_libs::libs::ws::toolbox::CustomError;
use endpoint_libs::libs::ws::*;
use num_derive::FromPrimitive;
use serde::*;
use strum_macros::{Display, EnumString};

use psc_nanoid::{Nanoid, alphabet::Base62Alphabet};
use std::net::IpAddr;

#[derive(
    Debug,
    Clone,
    Copy,
    Serialize,
    Deserialize,
    FromPrimitive,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    EnumString,
    Display,
    Hash,
)]
pub enum UserRole {
    /// Unauthenticated
    Public = 0,
}
#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct TranscriptEvent {
    pub text: String,
    pub is_final: bool,
}

#[derive(
    Debug,
    Clone,
    Copy,
    Serialize,
    Deserialize,
    FromPrimitive,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    EnumString,
    Display,
    Hash,
)]
pub enum EnumEndpoint {
    StartTranscription = 10001,
    SendAudio = 10002,
    StopTranscription = 10003,
}

impl EnumEndpoint {
    pub fn schema(&self) -> endpoint_libs::model::EndpointSchema {
        let schema = match self {
            Self::StartTranscription => StartTranscriptionRequest::SCHEMA,
            Self::SendAudio => SendAudioRequest::SCHEMA,
            Self::StopTranscription => StopTranscriptionRequest::SCHEMA,
        };
        serde_json::from_str(schema).unwrap()
    }
}

/// JSON-serialized shared struct/enum definitions referenced by endpoint schemas.
pub const TYPE_DEFINITIONS: &'static str = r#"[
  {
    "Struct": {
      "name": "TranscriptEvent",
      "fields": [
        {
          "name": "text",
          "ty": "String"
        },
        {
          "name": "is_final",
          "ty": "Boolean"
        }
      ]
    }
  },
  {
    "Enum": {
      "name": "UserRole",
      "variants": [
        {
          "name": "Public",
          "description": "Unauthenticated",
          "value": 0
        }
      ]
    }
  },
  {
    "Enum": {
      "name": "ErrorCode",
      "variants": [
        {
          "name": "BadRequest",
          "description": "Bad request",
          "value": 100400
        },
        {
          "name": "Unauthorized",
          "description": "Authentication is required",
          "value": 100401
        },
        {
          "name": "PaymentRequired",
          "description": "Payment is required",
          "value": 100402
        },
        {
          "name": "Forbidden",
          "description": "Access is forbidden",
          "value": 100403
        },
        {
          "name": "NotFound",
          "description": "Resource was not found",
          "value": 100404
        },
        {
          "name": "MethodNotAllowed",
          "description": "Method is not allowed",
          "value": 100405
        },
        {
          "name": "NotAcceptable",
          "description": "Response format is not acceptable",
          "value": 100406
        },
        {
          "name": "ProxyAuthenticationRequired",
          "description": "Proxy authentication is required",
          "value": 100407
        },
        {
          "name": "RequestTimeout",
          "description": "Request timed out",
          "value": 100408
        },
        {
          "name": "Conflict",
          "description": "Request conflicts with current state",
          "value": 100409
        },
        {
          "name": "Gone",
          "description": "Resource is gone",
          "value": 100410
        },
        {
          "name": "LengthRequired",
          "description": "Content length is required",
          "value": 100411
        },
        {
          "name": "PreconditionFailed",
          "description": "Precondition failed",
          "value": 100412
        },
        {
          "name": "PayloadTooLarge",
          "description": "Payload is too large",
          "value": 100413
        },
        {
          "name": "UriTooLong",
          "description": "URI is too long",
          "value": 100414
        },
        {
          "name": "UnsupportedMediaType",
          "description": "Media type is unsupported",
          "value": 100415
        },
        {
          "name": "RangeNotSatisfiable",
          "description": "Requested range cannot be satisfied",
          "value": 100416
        },
        {
          "name": "ExpectationFailed",
          "description": "Expectation failed",
          "value": 100417
        },
        {
          "name": "ImATeapot",
          "description": "I'm a teapot",
          "value": 100418
        },
        {
          "name": "MisdirectedRequest",
          "description": "Request was misdirected",
          "value": 100421
        },
        {
          "name": "UnprocessableEntity",
          "description": "Entity could not be processed",
          "value": 100422
        },
        {
          "name": "Locked",
          "description": "Resource is locked",
          "value": 100423
        },
        {
          "name": "FailedDependency",
          "description": "Dependency failed",
          "value": 100424
        },
        {
          "name": "UpgradeRequired",
          "description": "Request must be upgraded",
          "value": 100426
        },
        {
          "name": "PreconditionRequired",
          "description": "Precondition is required",
          "value": 100428
        },
        {
          "name": "TooManyRequests",
          "description": "Too many requests",
          "value": 100429
        },
        {
          "name": "RequestHeaderFieldsTooLarge",
          "description": "Request header fields are too large",
          "value": 100431
        },
        {
          "name": "UnavailableForLegalReasons",
          "description": "Unavailable for legal reasons",
          "value": 100451
        },
        {
          "name": "InternalError",
          "description": "Internal server error",
          "value": 100500
        },
        {
          "name": "NotImplemented",
          "description": "Endpoint is not implemented",
          "value": 100501
        },
        {
          "name": "BadGateway",
          "description": "Bad gateway",
          "value": 100502
        },
        {
          "name": "ServiceUnavailable",
          "description": "Service is unavailable",
          "value": 100503
        },
        {
          "name": "GatewayTimeout",
          "description": "Gateway timed out",
          "value": 100504
        },
        {
          "name": "HttpVersionNotSupported",
          "description": "HTTP version is not supported",
          "value": 100505
        },
        {
          "name": "VariantAlsoNegotiates",
          "description": "Content negotiation variant problem",
          "value": 100506
        },
        {
          "name": "InsufficientStorage",
          "description": "Insufficient storage",
          "value": 100507
        },
        {
          "name": "LoopDetected",
          "description": "Loop was detected",
          "value": 100508
        },
        {
          "name": "NotExtended",
          "description": "Request must be extended",
          "value": 100510
        },
        {
          "name": "NetworkAuthenticationRequired",
          "description": "Network authentication is required",
          "value": 100511
        }
      ]
    }
  }
]"#;

/// Builds the type registry over all shared definitions, for use with
/// `WebsocketServer::enable_mcp()`.
pub fn type_registry() -> endpoint_libs::model::TypeRegistry {
    let types: Vec<endpoint_libs::model::Type> =
        serde_json::from_str(TYPE_DEFINITIONS).expect("Invalid embedded type definitions");
    let mut registry = endpoint_libs::model::TypeRegistry::new();
    registry.add_all(types.iter());
    registry
}

#[derive(
    Debug,
    Clone,
    Copy,
    Serialize,
    Deserialize,
    FromPrimitive,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    EnumString,
    Display,
    Hash,
)]
pub enum EnumErrorCode {
    /// Bad request
    BadRequest = 100400,
    /// Authentication is required
    Unauthorized = 100401,
    /// Payment is required
    PaymentRequired = 100402,
    /// Access is forbidden
    Forbidden = 100403,
    /// Resource was not found
    NotFound = 100404,
    /// Method is not allowed
    MethodNotAllowed = 100405,
    /// Response format is not acceptable
    NotAcceptable = 100406,
    /// Proxy authentication is required
    ProxyAuthenticationRequired = 100407,
    /// Request timed out
    RequestTimeout = 100408,
    /// Request conflicts with current state
    Conflict = 100409,
    /// Resource is gone
    Gone = 100410,
    /// Content length is required
    LengthRequired = 100411,
    /// Precondition failed
    PreconditionFailed = 100412,
    /// Payload is too large
    PayloadTooLarge = 100413,
    /// URI is too long
    UriTooLong = 100414,
    /// Media type is unsupported
    UnsupportedMediaType = 100415,
    /// Requested range cannot be satisfied
    RangeNotSatisfiable = 100416,
    /// Expectation failed
    ExpectationFailed = 100417,
    /// I'm a teapot
    ImATeapot = 100418,
    /// Request was misdirected
    MisdirectedRequest = 100421,
    /// Entity could not be processed
    UnprocessableEntity = 100422,
    /// Resource is locked
    Locked = 100423,
    /// Dependency failed
    FailedDependency = 100424,
    /// Request must be upgraded
    UpgradeRequired = 100426,
    /// Precondition is required
    PreconditionRequired = 100428,
    /// Too many requests
    TooManyRequests = 100429,
    /// Request header fields are too large
    RequestHeaderFieldsTooLarge = 100431,
    /// Unavailable for legal reasons
    UnavailableForLegalReasons = 100451,
    /// Internal server error
    InternalError = 100500,
    /// Endpoint is not implemented
    NotImplemented = 100501,
    /// Bad gateway
    BadGateway = 100502,
    /// Service is unavailable
    ServiceUnavailable = 100503,
    /// Gateway timed out
    GatewayTimeout = 100504,
    /// HTTP version is not supported
    HttpVersionNotSupported = 100505,
    /// Content negotiation variant problem
    VariantAlsoNegotiates = 100506,
    /// Insufficient storage
    InsufficientStorage = 100507,
    /// Loop was detected
    LoopDetected = 100508,
    /// Request must be extended
    NotExtended = 100510,
    /// Network authentication is required
    NetworkAuthenticationRequired = 100511,
}

impl From<EnumErrorCode> for ErrorCode {
    fn from(e: EnumErrorCode) -> Self {
        ErrorCode::new(e as _)
    }
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SendAudioRequest {
    pub pcm: Vec<u8>,
}
#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SendAudioResponse {
    pub accepted: bool,
}
#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct StartTranscriptionRequest {
    pub owner_token: String,
    pub cloudflare_token: String,
}
#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct StartTranscriptionResponse {
    pub started: bool,
}
#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct StopTranscriptionRequest {}
#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct StopTranscriptionResponse {
    pub stopped: bool,
}

impl WsRequest for StartTranscriptionRequest {
    type Response = StartTranscriptionResponse;
    const METHOD_ID: u32 = 10001;
    const ROLES: &[u32] = &[0];
    const SCHEMA: &'static str = r#"{
  "name": "StartTranscription",
  "code": 10001,
  "parameters": [
    {
      "name": "owner_token",
      "ty": "String"
    },
    {
      "name": "cloudflare_token",
      "ty": "String"
    }
  ],
  "returns": [
    {
      "name": "started",
      "ty": "Boolean"
    }
  ],
  "stream_response": {
    "StructTable": {
      "struct_ref": "TranscriptEvent"
    }
  },
  "description": "Authenticate with the owner access token and Cloudflare token, open an upstream live transcription session, and stream TranscriptEvent frames as speech is recognized.",
  "json_schema": null,
  "roles": [
    "UserRole::Public"
  ],
  "errors": []
}"#;
}
impl WsResponse for StartTranscriptionResponse {
    type Request = StartTranscriptionRequest;
}

impl WsRequest for SendAudioRequest {
    type Response = SendAudioResponse;
    const METHOD_ID: u32 = 10002;
    const ROLES: &[u32] = &[0];
    const SCHEMA: &'static str = r#"{
  "name": "SendAudio",
  "code": 10002,
  "parameters": [
    {
      "name": "pcm",
      "ty": "Bytea"
    }
  ],
  "returns": [
    {
      "name": "accepted",
      "ty": "Boolean"
    }
  ],
  "stream_response": null,
  "description": "Send a chunk of 16 kHz mono signed 16-bit little-endian PCM audio bytes to the active transcription session.",
  "json_schema": null,
  "roles": [
    "UserRole::Public"
  ],
  "errors": []
}"#;
}
impl WsResponse for SendAudioResponse {
    type Request = SendAudioRequest;
}

impl WsRequest for StopTranscriptionRequest {
    type Response = StopTranscriptionResponse;
    const METHOD_ID: u32 = 10003;
    const ROLES: &[u32] = &[0];
    const SCHEMA: &'static str = r#"{
  "name": "StopTranscription",
  "code": 10003,
  "parameters": [],
  "returns": [
    {
      "name": "stopped",
      "ty": "Boolean"
    }
  ],
  "stream_response": null,
  "description": "Stop the active transcription session and close the upstream transcription stream.",
  "json_schema": null,
  "roles": [
    "UserRole::Public"
  ],
  "errors": []
}"#;
}
impl WsResponse for StopTranscriptionResponse {
    type Request = StopTranscriptionRequest;
}
