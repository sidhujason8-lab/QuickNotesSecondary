# QuickNotesSecondary

The QuickNotes voice service: a stateless Rust/Axum WebSocket server on Fly.io. It accepts a transcription session from the QuickNotes browser app ([QuickNotesProtoType](https://github.com/sidhujason8-lab/QuickNotesProtoType)), opens a Cloudflare AI Gateway real-time WebSocket to Deepgram Nova-3, and relays 16 kHz mono PCM audio and interim/final transcripts. It has no notes database and no note endpoints; notes stay in the browser.

## Local development

```bash
cargo fmt --check
cargo test
cargo build --release
```

The service listens on port 8080 by default and exposes `/healthz`. `Cargo.lock` is not committed.

## Voice service configuration

The backend requires an owner access token before it will accept a transcription session. Generate a random value of at least 32 characters locally and configure it as the Fly secret `QUICKNOTES_OWNER_TOKEN`. Do not commit it or put it in a frontend build variable. Enter the same value in the app's Voice settings. The browser stores it in `sessionStorage` for the tab session and sends it in the first WebSocket control frame over TLS.

The backend also requires the Cloudflare AI Gateway account ID and gateway name, or a custom secure WebSocket URL. The owner's Cloudflare API token is entered separately in Voice settings and is forwarded to Cloudflare only in the server-side authorization header.

Example local environment names are listed in `.env.example`. The example file contains placeholders only.

### Required backend environment

- `QUICKNOTES_OWNER_TOKEN`: owner-only bearer token; configure as a Fly secret.
- `CLOUDFLARE_ACCOUNT_ID`: Cloudflare account ID.
- `CLOUDFLARE_AI_GATEWAY_NAME`: AI Gateway name.
- `CLOUDFLARE_WEBSOCKET_URL`: optional custom `wss://` endpoint; if set, it overrides the generated URL.

The API limits concurrent sessions, connection attempts per original client IP (using Fly Proxy's `Fly-Client-IP` header), control-message size, audio-frame size, and session duration. The upstream AI Gateway connection explicitly disables payload collection so audio and transcript content are not stored in AI Gateway request logs. These controls reduce abuse but do not replace a full identity provider or a broader public-user authentication design. Treat the owner token as a secret; rotate it if exposed.

## Fly.io deployment

The API uses `Dockerfile` and `fly.toml`. Configure `QUICKNOTES_OWNER_TOKEN` as a Fly secret before the first deploy; the deployment helper does not create or print secrets. The HTTP service listens on port 8080 and exposes `/healthz`.

Inspect the deployment plan without changing Fly resources:

```bash
bun run deploy:api -- --dry-run
```

Before a real deployment, the owner must authorize Fly CLI, create/configure the app, set the required secrets, and explicitly approve deployment. Do not deploy the transcription endpoint publicly without owner access control configured.
