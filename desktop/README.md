# RestSend Desktop

Native Rust desktop client built with [CPUI](https://cpui.io) 0.4.3. The visual
concept is in [`ui-concept.html`](./ui-concept.html); the longer development
plan is in [`plan.md`](./plan.md).

![RestSend Desktop — sign in](screenshots/welcome.png)

These show the optional demo workspace (`RESTDESK_DEMO=1`), not the default
first-run state:

![RestSend Desktop — light](screenshots/light.png)

![RestSend Desktop — dark, English](screenshots/dark.png)

The screenshots are captured from the native CPUI app, not the HTML mock-up.

## Run

```bash
# From the repository root — starts at the real sign-in screen
cargo run -p restsend-desktop
```

Sign in with any RestSend server, for example `https://chat.ruzhila.cn`
(test account on that service: `bob` / `bob:demo`). The form accepts a password
or a token. Real accounts can be added with the **+** button in the account rail
and stay online in parallel; switching is done from the rail or with the
keyboard. Saved accounts are restored on the next launch.

For UI development only, the old fixture accounts can be enabled explicitly:

```bash
RESTDESK_DEMO=1 cargo run -p restsend-desktop
```

## Implemented against a real account

Exercised with `bob` on `https://chat.ruzhila.cn` in this pass: sign-in,
conversation sync/cache, incoming and outgoing text, recall, own-message
reaction, multi-select forward, remark persistence, global and in-chat search,
file card download/open, and loading real group members. Incoming image/voice
attachment download and sending local files/voice/images are implemented on the
same paths but still need a full OS/device manual pass.

- Sign-in, multi-account rail (real + optional demo accounts), session restore,
  local cache startup and incremental conversation sync.
- Text send/receive, quoting, recall, reaction via `do_update_extra`
  (author-only on the current server), read state, in-chat search.
- Multi-select of messages and forwarding to another conversation (text,
  local image, file and voice payloads).
- Files: incoming files render as cards; click downloads through the core
  `download_file` path, updates the card, and opens with the system handler.
  Picking local files sends through `do_send_file`.
- Images: local images decode and preview immediately; incoming image
  attachments are downloaded automatically, decoded and shown; clicking/Copy
  copies the bitmap to the clipboard. Sending uses `do_send_image`.
- Voice: microphone capture → mono 16 kHz WAV → `do_send_voice`; local WAVs play
  through CPAL; incoming voice attachments download into playable files. Demo
  voice notes simulate playback progress.
- Conversation list: local message search, pinned/sticky, mute, remark,
  unread badges, muted badges, @mention counter, search results update preview.
- Conversation preferences are persisted in the per-account core store
  (`set_conversation_sticky/mute/remark`); the current mobile/server API does not
  expose cross-device sync for these three flags.
- Group creation (name + at least two member ids), topic info/member count
  refresh, and an in-app group management outline: load members, add/remove
  members, make/revoke admin, transfer ownership, leave or dismiss (actions
  shown depend on your role; live server support varies by API version).
- Reconnect: the core reconnects the socket; on `Online` the desktop triggers a
  conversation resync and reloads the visible conversation. Reopening a chat
  uses cached logs immediately and then syncs newer pages.
- Shortcuts (Settings): search chats (`mod+k` or `mod+f`), multi-select
  (`mod+shift+m` or `mod+shift+s`), paste image/file/voice (`mod+shift+v`).
- Copy & paste: text and image use the system clipboard; copy on an image/file/
  voice message also stores an in-app attachment clipboard so `mod+shift+v`
  sends it into the current chat. System clipboard images are accepted too.
  External OS file-list clipboards are not exposed by CPUI, so file/voice copy
  is in-app.
- Language and theme: 简体中文 / English, light / dark, persisted.
- Message action icons (react / reply / copy / recall) appear only while the
  message is hovered, with a short 120 ms fade and no layout jump; reaction
  chips remain visible.

## Tests

```bash
cargo test -p restsend-desktop
```

38 unit tests cover model transitions (accounts, sync merge, selection,
forwarding helpers, search, preferences, files, voice, image/voice queueing),
i18n catalogue, theme palettes, WAV/resampling, backend conversions, previews
and persistence. UI flows above were exercised manually against the live
server; there is no automated end-to-end network test suite yet, and no
`llvm-cov` percentage report is produced.

## How Agents can plug in

The desktop does not embed a model runtime. There are three integration paths,
in increasing order of required backend work:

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
   assert the Agent actor type, accept run/event subscriptions, issue
   run-scoped approvals bound to a user, and store task/artifact refs. Then the
   existing work-card and approval-card UI can be driven by real runs instead
   of demo data. See §8 of [`plan.md`](./plan.md).

## Known limitations

- **Tokens are not in the OS keychain yet**; real account tokens are saved in
  `<data>/session.json` with `0600` permissions on Unix.
- **Avatars are initials only.** Server avatar URLs are parsed for conversation
  icon metadata in the wire format but not downloaded/rendered yet.
- **True multi-user reactions** need the server-side merge/patch endpoint
  described in the plan; current backend only permits the author to update
  `extra`.
- **Agent collaboration is not wired to real runs.** The run/approval/artifact
  cards in the demo workspace are a UI foundation plus the integration path
  above.
- **Full-text search is local**: names, conversation previews, loaded/cached
  messages (global search) and visible messages (in-chat search). Searching
  history not yet loaded requires opening the chat; the core
  `search_chat_log` API is still a stub.
- **Group management** is best-effort over the versioned server API; rename,
  notices and join-request handling are not exposed in the UI yet. Existing
  group names require opening the chat once when the server only returns
  fallback names in conversation pages.
- **No system notifications/tray/global shortcuts yet**, and the mac/Windows
  builds are unsigned preview artifacts.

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
`sha1_smol`, so no OpenSSL/SQLite/MinGW runtime DLL is required. The only DLL
imports are Windows system libraries. Pushing a `v*` or `desktop-v*` tag runs
`.github/workflows/release.yml`, which builds and attaches:

- `restsend-server-linux-x64.tar.gz` (server + `static/` + `js/`)
- `restsend-server-windows-x64.zip` (server exe + `static/` + `js/`)
- `restsend-desktop-windows-x64-gnu.exe` (static GNU build)
- `restsend-desktop-macos-arm64.zip` (ad-hoc signed `.app` bundle; arm64)

## Layout

```text
src/main.rs      entry point / window options
src/app.rs       CPUI view, event handling and custom painting
src/model.rs     pure domain model, demo seed, state transitions
src/backend.rs   Tokio service bridge around restsend-sdk (`Client` per account)
src/audio.rs     CPAL capture/playback and WAV helpers
src/platform.rs  data directories and session persistence
src/theme.rs     palette and CPUI theme construction
src/i18n.rs      zh-CN / en-US string catalogue
```
