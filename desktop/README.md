# RestSend Desktop

Native Rust desktop client built with [CPUI](https://cpui.io) 0.4.3. The visual
concept is in [`ui-concept.html`](./ui-concept.html); the longer development
plan is in [`plan.md`](./plan.md).

![RestSend Desktop — light](screenshots/light.png)

![RestSend Desktop — dark, English](screenshots/dark.png)

The screenshots are captured from the native CPUI app, not the HTML mock-up.

## Run

```bash
# From the repository root
cargo run -p restsend-desktop
```

The app starts with two built-in demo accounts so the multi-account rail, work
cards and Agent approval flow are visible without a server. Real RestSend
accounts are added with the **+** button in the account rail:

1. Server URL (for example `http://127.0.0.1:18080`)
2. Email / account
3. Password **or** a login token (token takes precedence when present)

Real accounts stay connected in parallel with the demo accounts and with each
other; switching is done from the rail or with `Ctrl/Cmd+1…9`.

## What is implemented

| Area | Status |
|---|---|
| CPUI native UI matching the concept: account rail, chat list, timeline, context panel, work cards, composer | Done |
| Languages: 简体中文 / English (live switch in Settings) | Done |
| Themes: light / dark (rail toggle or Settings) | Done |
| Multi-account: simultaneous sessions, switch, per-account active chat/draft/unread, persistence across restarts | Done |
| RestSend login (`services::auth`), WebSocket connect, conversation sync, history fetch on open, incoming/outgoing text, read/typing hooks, topic info lookup | Done |
| Quote replies (`reply_id`), recall (`do_recall`), message reactions via `update.extra` (author-only on real accounts, full demo interaction) | Done |
| Image send: file picker → local decode/preview → `do_send_image`; remote image messages render a placeholder | Done / remote download limited |
| Voice: microphone → mono 16 kHz WAV (60 s cap) → `do_send_voice`; WAV playback through CPAL; demo voice notes simulate progress | Done (hardware not covered by automated tests) |
| Groups: group chats sync and render; create a group from the compose icon in the list header for real accounts (name + at least two member account ids) | Basic; full admin/member management not yet exposed |
| Agent work layer: run/approval/artifact cards, context panel, account-scoped approval decisions, demo voice/artifacts | Demo/UI foundation; trusted server-side approvals and live Agent protocol are future work |
| Tests | 35 unit tests (`cargo test -p restsend-desktop`) covering model transitions, i18n catalogue, theme palettes, WAV/resampling helpers, backend conversion helpers, UI preview helpers and persistence |

## Known limitations

- **Tokens are not in the OS keychain yet.** Real account credentials are saved
  in `<data>/session.json` with `0600` permissions (see `platform.rs`). This is a
  deliberate first-step shortcut and must be replaced before production.
- **Multi-user reactions require backend work.** The current backend allows
  `update.extra` only from the message author and replaces the whole map. The
  UI therefore allows full reactions on demo messages and only on your own
  messages for real accounts.
- **Remote image/voice attachments are not downloaded into rich bubbles yet.**
  History conversion creates image/voice cards with unavailable/remote
  placeholders; files you send locally render/play. The message envelope leaves
  room for this next step.
- **Agent protocol is client-side only.** Demo accounts exercise the full
  approval flow and task panel. Real Agents need the server-verified actor,
  run/approval and audit contract described in `plan.md`.
- **Group administration** (members, admins, owner transfer, join requests,
  notices) is designed for but not wired to UI actions yet; group creation and
  synchronization work.
- **Voice hardware paths** (microphone permission prompts, Bluetooth/device
  changes) need a manual matrix on each OS; the WAV codec and helpers are tested.
- Full-text history search remains out of scope.

## Windows x64 (GNU, static — no third-party DLLs)

CI builds `restsend-desktop.exe` on Linux with `x86_64-pc-windows-gnu`; see
`.github/workflows/desktop-windows.yml`. The same build locally:

```bash
# Ubuntu: sudo apt-get install gcc-mingw-w64-x86-64 binutils-mingw-w64-x86-64
rustup target add x86_64-pc-windows-gnu

RUSTFLAGS="-C target-feature=+crt-static -C link-arg=-static" \
CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc \
cargo build --release -p restsend-desktop --target x86_64-pc-windows-gnu

x86_64-w64-mingw32-objdump -p \
  target/x86_64-pc-windows-gnu/release/restsend-desktop.exe | grep "DLL Name"
```

The static flags link the CRT, libgcc and winpthread statically. On Windows,
TLS uses SChannel via `native-tls`, and WebSocket hashing uses `sha1_smol`, so
there is no OpenSSL/SQLite runtime DLL to ship. The only DLL imports are
Windows system libraries (`kernel32.dll`, `user32.dll`, `shell32.dll`, ...).
The workflow uploads the exe as an artifact and also attaches it to a GitHub
Release for `desktop-v*` tags.

## Test

```bash
cargo test -p restsend-desktop
```

The tests are pure/deterministic and need no display server or audio device.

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
