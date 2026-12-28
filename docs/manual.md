# RestSend IM User & Administrator Manual

This manual covers running RestSend IM, using RestSend Desktop, administering the
server, bots/agents, SSO, deep links, OEM deployment, and security settings.

## 1. Quick start

### Run the bundled server

```bash
# demo server
docker run -p 8080:8080 -e RS_DEMO=true ghcr.io/restsend/restsend-im:latest

# or from source
cp examples/backend.env.example .env
cargo run -p restsend-backend --release
```

Health check: `GET http://127.0.0.1:8080/api/health`. The admin console is at
`/admin` (first visit bootstraps the first superuser).

### Run RestSend Desktop

```bash
cargo run -p restsend-desktop
# optional built-in demo workspace (no server required)
RESTDESK_DEMO=1 cargo run -p restsend-desktop
```

On first launch, sign in with a server URL, email/account and password, or a login
token. Desktop saves accounts in `<data>/session.json` (`0600` on Unix) and keeps
multiple accounts online in parallel.

## 2. Sign-in & SSO

![RestSend Desktop welcome with SSO](../desktop/screenshots/welcome-sso.png)

- **Password or token**: enter the server URL, account, password or a login token.
- **SSO (standard OAuth 2.0 Authorization Code + PKCE)**: when bootstrap configures
  `oauth`, a **Sign in with SSO** button appears on the welcome screen and Add
  Account dialog. The system browser opens the authorization URL; after sign-in the
  redirect returns via `restsend-im://oauth/callback` and the desktop exchanges the
  code, verifies one-time state, and logs in through `/auth/login`.
- For external IdP JWT access tokens, set `JWT_SECRET` (and optional
  `JWT_USERID_FIELD`, default `uid`) on the backend. External JWTs map to existing,
  enabled local users.
- Configure `sso_login: true` in bootstrap to open the SSO browser automatically on
  a fresh signed-out launch.
- SSO configuration and broker shorthand are documented in
  [`docs/sso-and-url-handler.md`](./sso-and-url-handler.md) and
  [`examples/oauth.bootstrap.json`](../examples/oauth.bootstrap.json).

### Accounts

- Use **+** in the left rail to add another account; switch accounts from the rail
  or the workspace selector at the top of the sidebar. Each account owns independent
  chats, unread counts, tags and view state.
- Settings → Accounts shows the active profile (display name, account ID, endpoint,
  avatar upload, account status, counts) and saved account list with switch, sync and
  remove actions.

## 3. Chat workspace

![RestSend Desktop dark workspace](../desktop/screenshots/dark.png)

![RestSend Desktop light workspace](../desktop/screenshots/light.png)

- **Left rail**: account avatars with unread badges; add account, theme toggle and
  settings.
- **Filter sidebar**: workspace selector, **All chats / Direct / Groups / Agent**
  counts, searchable tags with per-tag unread counts, active profile card.
- **Conversation list**: search names, previews, tags, cached message bodies; filter
  tabs **All / Unread / Needs me**; collapse to a slim rail or drag the divider to
  resize (persisted in `session.json`). Row hover `⋯` or right-click opens pin/mute,
  clear messages, and delete actions with a shared confirmation dialog.
- **Chat header**: member/peer presence and typing indicator, search, multi-select
  toggle, context panel toggle and shared conversation panel.
- **Context panel**: pin/mute toggles, inline remark and group tag editing (click to
  edit, Enter/blur saves, Esc cancels), shared files, group members, join requests and
  owner privacy controls.
- **Composition**: Enter sends, Shift+Enter inserts a newline, `@` mentions members
  or the Agent; the composer sends throttled typing presence while you type.

### Groups, contacts and privacy

- Create a group with the group dialog: searchable multi-select participants
  (known peers/members/custom IDs), automatic current account inclusion.
- Contact lookup/add/remove in Settings → Contacts; start a direct chat from a user
  profile. Group owner/admins can find a group by ID, send/accept/reject join
  requests, add/remove members, promote/demote admins, transfer ownership, edit
  announcement notices, and toggle “require approval”, “allow join requests” and
  “discoverable/searchable”.
- Block/unblock and contacts are available from user profiles and relations.

## 4. Messages, media and files

- Send text, images, files and voice notes; upload happens before sending and the
  server URL/content is stored. Own messages show sending spinner, sent/read checks
  and a retry dot on failure. Quote replies, reactions, recall within the server
  timeout, mentions and message copy are supported.
- Drag-and-drop files/images onto the window to send; `Ctrl/⌘+V` pastes clipboard
  images; `Ctrl/⌘+Shift+V` pastes in-app copied message content.
- Multi-select with the header checkbox (shortcut configurable) and forward selected
  text/image/file/voice messages to another conversation.
- Search: global search in the sidebar and in-chat search (`Ctrl/⌘+K`/`Ctrl/⌘+F`
  configurable) filter loaded/cached messages, captions and file names.
- **Markdown preview**: Markdown messages and bot/agent cards render headings,
  bold/italic/strikethrough, inline code, fenced code blocks with a copy button,
  nested/ordered/task lists, tables, quotes, rules and clickable links. Plain-text
  URLs are automatically linkified.
- **Image lightbox**: click a received/sent image to open the overlay viewer. Use
  the toolbar or wheel to zoom, drag to pan, double-click to reset, and `←`/`→`
  to switch images in the conversation. Copy, save as, open original and `Esc` to
  close are available.
- **URL summary cards**: for linked messages, the server fetches title, description,
  site name and image metadata with SSRF-safe outbound rules (configure with
  `LINK_PREVIEW_ENABLED`, `OUTBOUND_ALLOWED_HOSTS`, `OUTBOUND_ALLOW_PRIVATE`). The
  link itself remains clickable; preview cards degrade silently when unavailable.
- Group announcements appear as a floating summary card above the timeline; click to
  expand/collapse.
- Reconnect banner appears while an account is offline/connecting; **Reconnect now**
  wakes the connection loop and resyncs.

### Files & notification sounds

![Files and notification sound settings](../desktop/screenshots/settings-files.png)

Settings → **Files**:

- **Save files to**: choose a save directory (default `<data>/downloads`, `~`
  supported), open it, or reset to default. When a received file is opened or
  downloaded, it is copied into this directory with a collision-safe `name (1).ext`
  name and opened from there.
- **Message sound**: toggle notification sound for incoming non-muted chats. Choose
  built-in **Chime / Soft / Alert**, select a custom WAV, preview, or reset to
  built-in. Choices persist in `session.json`.

## 5. Bots, agents and automation cards

![Interactive bot/agent card close-up](../desktop/screenshots/bot-agent-card.png)

RestSend supports Feishu/WeCom-style group bot webhooks that deliver text, Markdown
and interactive approval/automation cards into group conversations.

### Register a bot

Set runtime config `BOT_WEBHOOKS` (or environment variable) to JSON mapping a bot to
a group topic; see [`examples/bots/bot-config.json`](../examples/bots/bot-config.json)
and [`examples/bots/configure-webhook.sh`](../examples/bots/configure-webhook.sh).
Fields: `id`, `name`, `token`, `topicId`, optional `avatar`, `callbackUrl`, `enabled`.

### Send messages

```bash
RESTSEND_BOT_TOKEN=your-token ./examples/bots/send-text.sh
RESTSEND_BOT_TOKEN=your-token ./examples/bots/send-markdown.sh
RESTSEND_BOT_TOKEN=your-token ./examples/bots/send-agent-card.sh
```

Webhook endpoint: `POST /api/bot/webhook/{token}`. Accepted payloads include WeCom
`{"msgtype":"markdown","markdown":{"content":"..."}}`, Feishu
`{"msg_type":"text","content":{"text":"..."}}`, and generic/agent cards with
`title`, `subtitle`, `markdown`, `template`, `fields`, `actions`, `footer`.

### Interactive cards

- Cards render template colors (`neutral`, `blue`, `green`, `orange`, `red`,
  `teal`), Markdown content, field tables, primary/danger/default buttons, and link
  buttons that open the system browser.
- Approval/callback buttons require a signed-in user and topic membership. Optionally
  a `confirm` string triggers a confirmation dialog before submitting.
- `POST /api/bot/action` records the result, updates the card (`rs.bot.action_result`),
  posts a bot Markdown confirmation into the group, and rejects duplicate actions.
- If `callbackUrl` is configured, the backend POSTs a `bot.action` event with bot,
  topic, message, action, value, actor and timestamp to the agent service. Run
  [`examples/bots/agent_callback_server.py`](../examples/bots/agent_callback_server.py)
  to see callbacks.

Full payload/action schema: [`docs/bot-framework.md`](./bot-framework.md).

## 6. URL handler `restsend-im://`

The desktop registers `restsend-im://` with the OS on startup and forwards launches
to the running instance (CPUI single-instance). Supported actions:

| Link | Behavior |
| --- | --- |
| `restsend-im://send?to=alice&text=Hello` | Send plain text to chat matching name/remark/peer/topic, or open/create direct chat for user ID `alice` |
| `restsend-im://send?topic=<id>&text=...&account=<id>` | Send to a specific topic/account |
| `restsend-im://chat?to=alice` | Select/open conversation |
| `restsend-im://compose?to=alice&text=Draft` | Select and prefill draft |
| `restsend-im://settings?tab=files` | Open settings tab (`general/chat/files/accounts/contacts/tags/about`) |
| `restsend-im://search?q=release` | Open global search with query |
| `restsend-im://login` | Show sign-in/add-account or SSO login |
| `restsend-im://oauth/callback?code=...&state=...` | OAuth SSO callback |

![Deep link send result](../desktop/screenshots/deep-link-send.png)

`send` only sends plain text (no file attachments, no destructive actions). Limit
actions with bootstrap `url_handler.deny_actions`. See
[`docs/sso-and-url-handler.md`](./sso-and-url-handler.md) and
[`examples/url-handler-examples.sh`](../examples/url-handler-examples.sh).

## 7. OEM deployment, updates and telemetry

![About, updates and telemetry settings](../desktop/screenshots/settings-about.png)

Bootstrap JSON can brand the desktop and configure deployment defaults. Lookup order:
`RESTSEND_DESKTOP_BOOTSTRAP_FILE`/`RESTSEND_DESKTOP_CONFIG`/`RESTSEND_BOOTSTRAP_FILE`
→ `desktop.bootstrap.json` beside exe → config directory → embedded profile → defaults.
See [`examples/oem.bootstrap.json`](../examples/oem.bootstrap.json) and
[`examples/oauth.bootstrap.json`](../examples/oauth.bootstrap.json).

- **Brand**: `oem_name`, `oem_icon` (PNG path or embedded
  `bootstrap/{profile}.icon.png`), `default_endpoint`, `welcome_tagline`,
  `product_note`, `help_url`.
- **Update**: `update_url`, `update_check_on_startup`. Settings → About checks the
  metadata JSON (`version`, `url`, `sha256`, `notes`, `size_bytes`, `force`,
  `min_supported`, `equivalent_to`), downloads over HTTPS (loopback HTTP for tests)
  with SHA-256 verification and a 256 MiB cap, stores in `<data>/update/`, and lets
  users open the file/folder. Sample: [`examples/update-latest.json`](../examples/update-latest.json).
- **Telemetry**: `telemetry_url`, `telemetry_enabled`. Durable local outbox
  (`<data>/telemetry/pending/`, 0600, max 200), gzip POST with `X-Restsend-*`
  headers/query metadata, retry/backoff; records startup, login/account errors,
  send/download failures, update checks/downloads, panics and manual test events.
  Never sends message bodies, passwords or tokens. About tab shows queue count,
  toggle and **Send test event**.
- **Built-in telemetry collector**: point `telemetry_url` at the bundled backend,
  e.g. `https://chat.example.com/api/telemetry/report` (root alias
  `/telemetry/report` is also accepted). The backend inflates gzip or reads plain
  JSON/text (max 512 KiB wire/inflated), accepts Desktop envelope
  `{context,event,ts,detail}` and `X-Restsend-*`/query metadata fallbacks, and stores
  reports in the `telemetry_reports` table. Open **Admin → Telemetry** to filter by
  version (with per-version counts), event, environment, app, keyword or time range,
  inspect details/raw logs, paginate, and clear all reports. Admin APIs:
  `GET /admin/api/telemetry`, `GET /admin/api/telemetry/versions`,
  `DELETE /admin/api/telemetry` (optional `?before=<unix>`).

  ![Admin telemetry view by version](../desktop/screenshots/admin-telemetry.png)

## 7.1 GUI Server Launcher (macOS / Linux / Windows)

`restsend-launcher` is a native CPUI GUI for deploying and operating RestSend
Server on macOS, Linux and Windows. Run it with `cargo run -p restsend-launcher`
(or the packaged release binary). Config is stored in
`<config-dir>/restsend-launcher/launcher.json` (override with
`RESTSEND_LAUNCHER_CONFIG`); server data defaults under
`<data>/restsend-launcher/server`. See
[`examples/launcher-config.json`](../examples/launcher-config.json).

![Launcher dashboard](../desktop/screenshots/launcher-dashboard.png)

- **Dashboard**: process status/PID/uptime, health latency, active connections,
  online/total users, topics, messages, telemetry reports, superusers, deployment
  paths, quick actions and **Open Admin URL**. Start/Stop/Restart and Build are
  available in the header (Windows builds use GNU static only if cross-built).
- **Server Config**: edit project root, server binary/working dir, data dir,
  host/port, SQLite/MySQL `DATABASE_URL`, log/env/backup paths, API/OpenAPI
  prefixes, OpenAPI/Bootstrap/JWT secrets (generate/reset), presence backend,
  upload limits, cookie/proxy/outbound security, CORS, WebHooks and `BOT_WEBHOOKS`
  JSON. Save writes `launcher.json`; **Write .env** exports a managed env file.
- **Deploy Wizard**: one-click deployment with optional `cargo build --release`,
  directory setup, config save, process start, health polling (50s timeout), and
  first-admin bootstrap or admin sign-in. View step progress and deployment log.

  ![Launcher deploy wizard](../desktop/screenshots/launcher-wizard.png)

- **Backup & Migration**: create SHA-256-manifest backups (launcher config, SQLite
  DB, optional uploads), list/select/restore backups with a pre-restore DB copy and
  optional config restore, and run `MIGRATE_ONLY=true` database migrations with
  captured output.
- **Admin Account**: sign in, initialize the first superuser, change display name
  or password, create another superuser account, and open `/admin` in the browser.
- **Logs**: tail the server log and launcher activity, open the log folder.
- **Status monitoring**: background polling every 1.5s for `/api/health`,
  `/admin/api/bootstrap`, `/admin/api/perf` and `/admin/api/telemetry` totals.

  ![Launcher backup and migration](../desktop/screenshots/launcher-backup.png)

## 8. Server administration

- **Admin console**: `/admin` — bootstrap first superuser, manage users/topics/
  objects, inspect performance/stats, runtime configs.
- **Runtime configs**: `GET /admin/api/configs`, `PUT /admin/api/configs/:key` with
  `{"value":"..."}`. Useful keys: `BOT_WEBHOOKS`, `WEBHOOKS`, `RECALL_TIMEOUT`,
  `MINIMUM_TOPIC_MEMBERS`, `MAX_TOPIC_MEMBERS`, `ALLOW_GUEST_LOGIN`,
  `ALLOW_ADD_CONTACT`.
- **Telemetry admin**: `/admin` has a **Telemetry** tab and APIs
  `/admin/api/telemetry` (filter by `version`, `event`, `environment`, `app`, `os`,
  `arch`, `keyword`, `from`, `to`, `offset`, `limit`) and
  `/admin/api/telemetry/versions` (per-version first/last timestamp and counts).
- **OpenAPI**: `/open/*` with the configured `OPENAPI_TOKEN` (or super token);
  HTML API docs at `/open/api/docs` and JSON docs at `/open/api/docs.json`
  (legacy aliases `/open/docs` and `/open/docs.json`). Use for
  server-to-server user/topic/chat operations.
- **Health/metrics**: `/api/health`, `/api/live`, `/api/ready`, `/metrics`.
- **Webhooks**: outbound event webhooks via `WEBHOOKS`/topic webhooks/`callbackUrl`
  with retries and SSRF protection.
- **Helpdesk/live chat**: helpdesk APIs and livechat session endpoints are included
  in the server build.

## 9. Security checklist

- Put the server behind HTTPS; set `COOKIE_SECURE=true` when using browser cookies.
- Set strong `OPENAPI_TOKEN` and `BOOTSTRAP_TOKEN`; keep admin credentials safe.
- Set `JWT_SECRET` only when integrating external OAuth/OIDC JWT issuers; keep JWT
  UID claims mapped to existing enabled local users.
- Keep `BOT_WEBHOOKS` tokens private; only register group topics; use HTTPS for bot
  endpoints and callbacks. Bot webhook routes accept only configured tokens and group
  topics, and card actions verify user membership and one-time card resolution.
- `url_handler.deny_actions` can disable deep-link actions; do not register schemes
  you do not need. URL handler only executes allowlisted actions; `send` is plain
  text only.
- Keep default outbound SSRF protections enabled. Only use
  `OUTBOUND_ALLOWED_HOSTS`/`OUTBOUND_ALLOW_PRIVATE=true` for trusted internal
  targets.
- Tokens are stored in `session.json` (`0600` Unix) in this release; use OS-level
  disk protection and plan a keychain migration for high-security deployments.
- Message text capped at 64 KiB, uploads at `MAX_UPLOAD_BYTES`, attachment filenames
  sanitized, private/topic-linked attachments access-checked, WebSocket frame/queue
  bounds enforced.

## 10. Troubleshooting

| Symptom | Check |
| --- | --- |
| Desktop cannot sign in | Server URL reachable, `/api/health` OK, credentials/token valid; for SSO ensure `JWT_SECRET` matches IdP and local user exists |
| SSO browser opens but returns nothing | OS handler for `restsend-im://` registered; no stale pending flow; callback redirect matches `restsend-im://oauth/callback`; HTTPS (or loopback HTTP) URLs |
| Deep link does nothing | `url_handler.schemes` includes `restsend-im`, action not denied, app running instance owns scheme; try `restsend-desktop --url 'restsend-im://send?...'` |
| Bot message not shown | `BOT_WEBHOOKS` valid JSON/token, target topic is a group and enabled, bot token in URL; check `/admin/api/configs` |
| Bot card button fails | User is a topic member, card not already resolved, backend reachable, action ID exists; inspect logs/callback receiver |
| Update check/download fails | `update_url` HTTPS, metadata valid, `sha256` 64 hex chars, URL download HTTPS (or loopback for tests), network reachable |
| No sound | Settings → Files toggle on, custom WAV valid or reset built-in, system audio available, chat not muted |
| Tray missing | GNOME needs AppIndicator extension; headless/Xvfb logs tray unavailable and remains usable |

## 11. More documentation

- [Development guide](./development.md)
- [Examples guide](./examples.md)
- [Bot & agent framework](./bot-framework.md)
- [SSO & URL handler](./sso-and-url-handler.md)
- [Screenshots](./screenshots.md)
- [Desktop feature reference & limitations](../desktop/README.md)
