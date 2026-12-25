# RestSend Desktop

Native Rust desktop client built with [CPUI](https://cpui.io) 0.4.3, styled like the
included [HTML concept](./ui-concept.html). The longer development plan is in
[`plan.md`](./plan.md).

<img src="assets/icon.png" width="96" alt="RestSend Desktop icon" />

The app icon is a simple forest-green rounded tile with two overlapping chat
bubbles; the same icon is used for the window and the system tray (with an unread
badge).

## Run

```bash
# From the repository root — starts at the real sign-in screen
cargo run -p restsend-desktop
```

Sign in with any RestSend server, for example `https://chat.ruzhila.cn`
(test account: `bob` / `bob:demo`). The form accepts a password or a token.
Accounts are added with **+** in the left rail and stay online in parallel;
switching is done from the rail or with the keyboard. Saved accounts are
restored on the next launch.

The screenshots under `screenshots/` show the optional demo workspace with
custom tags, remark names, an Agent work card and an approval card. For UI
development only, the fixture accounts can be enabled explicitly:

```bash
RESTDESK_DEMO=1 cargo run -p restsend-desktop
```

## Implemented features

### Conversations and high-volume IM layout (Chatwoot-inspired)

- **Left filter sidebar**: workspace/account switcher at the top (dropdown
  list with avatars, active highlight and unread counts), navigation for
  `All chats` / `Direct` / `Groups` / `Agent`, a searchable **Tags**
  section (colored dots, unread counts, click to filter or toggle), and the
  active profile card at the bottom (click opens Settings).
- **Conversation list**: Chatwoot-style header with a conversation-count pill,
  search box with clear button, status tabs `All N` / `Unread N` / `Needs me N`
  with underline, and compact rows that show a colored tag badge and group
  member count under the preview. Search matches names, tags, previews and
  cached message bodies (result rows surface the matching message snippet).
  The list can be **collapsed** to a slim rail (with unread badge) and resized
  by dragging its divider; width/collapsed state persist in `session.json`.
- **Custom conversation tags** are saved through the core
  `set_conversation_tags` API (server `/api/chat/update/{topic}`) and cached
  offline. Tag filtering and unread totals update live; tag search filters the
  sidebar tag list.
- **Account switching** works from both the persistent avatar rail and the
  Chatwoot-style workspace selector in the sidebar; the sidebar reflects the
  active account's types, tags, unread counts and profile.
- **Remark names** win over the peer/group name in the list and header and are
  drawn with a slightly different ink tint. **Group member counts** appear on
  every group row.
- **Row actions**: hover `⋯` or right-click opens a **popup context menu**
  anchored to the row with pin/unpin, mute/unmute, clear messages and delete
  conversation. Real accounts call the core clear/remove APIs; demo accounts
  apply locally.
- **Shared confirmation popup**: deleting a conversation, clearing messages,
  deleting a tag, removing an account/contact/member, dismissing/leaving a
  group and removing the chat background all use one common confirm dialog with
  Cancel / destructive action buttons instead of inline two-step buttons.
- **Create group**: the new-group dialog uses a **searchable multi-select
  dropdown** for participants (known direct peers, loaded group members and
  local accounts appear as options; typing an account ID adds it as a custom
  option), with the current account added automatically.
- **Typing indicators**: while composing, the desktop sends throttled typing
  presence to the active topic; remote typing appears in the chat header
  (named in direct chats and groups when the member is known) and in the
  conversation list, and clears when a message arrives or after a short
  timeout.
- **Settings are tabbed**: General (theme/language), Chat (background and
  shortcuts), Files (save directory + notification sound), Accounts (current
  profile + account list), Contacts (find/add contacts), Tags (rename/delete
  custom tags across the active account), About (version/build, OEM bootstrap,
  updates, telemetry and help link).
- **Conversation info panel**: pin and mute are switch rows with icon + text;
  remark and group tag are click-to-edit inline fields (no Save button):
  `Enter` or leaving the field saves, `Esc` cancels. The panel also shows shared
  files/demo context, group members, join requests and owner privacy switches.
- Opening or switching a conversation scrolls to the newest message; new
  messages stick to the bottom until the user scrolls away. Quote previews
  resolve the original sender and text locally, and decode server
  `replyContent` JSON snapshots into readable previews instead of raw JSON.

### Messages, media and files

- Text, images, files and voice notes send through the core client. The core
  uploads attachments first and then sends the resulting URL/content — the
  desktop does not send a raw local path.
- Own messages show a spinner while uploading/sending, double checks when sent
  and read, and a **red dot on failure** (hover shows the error hint). Clicking
  the red dot resends the text/image/file/voice message.
- **Drag and drop** files/images onto the window to send them; images paste
  with `Ctrl/⌘+V` (or `Ctrl/⌘+Shift+V`) from the system clipboard, and copied
  image messages put a PNG on the system clipboard.
- Multi-select with the header checkbox (shortcut configurable in Settings) and
  forward selected messages (text, local image/file/voice) to another chat.
- In-chat search filters loaded messages/captions/file names; global search
  searches names, previews, tags and cached message bodies, with pinned chats
  first.
- **Group announcements**: if a group has a notice, a floating summary card
  appears at the top of the chat view; clicking expands the full text,
  publisher and updated time, clicking again collapses it.
- Background images for the chat view can be chosen/removed in Settings →
  Chat. Images are center-cropped to cover (never stretched), cached until the
  view changes, with a subtle scrim for readability. Path is persisted in
  `session.json`.
- **Save/view directory** (Settings → Files): choose a folder for received
  files (default `<data>/downloads`, `~` supported), open it, or reset to
  default. When a file attachment is opened or downloaded, it is copied there
  with a collision-safe `name (1).ext` name and opened from that location.
- **Notification sound** (Settings → Files): toggle incoming-message sounds,
  pick one of three built-in tones (`chime`, `soft`, `alert`), select a custom
  WAV file, preview it, or reset to built-in. Muted chats stay silent; custom
  paths and choices persist in `session.json`.
- **Performance**: the chat pane borrows the active conversation instead of
  cloning its full message list each frame; search only clones filtered rows
  when a query is active; media auto-download scanning runs only when the
  conversation or message count changes and caps a batch to recent items;
  loaded image bitmaps are kept in an LRU-style cache of 60 entries; background
  cover bitmaps are re-cropped only on resize.

### Accounts, contacts and profiles

- **Account settings** (Accounts tab) show the active account's profile card
  with editable display name, visible account ID/user ID, endpoint, avatar
  chooser, account status, chat/unread counts, switch/sync/remove actions, and
  per-account connection state. Display name and avatar upload use the core
  profile endpoint; the chosen avatar is previewed locally and its server URL
  is persisted with the account.
- **Contacts**: find a user by account ID, view profile, add or remove as
  contact (`Client::set_user_contact` → `/api/relation/{id}`), and start a
  direct chat from the same profile dialog. On the bundled server,
  `ALLOW_ADD_CONTACT` (runtime config; default `true`) can disable adding
  contacts and the desktop surfaces the denial.
- **Groups**: owner can configure "require approval to join"
  (`knockNeedVerify`), "allow join requests" (`!private`) and "discoverable in
  search" (stored as `extra["rs.searchable"]`); settings persist via
  `/api/topic/admin/update/{id}`. Pending join requests are listed for admins
  with accept/reject actions (verified against the bundled server). Members
  can be searched, the member list scrolls independently, clicking a member
  opens their profile with **Start chat / Add contact**, and admin actions
  (remove member, promote/demote admin, transfer owner) are icon buttons with
  hover tooltips. The group info card also shows the member count and an
  "Find group" dialog: look up a topic ID and send a join request with an
  optional message.
- Direct chats show a **View profile** button in the info panel that opens the
  same profile dialog (Start chat / add contact).
- **Connection status**: while an account is offline/connecting, a banner at
  the top of the chat view explains the state and offers **Reconnect now**,
  which immediately wakes the core connection loop and syncs after reconnect.
- **Tray and icon**: `cpui-desktop` tray icon shows unread badge/tooltip and an
  Open / Sync now / Quit menu; closing the window keeps the app in the tray
  when a tray host exists, otherwise it quits normally. On headless Linux or
  GNOME without an AppIndicator extension it logs that the tray is unavailable
  and remains fully usable. App icon is defined in `assets/icon.svg` and
  `assets/icon.png`.

### SSO, URL handler and bot/agent cards

- **SSO login**: standard OAuth 2.0 Authorization Code + PKCE configured via
  bootstrap `oauth` (or broker shorthand `sso_flow`), with **Sign in with SSO**
  on the welcome and add-account screens, optional `sso_login` auto-start, and
  callback delivery through the custom URL scheme. See
  [`docs/sso-and-url-handler.md`](../docs/sso-and-url-handler.md).
- **URL handler**: default `restsend-im://` scheme registered with the OS and
  forwarded to the running instance via single-instance activation. Actions:
  `oauth/callback`, `send`, `chat`, `compose`, `settings`, `search`, `login`;
  supports account targeting, existing chat matching by name/remark/topic/peer
  ID, and direct-chat creation for user IDs.
- **Bot/agent messages**: renders backend bot webhooks as Markdown
  (`#` headings, **bold**, *italic*, `code`, fenced blocks, lists, quotes,
  links) and interactive `bot.card` agent/automation cards with fields,
  template colors, URL actions and approval/callback buttons whose results
  are updated live and posted back to the group. See
  [`docs/bot-framework.md`](../docs/bot-framework.md) and
  [`examples/bots`](../examples/bots).

### OEM bootstrap, updates and telemetry

The desktop supports the same deployment pattern as `restsend-call`: an
optional OEM bootstrap JSON can brand the app, set the default server endpoint,
configure the update/telemetry endpoints and pick the update environment.

**Lookup order (first readable file wins):**

1. `RESTSEND_DESKTOP_BOOTSTRAP_FILE`, `RESTSEND_DESKTOP_CONFIG` or
   `RESTSEND_BOOTSTRAP_FILE` (path to a bootstrap JSON file)
2. `desktop.bootstrap.json` next to the executable
3. `<config-dir>/desktop.bootstrap.json` (`~/.config/restsend-desktop` on
   Linux, `~/Library/Application Support/restsend-desktop` on macOS,
   `%APPDATA%/restsend-desktop` on Windows; `RESTSEND_DESKTOP_CONFIG_DIR`
   overrides the directory)
4. build-time embedded profile (`bootstrap/{profile}.bootstrap.json`, default
   profile `default`; set `RESTSEND_DESKTOP_BOOTSTRAP_PROFILE=example` or
   `none`)
5. safe built-in defaults

Unknown fields are ignored and a missing/broken file never blocks startup.
Supported fields include `oem_name`, `oem_icon` (PNG path relative to the
bootstrap/exe directory, or embedded `bootstrap/{profile}.icon.png`),
`default_endpoint` (alias `base_url`/`endpoint`), `update_url`,
`update_check_on_startup`, `telemetry_url`, `telemetry_enabled`,
`environment` (alias `env`), `help_url`, `welcome_tagline` and
`product_note`. See [`crates/restsend-desktop/bootstrap/example.bootstrap.json`](../crates/restsend-desktop/bootstrap/example.bootstrap.json).

- **Branding**: `oem_name` drives the window title, tray label/tooltip,
  welcome screen heading/copy and About card; `oem_icon` drives the window/tray
  icon and welcome logo; `default_endpoint` pre-fills the sign-in server URL.
- **Software update** (Settings → About): checks the OEM `update_url` at
  startup (when enabled) or manually. Update metadata follows the
  `restsend-call` format (`version`, `url`, `sha256`, `notes`, `size_bytes`,
  `force`, `min_supported`, `equivalent_to`, `build_time`, `git_commit`), with
  `version`, `build_time`, `git_commit` and `env` sent as query parameters.
  Downloads require HTTPS (plain HTTP only for loopback tests), a valid SHA-256,
  and a 256 MiB cap; the verified package and `pending.json` are stored under
  `<data>/update/` and can be opened from the About tab (the running binary is
  never replaced in-process).
- **Telemetry**: when `telemetry_url` is configured and enabled, diagnostic
  events (`app_start`, login/account errors, send/download failures, update
  checks/downloads, panics, manual test) are written to a durable local outbox
  (`<data>/telemetry/pending/`, 0600 files, max 200 entries), gzip-compressed
  and POSTed with `X-Restsend-*` headers and query metadata with backoff/retry.
  Message bodies, passwords and tokens are never included. The About tab shows
  queue length and can send a test event; telemetry can be disabled locally.
- **Build metadata**: `build.rs` injects version/build date/time/git commit
  (`SOURCE_DATE_EPOCH` and `RESTSEND_DESKTOP_GIT_COMMIT` are honored for
  reproducible builds) and embeds the selected bootstrap profile/icon.

## Verified against real/local servers

- **Live `https://chat.ruzhila.cn`** with two real accounts (`bob` and
  `alice`): sign-in, parallel accounts, sync/cache, text send/receive, quote
  replies rendered correctly from both sides, recall, own-message reaction,
  sticky pin/unpin reorder, remark and custom tag persistence (grouped list and
  tag filter with unread count), tag rename/delete management, account profile
  name update, in-chat and global search, file download/open, group notice
  summary/expansion, member count display, contact lookup/add/remove, group
  find-by-ID/join flow, background cover rendering and removal, conversation
  clear/delete actions, settings tabs and compact filters, and image clipboard
  paste/copy/send.
- **Bundled `restsend-backend` locally**: message send spinner → upload failure
  red dot → manual reconnect → click red dot retry delivered the image to the
  server; group join request list → accept produced a 3rd member; owner
  privacy toggle persisted (`extra.rs.searchable=false`); display name update
  propagated; member profile → Start chat flow; reconnect banner and manual
  reconnect.
- **Not fully exercised**: OS file dialog avatar picker and tray icon rendering
  under a live desktop (headless Xvfb has no status-icon host and the file
  dialog is unavailable); demo-only work cards remain fixtures.

## Tests

```bash
cargo test -p restsend-desktop
```

67 unit tests cover model transitions (accounts, sync merge, selection,
forwarding helpers, search, tag filters/unread totals, preferences, files,
voice, image/voice queueing), i18n catalogue, theme palettes, WAV/resampling
and notification tones, backend conversions (quotes, tags, markdown and
interactive bot cards), background cover cropping, previews, persistence, file
export collision handling, OEM bootstrap parsing, OAuth PKCE/authorize URL/
one-time callback/token exchange, URL-handler parsing/launch args/desktop
registration, update version/URL/SHA validation, telemetry gzip/outbox limits.
UI and live network flows were verified manually as described above.

## How Agents can plug in

The desktop does not embed a model runtime. Integration paths, in increasing
order of required backend work:

1. **Bot as a RestSend participant (works with today's backend).** Run the
   Agent as a separate service with its own RestSend account (login via the
   same `/auth/login` or OpenAPI). It joins a group or answers direct messages
   with normal text/attachment messages. The desktop shows it like any other
   participant. This is enough for notify/reply workflows, but there is no
   verified Agent badge, streaming, or in-app approval.
2. **Local sidecar bridge (next client step).** Define an `AgentBridge` IPC
   (Unix socket / Windows named pipe) with `submit`, `cancel`, `resolve_approval`
   and an event stream. Context is an explicit list of account-scoped message/
   file references. The Agent runs outside the UI process, streams progress
   locally, and writes its final answer as a normal RestSend message so it
   syncs. No such bridge is shipped yet.
3. **Trusted server-side Agents (backend + core change).** The server must
   assert the Agent actor type, accept run/event subscriptions, issue run-scoped
   approvals bound to a user, and store task/artifact refs. Then the existing
   work-card and approval-card UI can be driven by real runs instead of demo
   data. See §8 of [`plan.md`](./plan.md).

## Known limitations

- **Tokens are not in the OS keychain yet**; real account tokens are saved in
  `<data>/session.json` with `0600` permissions on Unix.
- **Avatar images are only previewed locally in Settings after selection**;
  rail/chat avatars still fall back to initials (the uploaded avatar URL is
  saved on the account/server).
- **True multi-user reactions** need a server-side merge/patch endpoint; the
  current backend only permits the author to update `extra`.
- **Group name search** has no public server endpoint on the live server;
  "Find group" works by topic/group ID, and owner `searchable` is persisted for
  servers that expose group discovery.
- **Agent collaboration is not wired to real runs.** Demo run/approval cards
  are a UI foundation plus the integration path above.
- **Full-text search is local**: names, previews, tags, loaded/cached messages
  (global) and visible messages (in-chat). History not yet loaded requires
  opening the chat; `search_chat_log` in core is still a stub.
- **Group management** depends on server version; rename/notice editing from
  the desktop UI is not exposed (announcements authored by the server/admin API
  display in chat). Join-request approval verified on the bundled server; the
  live test server joined directly.
- **Tray** requires a desktop status-icon host; Linux GNOME needs an
  AppIndicator extension. There is no tray popover window, only the icon,
  unread badge/tooltip and menu.
- **No native OS notifications or global shortcuts yet** (in-app notification
  sounds are supported); mac/Windows artifacts are unsigned previews.
- **Update download does not self-replace the running binary**: it verifies and
  saves the package for the user to open/install manually.

## Windows x64 (GNU, static — no third-party DLLs)

CI builds `restsend-desktop.exe` on Linux with `x86_64-pc-windows-gnu`; see
`.github/workflows/release.yml`. Locally:

```bash
# Ubuntu: sudo apt-get install gcc-mingw-w64-x86-64 binutils-mingw-w64-x86-64
rustup target add x86_64-pc-windows-gnu

RUSTFLAGS="-C target-feature=+crt-static -C link-arg=-static" \
CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc \
cargo build --release -p restsend-desktop --target x86_64-pc-windows-gnu

x86_64-w64-mingw32-objdump -p \
  target/x86_64-pc-windows-gnu/release/restsend-desktop.exe | grep "DLL Name"
```

On Windows, TLS uses SChannel via `native-tls`; WebSocket hashing uses
`sha1_smol`; tray support uses `cpui-desktop`. No OpenSSL/SQLite/MinGW runtime
DLL is required. Pushing a `v*` or `desktop-v*` tag runs
`.github/workflows/release.yml`, which builds and attaches:

- `restsend-server-linux-x64.tar.gz` (server + `static/` + `js/`)
- `restsend-server-windows-x64.zip` (server exe + `static/` + `js/`)
- `restsend-desktop-windows-x64-gnu.exe` (static GNU build)
- `restsend-desktop-macos-arm64.zip` (ad-hoc signed `.app` bundle; arm64)

## Layout

```text
src/main.rs      entry point / window options with app icon
src/app.rs       CPUI view, tabs, overlays, tray, event handling, custom painting
src/model.rs     pure domain model, demo seed, state transitions
src/backend.rs   Tokio service bridge around restsend-sdk (`Client` per account)
src/audio.rs     CPAL capture/playback and WAV helpers
src/platform.rs  data directories and session persistence
src/theme.rs     palette and CPUI theme construction
src/i18n.rs      zh-CN / en-US string catalogue
assets/icon.svg  source app icon
assets/icon.png  raster icon used for the window and tray
```
