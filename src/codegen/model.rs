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
    #[doc = "Unauthenticated"]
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
pub const TYPE_DEFINITIONS: &'static str = "[\n  {\n    \"Struct\": {\n      \"name\": \"TranscriptEvent\",\n      \"fields\": [\n        {\n          \"name\": \"text\",\n          \"ty\": \"String\"\n        },\n        {\n          \"name\": \"is_final\",\n          \"ty\": \"Boolean\"\n        }\n      ]\n    }\n  },\n  {\n    \"Enum\": {\n      \"name\": \"UserRole\",\n      \"variants\": [\n        {\n          \"name\": \"Public\",\n          \"description\": \"Unauthenticated\",\n          \"value\": 0\n        }\n      ]\n    }\n  },\n  {\n    \"Enum\": {\n      \"name\": \"ErrorCode\",\n      \"variants\": [\n        {\n          \"name\": \"BadRequest\",\n          \"description\": \"Bad request\",\n          \"value\": 100400\n        },\n        {\n          \"name\": \"Unauthorized\",\n          \"description\": \"Authentication is required\",\n          \"value\": 100401\n        },\n        {\n          \"name\": \"PaymentRequired\",\n          \"description\": \"Payment is required\",\n          \"value\": 100402\n        },\n        {\n          \"name\": \"Forbidden\",\n          \"description\": \"Access is forbidden\",\n          \"value\": 100403\n        },\n        {\n          \"name\": \"NotFound\",\n          \"description\": \"Resource was not found\",\n          \"value\": 100404\n        },\n        {\n          \"name\": \"MethodNotAllowed\",\n          \"description\": \"Method is not allowed\",\n          \"value\": 100405\n        },\n        {\n          \"name\": \"NotAcceptable\",\n          \"description\": \"Response format is not acceptable\",\n          \"value\": 100406\n        },\n        {\n          \"name\": \"ProxyAuthenticationRequired\",\n          \"description\": \"Proxy authentication is required\",\n          \"value\": 100407\n        },\n        {\n          \"name\": \"RequestTimeout\",\n          \"description\": \"Request timed out\",\n          \"value\": 100408\n        },\n        {\n          \"name\": \"Conflict\",\n          \"description\": \"Request conflicts with current state\",\n          \"value\": 100409\n        },\n        {\n          \"name\": \"Gone\",\n          \"description\": \"Resource is gone\",\n          \"value\": 100410\n        },\n        {\n          \"name\": \"LengthRequired\",\n          \"description\": \"Content length is required\",\n          \"value\": 100411\n        },\n        {\n          \"name\": \"PreconditionFailed\",\n          \"description\": \"Precondition failed\",\n          \"value\": 100412\n        },\n        {\n          \"name\": \"PayloadTooLarge\",\n          \"description\": \"Payload is too large\",\n          \"value\": 100413\n        },\n        {\n          \"name\": \"UriTooLong\",\n          \"description\": \"URI is too long\",\n          \"value\": 100414\n        },\n        {\n          \"name\": \"UnsupportedMediaType\",\n          \"description\": \"Media type is unsupported\",\n          \"value\": 100415\n        },\n        {\n          \"name\": \"RangeNotSatisfiable\",\n          \"description\": \"Requested range cannot be satisfied\",\n          \"value\": 100416\n        },\n        {\n          \"name\": \"ExpectationFailed\",\n          \"description\": \"Expectation failed\",\n          \"value\": 100417\n        },\n        {\n          \"name\": \"ImATeapot\",\n          \"description\": \"I'm a teapot\",\n          \"value\": 100418\n        },\n        {\n          \"name\": \"MisdirectedRequest\",\n          \"description\": \"Request was misdirected\",\n          \"value\": 100421\n        },\n        {\n          \"name\": \"UnprocessableEntity\",\n          \"description\": \"Entity could not be processed\",\n          \"value\": 100422\n        },\n        {\n          \"name\": \"Locked\",\n          \"description\": \"Resource is locked\",\n          \"value\": 100423\n        },\n        {\n          \"name\": \"FailedDependency\",\n          \"description\": \"Dependency failed\",\n          \"value\": 100424\n        },\n        {\n          \"name\": \"UpgradeRequired\",\n          \"description\": \"Request must be upgraded\",\n          \"value\": 100426\n        },\n        {\n          \"name\": \"PreconditionRequired\",\n          \"description\": \"Precondition is required\",\n          \"value\": 100428\n        },\n        {\n          \"name\": \"TooManyRequests\",\n          \"description\": \"Too many requests\",\n          \"value\": 100429\n        },\n        {\n          \"name\": \"RequestHeaderFieldsTooLarge\",\n          \"description\": \"Request header fields are too large\",\n          \"value\": 100431\n        },\n        {\n          \"name\": \"UnavailableForLegalReasons\",\n          \"description\": \"Unavailable for legal reasons\",\n          \"value\": 100451\n        },\n        {\n          \"name\": \"InternalError\",\n          \"description\": \"Internal server error\",\n          \"value\": 100500\n        },\n        {\n          \"name\": \"NotImplemented\",\n          \"description\": \"Endpoint is not implemented\",\n          \"value\": 100501\n        },\n        {\n          \"name\": \"BadGateway\",\n          \"description\": \"Bad gateway\",\n          \"value\": 100502\n        },\n        {\n          \"name\": \"ServiceUnavailable\",\n          \"description\": \"Service is unavailable\",\n          \"value\": 100503\n        },\n        {\n          \"name\": \"GatewayTimeout\",\n          \"description\": \"Gateway timed out\",\n          \"value\": 100504\n        },\n        {\n          \"name\": \"HttpVersionNotSupported\",\n          \"description\": \"HTTP version is not supported\",\n          \"value\": 100505\n        },\n        {\n          \"name\": \"VariantAlsoNegotiates\",\n          \"description\": \"Content negotiation variant problem\",\n          \"value\": 100506\n        },\n        {\n          \"name\": \"InsufficientStorage\",\n          \"description\": \"Insufficient storage\",\n          \"value\": 100507\n        },\n        {\n          \"name\": \"LoopDetected\",\n          \"description\": \"Loop was detected\",\n          \"value\": 100508\n        },\n        {\n          \"name\": \"NotExtended\",\n          \"description\": \"Request must be extended\",\n          \"value\": 100510\n        },\n        {\n          \"name\": \"NetworkAuthenticationRequired\",\n          \"description\": \"Network authentication is required\",\n          \"value\": 100511\n        }\n      ]\n    }\n  }\n]";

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
    #[doc = "Bad request"]
    BadRequest = 100400,
    #[doc = "Authentication is required"]
    Unauthorized = 100401,
    #[doc = "Payment is required"]
    PaymentRequired = 100402,
    #[doc = "Access is forbidden"]
    Forbidden = 100403,
    #[doc = "Resource was not found"]
    NotFound = 100404,
    #[doc = "Method is not allowed"]
    MethodNotAllowed = 100405,
    #[doc = "Response format is not acceptable"]
    NotAcceptable = 100406,
    #[doc = "Proxy authentication is required"]
    ProxyAuthenticationRequired = 100407,
    #[doc = "Request timed out"]
    RequestTimeout = 100408,
    #[doc = "Request conflicts with current state"]
    Conflict = 100409,
    #[doc = "Resource is gone"]
    Gone = 100410,
    #[doc = "Content length is required"]
    LengthRequired = 100411,
    #[doc = "Precondition failed"]
    PreconditionFailed = 100412,
    #[doc = "Payload is too large"]
    PayloadTooLarge = 100413,
    #[doc = "URI is too long"]
    UriTooLong = 100414,
    #[doc = "Media type is unsupported"]
    UnsupportedMediaType = 100415,
    #[doc = "Requested range cannot be satisfied"]
    RangeNotSatisfiable = 100416,
    #[doc = "Expectation failed"]
    ExpectationFailed = 100417,
    #[doc = "I'm a teapot"]
    ImATeapot = 100418,
    #[doc = "Request was misdirected"]
    MisdirectedRequest = 100421,
    #[doc = "Entity could not be processed"]
    UnprocessableEntity = 100422,
    #[doc = "Resource is locked"]
    Locked = 100423,
    #[doc = "Dependency failed"]
    FailedDependency = 100424,
    #[doc = "Request must be upgraded"]
    UpgradeRequired = 100426,
    #[doc = "Precondition is required"]
    PreconditionRequired = 100428,
    #[doc = "Too many requests"]
    TooManyRequests = 100429,
    #[doc = "Request header fields are too large"]
    RequestHeaderFieldsTooLarge = 100431,
    #[doc = "Unavailable for legal reasons"]
    UnavailableForLegalReasons = 100451,
    #[doc = "Internal server error"]
    InternalError = 100500,
    #[doc = "Endpoint is not implemented"]
    NotImplemented = 100501,
    #[doc = "Bad gateway"]
    BadGateway = 100502,
    #[doc = "Service is unavailable"]
    ServiceUnavailable = 100503,
    #[doc = "Gateway timed out"]
    GatewayTimeout = 100504,
    #[doc = "HTTP version is not supported"]
    HttpVersionNotSupported = 100505,
    #[doc = "Content negotiation variant problem"]
    VariantAlsoNegotiates = 100506,
    #[doc = "Insufficient storage"]
    InsufficientStorage = 100507,
    #[doc = "Loop was detected"]
    LoopDetected = 100508,
    #[doc = "Request must be extended"]
    NotExtended = 100510,
    #[doc = "Network authentication is required"]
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
    const SCHEMA: &'static str = "{\n  \"name\": \"StartTranscription\",\n  \"code\": 10001,\n  \"parameters\": [\n    {\n      \"name\": \"owner_token\",\n      \"ty\": \"String\"\n    },\n    {\n      \"name\": \"cloudflare_token\",\n      \"ty\": \"String\"\n    }\n  ],\n  \"returns\": [\n    {\n      \"name\": \"started\",\n      \"ty\": \"Boolean\"\n    }\n  ],\n  \"stream_response\": {\n    \"StructTable\": {\n      \"struct_ref\": \"TranscriptEvent\"\n    }\n  },\n  \"description\": \"Authenticate with the owner access token and Cloudflare token, open an upstream live transcription session, and stream TranscriptEvent frames as speech is recognized.\",\n  \"json_schema\": null,\n  \"roles\": [\n    \"UserRole::Public\"\n  ],\n  \"errors\": []\n}";
}
impl WsResponse for StartTranscriptionResponse {
    type Request = StartTranscriptionRequest;
}

impl WsRequest for SendAudioRequest {
    type Response = SendAudioResponse;
    const METHOD_ID: u32 = 10002;
    const ROLES: &[u32] = &[0];
    const SCHEMA: &'static str = "{\n  \"name\": \"SendAudio\",\n  \"code\": 10002,\n  \"parameters\": [\n    {\n      \"name\": \"pcm\",\n      \"ty\": \"Bytea\"\n    }\n  ],\n  \"returns\": [\n    {\n      \"name\": \"accepted\",\n      \"ty\": \"Boolean\"\n    }\n  ],\n  \"stream_response\": null,\n  \"description\": \"Send a chunk of 16 kHz mono signed 16-bit little-endian PCM audio bytes to the active transcription session.\",\n  \"json_schema\": null,\n  \"roles\": [\n    \"UserRole::Public\"\n  ],\n  \"errors\": []\n}";
}
impl WsResponse for SendAudioResponse {
    type Request = SendAudioRequest;
}

impl WsRequest for StopTranscriptionRequest {
    type Response = StopTranscriptionResponse;
    const METHOD_ID: u32 = 10003;
    const ROLES: &[u32] = &[0];
    const SCHEMA: &'static str = "{\n  \"name\": \"StopTranscription\",\n  \"code\": 10003,\n  \"parameters\": [],\n  \"returns\": [\n    {\n      \"name\": \"stopped\",\n      \"ty\": \"Boolean\"\n    }\n  ],\n  \"stream_response\": null,\n  \"description\": \"Stop the active transcription session and close the upstream transcription stream.\",\n  \"json_schema\": null,\n  \"roles\": [\n    \"UserRole::Public\"\n  ],\n  \"errors\": []\n}";
}
impl WsResponse for StopTranscriptionResponse {
    type Request = StopTranscriptionRequest;
}
