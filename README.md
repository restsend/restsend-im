# RestSend IM

> Formerly named `restsend-rs`.

**RestSend IM** is a complete, self-hostable instant messaging platform written in Rust: a production backend with REST/WebSocket APIs, an admin console, an OpenAPI surface, a native desktop client, and Rust/WASM SDKs.

![Admin Console](./rs_admin.png)

## Product Highlights

### Messaging & collaboration
- Realtime one-to-one and group messaging over WebSocket, with multi-device sync, offline history, read state, typing indicators and message recall.
- Rich content: text, images, files, voice notes, quote replies, reactions, mentions, group announcements and pinned conversations.
- Social features: contacts, user search, profiles, avatars, block/star relations, group management, join requests, owner privacy controls and guest access.
- Customer-support tooling: helpdesk APIs, live-chat sessions, canned responses and labels.
- **Bots & agents**: tokenised group webhooks, text/Markdown/interactive cards, approval & automation actions with browser links, user-authenticated action handling and agent callbacks — see [`docs/bot-framework.md`](./docs/bot-framework.md) and [`examples/bots`](./examples/bots).

### Native Desktop Client
- CPUI-native workspace inspired by Chatwoot: account rail, filter/tag sidebar, collapsible/resizable conversation list, chat view and context panel.
- Multi-account sessions stay connected in parallel; zh-CN/en-US UI with light and dark themes.
- Complete chat actions: search, tags, remarks, pin/mute, multi-select/forwarding, drag-and-drop uploads, clipboard image paste, in-app file/voice previews and reconnect controls.
- Files & notifications: configurable save directory with collision-safe export, built-in/custom WAV notification sounds with preview, unread tray badge and mute-aware behavior.
- Enterprise-ready: OEM bootstrap branding/icon/default endpoint, verified software update checks/downloads, durable diagnostic telemetry and configurable chat background.
- **SSO & deep links**: standard OAuth 2.0 Authorization Code + PKCE login, plus an OS-registered `restsend-im://` URL handler for chat targeting, sending text, compose, search and settings — see [`docs/sso-and-url-handler.md`](./docs/sso-and-url-handler.md).
- See [`crates/restsend-desktop`](./crates/restsend-desktop) and [`desktop/README.md`](./desktop/README.md) for the full desktop feature list and limitations.

![RestSend Desktop — light](desktop/screenshots/light.png)

![RestSend Desktop — dark, English](desktop/screenshots/dark.png)

### Backend & operations
- REST API, WebSocket realtime gateway, OpenAPI integration, webhook delivery and an admin console with first-admin bootstrap.
- SQLite and MySQL via SeaORM, configurable memory or database-backed presence, metrics, rate limiting and outbound SSRF protection.
- Security hardening: bounded WebSocket frames/queues, message/upload limits, attachment access checks, sanitized filenames, token TTL cleanup, secure cookie/proxy options and optional JWT bearer support.
- Rust client core and WebAssembly bindings share the same protocol and models.
- Runtime-configurable bot registration (`BOT_WEBHOOKS` / `BOT_WEBHOOKS` env) with durable chat-log storage and callback delivery.

## Repository Layout

- `crates/restsend-backend` — backend service, WebSocket gateway, admin and OpenAPI
- `crates/restsend-desktop` — native CPUI desktop client
- `crates/restsend` — Rust client core
- `crates/restsend-wasm` — WebAssembly bindings
- `crates/restsend-macros` — internal macros

## Quick Start

Run the demo server with Docker:

```bash
docker run -p 8080:8080 -e RS_DEMO=true ghcr.io/restsend/restsend-im:latest
```

The legacy image `ghcr.io/restsend/restsend` remains available as an alias.

Or build and run from source:

```bash
cargo build -p restsend-backend --release
cargo run -p restsend-backend --release
```

Minimal `.env`:

```env
ADDR=0.0.0.0:8080
DATABASE_URL=sqlite://restsend-server.db?mode=rwc
OPENAPI_PREFIX=/open
API_PREFIX=/api
LOG_FILE=logs/restsend-backend.log
RUN_MIGRATIONS=true
```

- Health check: `GET /api/health`
- Admin console: `/admin` (first visit bootstraps the first superuser)
- Override listen address: `cargo run -p restsend-backend --release -- --addr 127.0.0.1:18080`
- Desktop client: `cargo run -p restsend-desktop` (use `RESTDESK_DEMO=1` for the demo workspace)

## Configuration & Security

| Variable | Purpose |
| --- | --- |
| `OPENAPI_TOKEN` | Protects `/open`; unauthenticated when empty (startup warning) |
| `BOOTSTRAP_TOKEN` | Requires `X-Bootstrap-Token` for `/admin/api/bootstrap` |
| `OUTBOUND_ALLOWED_HOSTS` | Comma-separated allowlist for avatar/webhook hosts resolving private IPs |
| `OUTBOUND_ALLOW_PRIVATE=true` | Disable private-address blocking for trusted deployments |
| `CORS_ALLOWED_ORIGINS` | Browser origins allowed to call APIs; empty disables cross-origin access |
| `COOKIE_SECURE=true` | Mark auth cookies `Secure` behind HTTPS |
| `TRUST_PROXY_HEADERS=true` | Trust `X-Forwarded-For`/`X-Real-IP` behind a trusted proxy |
| `AUTH_TOKEN_TTL_DAYS` | Absolute auth-token lifetime (default 30 days, pruned hourly) |
| `JWT_SECRET` / `JWT_USERID_FIELD` | Accept externally issued HS256 JWTs mapped to enabled local users |
| `PRESENCE_BACKEND` | `memory` for single node or `db` for shared multi-node presence |
| `MAX_UPLOAD_BYTES` | Upload size cap; message text is capped at 64 KiB |
| `WS_CLIENT_QUEUE_SIZE` | Per-client WebSocket queue bound (frames 256 KiB / messages 2 MiB) |

Query-string bearer tokens are accepted only on `/api/connect` for browser WebSocket upgrades; all other APIs require `Authorization` or the auth cookie.

Outbound avatar/webhook calls allow public `http(s)` targets only by default; loopback, private, link-local, metadata, multicast and IPv4-mapped/private ranges are rejected after DNS resolution, with redirects and environment proxies disabled.

## License

- MIT — see [`LICENSE`](./LICENSE)
- Commercial license required for production deployments serving more than 1,000 users
- Contact: `kui@fourz.cn`
