# RestSend IM

> This repository was formerly named `restsend-rs`.

RestSend IM is the official Rust implementation of RestSend: a full-featured instant messaging project with backend services, an admin console, a Rust client core, and WASM bindings.

![Admin Console](./rs_admin.png)

## Desktop Client Preview

A native CPUI desktop client lives in [`crates/restsend-desktop`](./crates/restsend-desktop) with its design concept in [`desktop/ui-concept.html`](./desktop/ui-concept.html), development plan in [`desktop/plan.md`](./desktop/plan.md), and run notes in [`desktop/README.md`](./desktop/README.md).

![RestSend Desktop — light](desktop/screenshots/light.png)

![RestSend Desktop — dark, English](desktop/screenshots/dark.png)

The desktop uses a Chatwoot-inspired three-column workspace: an account rail
and filter/tag sidebar (with per-tag unread counts and account switching), a
conversation list with tag badges, remarks and member counts, and the chat view
with a context/topic panel. See the full feature list and limitations in
[`desktop/README.md`](./desktop/README.md).

Features include simultaneous multi-account sessions, zh-CN/en-US, light/dark themes, quote replies, recall, reactions, typing indicators, image/file/voice messages, upload-then-send-URL attachments, drag-and-drop and clipboard image paste, message multi-select/forwarding, local + cached full-text search, custom tags with grouping and unread-aware filtering, direct/group/agent filters, collapsible/resizable conversation list, popup row action menus, unified delete confirmation dialog, searchable participant picker, conversation clear/delete actions, group announcements, member search and profiles, owner privacy settings and join-request approval, configurable chat background, configurable file save directory, notification sound settings with built-in/custom WAV and preview, reconnect banner/manual reconnect, tabbed settings, account display name/avatar/ID settings, OEM bootstrap branding/default endpoint/icon, verified software update checks/downloads, durable diagnostic telemetry, a tray icon with unread badge, and a CPUI foundation for work cards and Agent approvals. See [`desktop/README.md`](./desktop/README.md) for details and current limitations.

## Crates

- `crates/restsend-backend`: backend service with API, WebSocket, OpenAPI, and Admin
- `crates/restsend`: Rust client core
- `crates/restsend-wasm`: WebAssembly bindings
- `crates/restsend-macros`: internal macros

## Quick Start

```bash
docker run -p 8080:8080 -e RS_DEMO=true ghcr.io/restsend/restsend-im:latest
```

The legacy image name `ghcr.io/restsend/restsend` is still published as an alias during the rename transition.

## Run Backend

Build:

```bash
cargo build -p restsend-backend --release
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

Start:

```bash
cargo run -p restsend-backend --release
```

Override listen address by CLI:

```bash
cargo run -p restsend-backend --release -- --addr 127.0.0.1:18080
```

Health check:

```text
GET /api/health
```
![Chat](./rs_chat.png)

## Admin

- Admin page: `/admin`
- First visit can bootstrap the first superuser
- After bootstrap, login with the superuser account

## Notes

- `.env` is loaded via `dotenvy`
- Default database is SQLite
- `RS_PRESENCE_BACKEND=memory` for single node
- `RS_PRESENCE_BACKEND=db` for shared presence across nodes

## Security hardening

- `OPENAPI_TOKEN`: protects `/open`; when empty, a startup warning is logged and `/open` is unauthenticated
- `BOOTSTRAP_TOKEN`: when set, `/admin/api/bootstrap` requires the `X-Bootstrap-Token` header
- `OUTBOUND_ALLOWED_HOSTS`: comma separated allowlist for outbound avatar/webhook hosts that resolve to private addresses
- `OUTBOUND_ALLOW_PRIVATE=true`: disables private-address blocking for all outbound requests (trusted deployments only)
- `CORS_ALLOWED_ORIGINS`: comma separated browser origins; empty disables cross-origin APIs
- `COOKIE_SECURE=true`: marks auth cookies `Secure` (enable behind HTTPS)
- `TRUST_PROXY_HEADERS=true`: trust `X-Forwarded-For`/`X-Real-IP` (only behind a trusted reverse proxy)
- `AUTH_TOKEN_TTL_DAYS`: absolute auth-token lifetime (default 30 days); expired tokens are pruned hourly
- Query-string bearer tokens (`?token=`) are accepted only on `/api/connect` for browser WebSocket upgrades; all other APIs require the `Authorization` header or auth cookie
- WebSocket frames/messages are capped (256 KiB frame / 2 MiB message) and per-client queues are bounded by default (`WS_CLIENT_QUEUE_SIZE=256`)
- Chat message text is capped at 64 KiB; uploads are bounded by `MAX_UPLOAD_BYTES`; attachment filenames are sanitized and private/topic-linked attachments enforce access checks

Outbound avatar and webhook requests only allow public `http(s)` targets by default. Loopback, private, link-local, metadata, multicast and IPv4-mapped/private ranges are rejected after DNS resolution; redirects and environment proxies are disabled for those clients.

## Features

- REST API and WebSocket realtime messaging
- Admin console
- OpenAPI integration
- Webhook support
- SQLite / MySQL via SeaORM
- Rust and WASM client support

## License

- MIT, see `LICENSE`
- Commercial license required for production deployments serving more than 1000 users

Contact: `kui@fourz.cn`
