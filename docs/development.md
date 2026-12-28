# RestSend IM Development Guide

This guide covers the repository architecture, local development workflow, feature
extension points, testing, and release process for RestSend IM and RestSend Desktop.

## 1. Architecture

```text
┌──────────────────────┐       REST + WebSocket        ┌────────────────────────┐
│ RestSend Desktop     │◀─────────────────────────────▶│ restsend-backend       │
│ (CPUI native client) │                               │ Axum + SeaORM          │
└──────────┬───────────┘                               └───────┬──────────┬─────┘
           │ SDK client core (Rust / WASM)                     │          │
           └───────────────────────────────────────────────────┘          │
                                                               ┌──────────▼─────────┐
                                                               │ SQLite / MySQL     │
                                                               └────────────────────┘
External systems ── webhook POST ──▶ /api/bot/webhook/{token} ──▶ chat logs + WS fan-out
Bots / agents    ◀── action callback ── /api/bot/action ──▶ callbackUrl
RestSend Desktop ── gzip POST /api/telemetry/report ──▶ telemetry_reports table ──▶ /admin Telemetry
SSO IdP          ◀── OAuth 2.0 + PKCE browser flow ──▶ restsend-im://oauth/callback
```

### Crates

| Crate | Role |
| --- | --- |
| `crates/restsend-backend` | Axum HTTP/WebSocket backend, admin console, OpenAPI surface, helpdesk, bots, webhooks |
| `crates/restsend` | Rust client core/SDK: auth, HTTP services, WebSocket, stores, models |
| `crates/restsend-desktop` | Native CPUI desktop client: UI, local persistence, OAuth/OEM bootstrap, updates, telemetry, URL handler |
| `crates/restsend-launcher` | Native CPUI server GUI launcher/operations console for macOS, Linux and Windows |
| `crates/restsend-wasm` | WebAssembly bindings over the SDK |
| `crates/restsend-macros` | Internal macros (`export_wasm_or_ffi`) |

### Backend modules

- `src/api/*`: HTTP handlers (`auth`, `chat`, `topic`, `user`, `attachment`, `avatar`,
  `openapi`, `admin`, `helpdesk`, `bot`, `routes_ws`). Public routes live in
  `api_public`; authenticated routes use `user_auth`; admin routes use `admin_auth`.
- `src/services/*`: business logic (`auth`, `user`, `topic`, `conversation`, `chat`,
  `relation`, `config`).
- `src/infra/*`: operational infrastructure: database/migrations, event bus,
  WebSocket hub, presence, task pools, webhook delivery, JWT (HS256), metrics,
  rate limiting, SSRF netguard, SIP relay.
- `src/entity/*`: SeaORM entities (including `telemetry_report`). Schema migrations
  are in `src/infra/db.rs` (`TelemetrySchema` creates `telemetry_reports` plus
  version/event/ts indexes).
- `src/app/mod.rs`: router assembly, startup workers (stats, webhooks, cleanup) and
  outbound webhook dispatch.
- `src/api/link_preview/`: SSRF-safe URL metadata fetch/parse/cache (`POST /api/link/preview`).
- `src/api/telemetry.rs`: built-in telemetry collector (gzip/plain JSON/text,
  header/query metadata fallback, storage in `telemetry_reports`) and admin
  list/version-summary/clear APIs.
- `static/` and `js/`: admin/chat/livechat web assets packaged in server releases.

### Launcher modules

- `src/app.rs`: CPUI dashboard, config editor, deploy wizard state machine,
  backup/migration UI, admin panel, logs and process controls.
- `src/config.rs`: `launcher.json` persistence, server env generation, SQLite URL
  parsing and server binary/working-dir discovery.
- `src/ops.rs`: cargo build, server spawn/stop/migrate, log tail, backups/restore
  with SHA-256 manifest, health/perf/telemetry probes and admin HTTP operations.
- `src/platform.rs`, `src/theme.rs`: cross-platform paths, window hiding, external
  URL opening and compact palette/theme.

Run and test:

```bash
cargo run -p restsend-launcher
cargo test -p restsend-launcher
```

Launcher state lives in `<config-dir>/restsend-launcher/launcher.json`
(override with `RESTSEND_LAUNCHER_CONFIG` or `RESTSEND_LAUNCHER_CONFIG_DIR`);
server data defaults under `<data>/restsend-launcher/server`. The one-click wizard
saves config, builds when requested, starts the server, waits for health, then
bootstraps/signs in an administrator. Backups contain `launcher.json`, SQLite DB
(if configured), optional uploads and a SHA-256 manifest; restore keeps a
pre-restore DB copy.

### Desktop modules

- `src/app/mod.rs`: app state types, lifecycle and CPUI `App` implementation.
- `src/app/events.rs`, `src/app/actions.rs`: backend events and user-action dispatch.
- `src/app/rail.rs`, `sidebar.rs`, `chat_list.rs`, `chat.rs`, `timeline.rs`,
  `context.rs`: split CPUI layout/regions.
- `src/app/modal_*.rs`: settings, login, contact, group, join, forward and confirm modals.
- `src/app/util.rs`, `widgets.rs`, `preview_host.rs`: shared helpers, reusable widgets
  and preview integration.
- `src/preview/markdown/`: `pulldown-cmark` parser + cached CPUI renderer.
- `src/preview/image/`: image lightbox state, zoom/pan and overlay controls.
- `src/preview/link/`: URL extraction/linkification, link card and preview state.
- `src/backend.rs`: Tokio bridge between UI commands/events and SDK clients; converts
  server logs/content into UI models; hosts OAuth exchange, bot actions and link previews.
- `src/model.rs`: pure domain state/transitions and demo fixture data.
- `src/platform.rs`: data/config dirs, `session.json` persistence, download export.
- `src/bootstrap.rs` + `build.rs`: OEM/SSO/URL-handler bootstrap loading and build
  metadata/embedded profile.
- `src/oauth.rs`: OAuth 2.0 authorization-code + PKCE flow and token exchange.
- `src/urlhandler.rs`: `restsend-im://` parsing, argv extraction, OS registration.
- `src/update.rs`, `src/telemetry.rs`, `src/audio.rs`: updates, durable telemetry
  outbox, WAV/new notification sound.
- `src/theme.rs`, `src/i18n.rs`: light/dark palettes and zh-CN/en-US catalogue.

## 2. Prerequisites

- Rust stable toolchain (`rustup` recommended) with Cargo.
- Linux: X11/Wayland + OpenGL build/runtime libraries, ALSA/PulseAudio for audio,
  `pkg-config`/OpenSSL headers for native TLS. For headless UI testing: `Xvfb`,
  `xdotool`, ImageMagick `import`/`convert`.
- Docker (optional) for running the server.
- `gh` CLI (optional) for release management.
- No Node.js toolchain is required to build the Rust backend or desktop client.

## 3. Backend development

```bash
# run from source
cargo run -p restsend-backend --release

# override bind address
cargo run -p restsend-backend --release -- --addr 127.0.0.1:18080

# tests
cargo test -p restsend-backend
```

Copy [`examples/backend.env.example`](../examples/backend.env.example) to `.env` and
adjust. `.env` is loaded through `dotenvy`. Important variables:

| Variable | Description |
| --- | --- |
| `ADDR` | Listen address, default `0.0.0.0:8080` |
| `DATABASE_URL` | SeaORM database URL (`sqlite://...`, MySQL supported) |
| `OPENAPI_PREFIX` / `API_PREFIX` | Route prefixes (`/open`, `/api`) |
| `LOG_FILE` | Log file path |
| `RUN_MIGRATIONS` / `MIGRATE_ONLY` | Migration behavior |
| `OPENAPI_TOKEN` | Bearer token for `/open` super routes; unset warns and leaves routes open to unauthenticated callers unless the handler itself requires staff/super permission |
| `SUPER_TOKENS` | Comma-separated extra bearer tokens treated as OpenAPI super tokens |
| `ENDPOINT` | Public endpoint advertised for this node; defaults to `ADDR`; used for cross-node presence/push |
| `OPENAPI_SCHEMA` | Scheme (`http` or `https`) used when building cross-node push URLs |
| `BOOTSTRAP_TOKEN` | Required `X-Bootstrap-Token` for first-admin bootstrap |
| `JWT_SECRET` / `JWT_USERID_FIELD` | Accept external HS256 JWT bearer tokens (used by OAuth SSO assertions) |
| `AUTH_TOKEN_TTL_DAYS` | Native token lifetime (default 30) |
| `PRESENCE_BACKEND` / `NODE_ID` | `memory` or `db` presence |
| `WS_PER_USER_LIMIT`, `WS_CLIENT_QUEUE_SIZE`, `WS_TYPING_INTERVAL_MS` | WebSocket controls |
| `MAX_UPLOAD_BYTES` | Upload cap |
| `CORS_ALLOWED_ORIGINS`, `COOKIE_SECURE`, `TRUST_PROXY_HEADERS` | Browser/proxy security |
| `OUTBOUND_ALLOWED_HOSTS`, `OUTBOUND_ALLOW_PRIVATE` | SSRF policy for outbound webhooks/avatars |
| `WEBHOOKS` / DB runtime config `WEBHOOKS` | Global outbound webhook targets (one URL per line) |
| `BOT_WEBHOOKS` / DB runtime config `BOT_WEBHOOKS` | Group bot registrations JSON |
| `METRICS_PREFIX` / `PROMETHEUS_PREFIX` | Metrics endpoint (`/metrics`) |
| `WEBHOOK_TIMEOUT_SECS` / `WEBHOOK_RETRIES` / `WEBHOOK_TARGETS` | Outbound webhook timeout, retry count, and extra targets |
| `EVENT_BUS_SIZE` | In-process backend event ring size |
| `MESSAGE_WORKERS` / `MESSAGE_QUEUE_SIZE` | Message event worker count and queue bound |
| `PUSH_WORKERS` / `PUSH_QUEUE_SIZE` | Push worker count and queue bound |
| `WEBHOOK_WORKERS` / `WEBHOOK_QUEUE_SIZE` | Outbound webhook worker count and queue bound |
| `PRESENCE_TTL_SECS` / `PRESENCE_HEARTBEAT_SECS` | Presence expiry and heartbeat interval |
| `WS_DROP_ON_BACKPRESSURE` / `WS_PING_INTERVAL_SECS` / `WS_IDLE_TIMEOUT_SECS` | WebSocket backpressure, ping, idle timeout controls |
| `RECALL_TIMEOUT_SECS` | Window in which a sender may recall a message |
| `REQUEST_TIMEOUT_SECS` / `HTTP_SEND_LIMIT` | OpenAPI send timeout and per-user HTTP send rate limit |
| `GUEST_IP_LIMIT_PER_SEC` | Guest/livechat requests allowed per client IP per second |
| `STATS_ENABLED` | Collect/runtime performance statistics |
| `SIP_RELAY_PBX_WS` | Optional PBX WebSocket for SIP relay |
| `PASSWORD_SALT` | Legacy SHA-256 password salt used only to verify old hashes before upgrade |

Routes summary:

- Public: `GET /api/health`, `GET /api/live`, `GET /api/ready`,
  `POST /api/auth/login`, `POST /api/auth/register`, `POST /api/guest/login`,
  `POST /api/bot/webhook/:token`, `POST /api/telemetry/report` (also root
  `/telemetry/report`), `/api/avatar/:userid`, `/api/topic/icon/:topicid`.
- User auth: `/api/connect` (WebSocket), `/api/chat/*`, `/api/topic/*`,
  `/api/profile*`, `/api/relation/:userid`, `/api/bot/action`, attachments,
  `/api/devices`, `/api/kick/:cid`, `/api/block*`, `/api/list_blocked`.
- OpenAPI: `/open/*` with `openapi_auth` (super/OpenAPI token; staff session tokens are also accepted for the admin console, while normal user tokens remain rejected).
- Admin: `/admin` SPA and `/admin/api/*` with `admin_auth`; `/open/api/docs` for HTML docs and `/open/api/docs.json` for machine-readable docs (legacy aliases: `/open/docs` and `/open/docs.json`). Documented paths follow custom `OPENAPI_PREFIX` / `API_PREFIX` values.
  Telemetry admin APIs: `GET /admin/api/telemetry`, `GET /admin/api/telemetry/versions`,
  `DELETE /admin/api/telemetry`.
- WebSocket: `/ws` (or legacy `/api/connect`), protocol JSON described in
  `crates/restsend-backend/src/api/routes_ws.rs`.

Runtime configs (`configs` table) can be updated through
`PUT /admin/api/configs/:key` with `{"value":"..."}` (admin/staff token); the
config service caches values for 10 seconds. `BOT_WEBHOOKS`, `WEBHOOKS`,
`RECALL_TIMEOUT`, `MINIMUM_TOPIC_MEMBERS`, `MAX_TOPIC_MEMBERS`,
`ALLOW_GUEST_LOGIN`, `ALLOW_ADD_CONTACT` are known keys.

## 4. Desktop development

```bash
# real sign-in screen
cargo run -p restsend-desktop

# optional demo workspace (fixtures, bot card/markdown examples, no server needed)
RESTDESK_DEMO=1 cargo run -p restsend-desktop

# tests
cargo test -p restsend-desktop
```

Useful environment variables:

| Variable | Description |
| --- | --- |
| `RESTDESK_DEMO=1` | Enable demo accounts/content |
| `RESTDESK_DATA_DIR` | Override `session.json`/account DB/update/telemetry root |
| `RESTSEND_DESKTOP_CONFIG_DIR` | Override config directory (bootstrap lookup) |
| `RESTSEND_DESKTOP_BOOTSTRAP_FILE` / `RESTSEND_DESKTOP_CONFIG` / `RESTSEND_BOOTSTRAP_FILE` | External bootstrap JSON path |
| `RESTSEND_DESKTOP_BOOTSTRAP_PROFILE` | Build-time embedded profile (`default`, `example`, `none`) |
| `SOURCE_DATE_EPOCH`, `RESTSEND_DESKTOP_GIT_COMMIT` | Reproducible build metadata |

Bootstrap lookup order: env file → `desktop.bootstrap.json` beside exe →
`<config-dir>/desktop.bootstrap.json` → embedded profile → defaults. See
[`docs/sso-and-url-handler.md`](./sso-and-url-handler.md) and
[`docs/bot-framework.md`](./bot-framework.md) for feature-specific config.

Desktop state conventions:

- `DesktopApp::new(instance, initial_urls)` receives the CPUI single-instance handle
  and cold-start URLs. `update()` converts later activations into queued URLs; `ui()`
  drains pending URLs after backend polling.
- Real accounts are hosted by `Backend` (one Tokio runtime, one SDK `Client` per
  account). Demo accounts never enter `Backend`.
- `BackendEvent` is the only UI mutation channel from background tasks. Heavy work
  (network, OAuth exchange, bot action POST) runs in Tokio tasks and emits events.
- Persistence uses `session.json` with serde defaults so new fields stay backward
  compatible; tokens should be moved to an OS keychain in a future release.

### Adding a new message content type

1. Backend: validate/serialize in `api/chat.rs` / `api/bot.rs` and store in
   `Content { content_type, text, extra }` (chat logs are JSON snapshots).
2. Desktop conversion: extend `message_from_content` in
   `crates/restsend-desktop/src/backend.rs` to produce a `MessageKind`.
3. Model: add variant/struct in `model.rs`, handle `plain_text`, previews and copy.
4. UI: render in `message_bubble` (`src/app/timeline.rs`); add `MsgAction` if interactive.
5. Tests: backend conversion/storage, desktop conversion/model test, screenshot check.

### Adding a URL handler action

1. Add a variant to `UrlAction` and map it in `urlhandler.rs` (keep an allowlist;
   never dispatch unknown/unsafe actions).
2. Execute it in `DesktopApp::execute_url_action` in `src/app/events.rs`.
3. Gate with `url_handler.deny_actions`; document in
   [`docs/sso-and-url-handler.md`](./sso-and-url-handler.md).
4. Add parser tests and a single-instance manual smoke test.

### Adding an OAuth/OIDC variant

- Standard authorization-code + PKCE is implemented in `oauth.rs`; deployment values
  live in bootstrap (`oauth` or `sso_flow.mode=broker`), never in code.
- Callback reception is scheme-based, so custom schemes must be in
  `url_handler.schemes` (default `restsend-im`).
- Server-side `/auth/login` accepts native tokens and, when `JWT_SECRET` is set,
  external HS256 JWTs. The local user must already exist and be enabled.

## 5. Bot/agent development

See [`docs/bot-framework.md`](./bot-framework.md) for payload schemas, action
callbacks, and examples. Backend code lives in `crates/restsend-backend/src/api/bot.rs`;
desktop rendering is the `MessageKind::BotCard` / `MessageKind::Markdown` path.
Bot action results are stored in `extra["rs.bot.action_result"]` and a visible
Markdown confirmation is posted back to the group.

## 6. Testing and screenshots

```bash
# Backend tests (135 tests including JWT login, bot webhook/action, telemetry ingest/admin view, staff console auth and link preview SSRF/cache)
cargo test -p restsend-backend

# Desktop tests (92 tests including OAuth PKCE/callback, URL parser, bot cards, Markdown parser, link extraction and image viewer state)
cargo test -p restsend-desktop

# SDK local E2E test example
cargo test -p restsend-sdk test_sdk_local_backend_e2e_typing_and_read_flow
```

Headless UI smoke test on Linux:

```bash
export PATH="$HOME/.cargo/bin:$PATH"
cargo build -p restsend-desktop
Xvfb :99 -screen 0 1400x900x24 &
DISPLAY=:99 RESTDESK_DEMO=1 RESTDESK_DATA_DIR=/tmp/opencode/demo \
  ./target/debug/restsend-desktop &
DISPLAY=:99 import -window root /tmp/opencode/desktop.png
```

To regenerate the README/docs screenshots, seed a `session.json` with
`"lang":"en-US"` and `"theme":"dark"`/`"light"`, launch with `RESTDESK_DEMO=1`, and
capture main, settings tabs, bot card, SSO welcome, and deep-link flows. The current
set is listed in [`docs/screenshots.md`](./screenshots.md).

## 7. Release process

Desktop release tags follow `desktop-vX.Y.Z` and server tags `vX.Y.Z`; workflow:
`.github/workflows/release.yml`.

1. Update `crates/restsend-desktop/Cargo.toml` version and the macOS plist
   `CFBundleVersion`/`CFBundleShortVersionString` in the workflow.
2. Run tests and commit.
3. Tag and push:

```bash
git tag desktop-v0.4.0
git push origin desktop-v0.4.0
```

4. Workflow builds:
   - `restsend-server-linux-x64.tar.gz`
   - `restsend-server-windows-x64.zip` (GNU static build; system DLLs only)
   - `restsend-desktop-windows-x64-gnu.exe` (static GNU build)
   - `restsend-desktop-macos-arm64.zip` (ad-hoc signed `.app`; attaches independently)
   - `restsend-launcher-linux-x64.tar.gz`
   - `restsend-launcher-windows-x64-gnu.exe` (static GNU build; system DLLs only)
   - `restsend-launcher-macos-arm64.zip` (ad-hoc signed `.app`)
5. Verify the GitHub Release assets and notes. If a runner is unavailable, the
   publish job still attaches the Linux/Windows artifacts, and the macOS publish job
   attaches its zip whenever it completes.

Known limitations are tracked in [`desktop/README.md`](../desktop/README.md)
(macOS/Windows previews are unsigned; tokens are not in the OS keychain yet; bot
callback URLs are operator-trusted configuration).
