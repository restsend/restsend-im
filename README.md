# RestSend IM

**RestSend IM** is a complete, self-hostable instant messaging platform written in Rust: a production backend with REST/WebSocket APIs, an admin console, an OpenAPI surface, a native desktop client, and Rust/WASM SDKs.

![RestSend Desktop — dark, English](desktop/screenshots/dark.png)

## Product Highlights

### Messaging & collaboration
- Realtime one-to-one and group messaging over WebSocket, with multi-device sync, offline history, read state, typing indicators and message recall.
- Rich content: text, Markdown preview (tables, task lists, code copy, links), images with zoomable lightbox, files, voice notes, quote replies, reactions, mentions, group announcements and pinned conversations.
- Safe URL preview cards fetched by the server with SSRF protection, plus automatic linkification of plain-text URLs.
- Social features: contacts, user search, profiles, avatars, block/star relations, group management, join requests, owner privacy controls and guest access.
- Customer-support tooling: helpdesk APIs, live-chat sessions, canned responses and labels.
- **Bots & agents**: tokenised group webhooks, text/Markdown/interactive cards, approval & automation actions with browser links, confirmation dialogs, user-authenticated action handling and agent callbacks.
- **SSO & deep links**: standard OAuth 2.0 Authorization Code + PKCE login, and an OS-registered `restsend-im://` URL handler for chat targeting, sending text, compose, search, settings and OAuth callbacks.

### Native Desktop Client
- CPUI-native workspace inspired by Chatwoot: account rail, filter/tag sidebar, collapsible/resizable conversation list, chat view and context panel.
- Multi-account sessions stay connected in parallel; zh-CN/en-US UI with light and dark themes.
- Complete chat actions: search, tags, remarks, pin/mute, multi-select/forwarding, drag-and-drop uploads, clipboard image paste, in-app file/voice previews and reconnect controls.
- Files & notifications: configurable save directory with collision-safe export, built-in/custom WAV notification sounds with preview, unread tray badge and mute-aware behavior.
- Enterprise-ready: OEM bootstrap branding/icon/default endpoint, verified software update checks/downloads, durable diagnostic telemetry and configurable chat background.

### Backend & operations
- **Cross-platform GUI Launcher** (macOS / Linux / Windows): one-click deployment wizard, server build/start/stop/restart, config editor, status monitoring, admin account management, admin URL launcher, backups/restore, DB migrations and log tailing.
- REST API, WebSocket realtime gateway, OpenAPI integration, webhook delivery and an admin console with first-admin bootstrap.
- SQLite and MySQL via SeaORM, configurable memory or database-backed presence, metrics, rate limiting and outbound SSRF protection.
- Security hardening: bounded WebSocket frames/queues, message/upload limits, attachment access checks, sanitized filenames, token TTL cleanup, secure cookie/proxy options and optional JWT bearer support for external OAuth/OIDC assertions.
- Runtime-configurable bot registration (`BOT_WEBHOOKS`), durable chat-log storage, bot action callbacks and target group fan-out.
- Built-in telemetry collector (`/api/telemetry/report`) with DB storage and admin filtering by version, event, environment, app and keyword.
- Rust client core and WebAssembly bindings share the same protocol and models.

## Documentation & Guides

- [User & Administrator Manual](docs/manual.md) — launcher, sign-in/SSO, chats, files, sounds, bots, URL links, OEM, updates, telemetry, security, troubleshooting
- [Development Guide](docs/development.md) — architecture, local setup, environment variables, extension points, testing and release process
- [Examples Guide](docs/examples.md) — backend/desktop quick start, OAuth/OEM bootstrap, deep links, bot payloads/callbacks, update metadata
- [Bot & Agent Webhook Framework](docs/bot-framework.md) — schemas, actions, callbacks and security
- [SSO (OAuth 2.0) & URL Handler](docs/sso-and-url-handler.md) — bootstrap config, PKCE flow, `restsend-im://` actions
- [Screenshots](docs/screenshots.md) — dark/light workspace, SSO welcome, bot card, settings, deep link
- [Examples directory](examples/README.md) — runnable scripts, bootstrap JSON, payloads and callback receiver
- [Desktop feature reference & limitations](desktop/README.md)

## Repository Layout

- `crates/restsend-backend` — backend service, WebSocket gateway, admin, OpenAPI and bot/agent webhooks
- `crates/restsend-desktop` — native CPUI desktop client
- `crates/restsend-launcher` — cross-platform CPUI server GUI launcher/operations console
- `crates/restsend` — Rust client core
- `crates/restsend-wasm` — WebAssembly bindings
- `crates/restsend-macros` — internal macros
- `docs/` — manual, development guide, examples, SSO/URL handler, bot framework, screenshots
- `examples/` — bootstrap JSON, env sample, URL-handler script and bot examples

## Quick Start

Run the demo server with Docker:

```bash
docker run -p 8080:8080 -e RS_DEMO=true ghcr.io/restsend/restsend-im:latest
```

Or build and run from source:

```bash
cp examples/backend.env.example .env
cargo build -p restsend-backend --release
cargo run -p restsend-backend --release
```

Run the native desktop client:

```bash
cargo run -p restsend-desktop
# or without a server: built-in demo workspace
RESTDESK_DEMO=1 cargo run -p restsend-desktop
```

- Health check: `GET /api/health`
- Admin console: `/admin` (first visit bootstraps the first superuser)
- Override listen address: `cargo run -p restsend-backend --release -- --addr 127.0.0.1:18080`

## Windows Quick Deployment (GUI Launcher)

Windows users can deploy RestSend Server without installing build tools:

1. Download from the [latest Release](https://github.com/restsend/restsend-im/releases/latest):
   - `restsend-launcher-windows-x64-gnu.exe`
   - `restsend-server-windows-x64.zip`
2. Extract `restsend-server-windows-x64.zip` to a folder such as `C:\RestSend\server` (keep `static/` and `js/` next to `restsend-backend.exe`).
3. Run `restsend-launcher-windows-x64-gnu.exe` and open **Deploy Wizard**:
   - **Server binary**: `C:\RestSend\server\restsend-backend.exe`
   - **Working directory**: `C:\RestSend\server`
   - **Data directory**: default `%APPDATA%\restsend-launcher\server` (or any writable folder)
   - Choose port (default `8080`), database URL (default SQLite), admin user/display/password.
4. Click **Run one-click deployment**. The launcher starts the server, waits for `/api/health`, creates the first superuser, and shows **Deployment completed**.
5. Click **Open Admin URL** and sign in at `http://127.0.0.1:<port>/admin` with the administrator credentials you entered.

![RestSend Launcher — deploy wizard](desktop/screenshots/launcher-wizard.png)

The Launcher also supports start/stop/restart, environment configuration (`Server Config`),
status monitoring, admin password/account management, backups/restore, database
migrations and log tailing. Both Windows executables are built with the GNU static
toolchain and import only standard Windows system DLLs (no MinGW runtime or VC++
Redistributable required). See the [User & Administrator Manual](docs/manual.md) for details.

## Configuration & Security

| Variable | Purpose |
| --- | --- |
| `OPENAPI_TOKEN` | Protects `/open`; human docs are at `/open/api/docs` and JSON docs at `/open/api/docs.json` |
| `OPENAPI_PREFIX` / `API_PREFIX` | Route prefixes (defaults `/open` and `/api`); docs paths follow them |
| `BOOTSTRAP_TOKEN` | Requires `X-Bootstrap-Token` for `/admin/api/bootstrap` |
| `JWT_SECRET` / `JWT_USERID_FIELD` | Accept external HS256 JWTs mapped to enabled local users (OAuth/SSO assertions) |
| `OUTBOUND_ALLOWED_HOSTS` | Comma-separated allowlist for avatar/webhook hosts resolving private IPs |
| `OUTBOUND_ALLOW_PRIVATE=true` | Disable private-address blocking for trusted deployments |
| `CORS_ALLOWED_ORIGINS` | Browser origins allowed to call APIs; empty disables cross-origin access |
| `COOKIE_SECURE=true` | Mark auth cookies `Secure` behind HTTPS |
| `TRUST_PROXY_HEADERS=true` | Trust `X-Forwarded-For`/`X-Real-IP` behind a trusted proxy |
| `AUTH_TOKEN_TTL_DAYS` | Absolute auth-token lifetime (default 30 days, pruned hourly) |
| `PRESENCE_BACKEND` | `memory` for single node or `db` for shared multi-node presence |
| `MAX_UPLOAD_BYTES` | Upload size cap; message text is capped at 64 KiB |
| `WS_CLIENT_QUEUE_SIZE` | Per-client WebSocket queue bound (frames 256 KiB / messages 2 MiB) |
| `BOT_WEBHOOKS` / `WEBHOOKS` | Runtime bot registrations and outbound webhook targets |
| `LINK_PREVIEW_ENABLED=true` | Enable server-side URL summary fetching for chat link cards (uses outbound SSRF rules) |

Query-string bearer tokens are accepted only on `/api/connect` for browser WebSocket upgrades; all other APIs require `Authorization` or the auth cookie.

Outbound avatar/webhook calls allow public `http(s)` targets only by default; loopback, private, link-local, metadata, multicast and IPv4-mapped/private ranges are rejected after DNS resolution, with redirects and environment proxies disabled.

## License

- MIT — see [`LICENSE`](./LICENSE)
- Commercial license required for production deployments serving more than 1,000 users
- Contact: `kui@fourz.cn`
