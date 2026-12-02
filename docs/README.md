
# API Reference

## Structs/Datamodels

```rust
struct TranscriptEvent{ text: String, isFinal: bool }

```
---

## Enums

```rust
enum UserRole { Public }


enum ErrorCode { BadRequest, Unauthorized, PaymentRequired, Forbidden, NotFound, MethodNotAllowed, NotAcceptable, ProxyAuthenticationRequired, RequestTimeout, Conflict, Gone, LengthRequired, PreconditionFailed, PayloadTooLarge, UriTooLong, UnsupportedMediaType, RangeNotSatisfiable, ExpectationFailed, ImATeapot, MisdirectedRequest, UnprocessableEntity, Locked, FailedDependency, UpgradeRequired, PreconditionRequired, TooManyRequests, RequestHeaderFieldsTooLarge, UnavailableForLegalReasons, InternalError, NotImplemented, BadGateway, ServiceUnavailable, GatewayTimeout, HttpVersionNotSupported, VariantAlsoNegotiates, InsufficientStorage, LoopDetected, NotExtended, NetworkAuthenticationRequired }

```
---

        

## transcriptionApi Server
ID: 1
### Endpoints
|Code|Name|Parameters|Response|Description|FE Facing|Errors|
|-----------|-----------|----------|--------|-----------|-----------|-----------|
|10001|StartTranscription|`ownerToken: String`, `cloudflareToken: String`|`started: bool`|Authenticate with the owner access token and Cloudflare token, open an upstream live transcription session, and stream TranscriptEvent frames as speech is recognized.|true||
|10002|SendAudio|`pcm: Vec<u8>`|`accepted: bool`|Send a chunk of 16 kHz mono signed 16-bit little-endian PCM audio bytes to the active transcription session.|true||
|10003|StopTranscription||`stopped: bool`|Stop the active transcription session and close the upstream transcription stream.|true||
