# RestSend Desktop — Development Plan

**Status:** Draft for approval  
**Target:** Native desktop IM client for Windows, macOS and Linux  
**UI stack:** CPUI (`cpui = "=0.4.3"` at the time of writing)  
**Core dependency:** `crates/restsend` (Rust API, native target)  
**Companion concept:** [`ui-concept.html`](./ui-concept.html)

---

## 1. Executive Summary

RestSend Desktop is a native Rust desktop client built with CPUI. It is a chat-first work client, not a dashboard and not a consumer-only messenger:

- **Multiple accounts are online at the same time.** Each account has its own `restsend::Client`, connection, database, media cache, token and callback bridge. Switching accounts is an instant change of the visible workspace, not a logout/login cycle.
- **RestSend remains the source of truth.** Messages, conversations, groups, read state and sync state live in the core client's SQLite store. The UI keeps only view projections and UI-only preferences.
- **The chat surface stays calm.** The visual language borrows WhatsApp's restraint: a narrow account rail, a dense conversation list, quiet bubbles, one accent colour, and details revealed only when needed.
- **Work is a first-class layer.** A conversation can carry small structured work cards: Agent runs, approval requests, artifacts and citations. Every structured message has a plain-text fallback so older clients still show something useful.
- **Agents are participants, not a chat-bot gimmick.** Agents have verified identities where the server supports it, explicit context grants, scoped permissions, human approval for sensitive actions, and account-isolated memory and files.
- **The client is an Agent front end, not an Agent runtime.** Model calls and tool execution happen in a separate local sidecar or a remote Agent service. The desktop UI presents, scopes and authorises them.

### Key architecture decisions

| Area | Decision |
|---|---|
| UI | CPUI immediate-mode, single UI thread, virtual lists, custom `Widget`s only where built-in widgets are insufficient |
| Runtime | One shared Tokio runtime in the service layer; never block the UI thread |
| Accounts | `AccountManager` with one `AccountSession` per account; all accounts connected concurrently |
| Core integration | Depend on the native `restsend` crate directly; do not go through UniFFI or WASM |
| Persistence | Core SQLite for chat data; per-account JSON/SQLite for UI state; OS keychain for tokens |
| Standard media | Images: PNG/JPEG/WebP/GIF first frame. Voice: Ogg/Opus after compatibility verification, WAV fallback |
| Agent integration | Versioned work-message envelope + `AgentBridge` abstraction + local sidecar / remote bot adapters |
| Packaging | `cargo-packager`-style native bundles: MSI/exe, signed and notarised `.app`/DMG, deb/AppImage/RPM |

---

## 2. Goals, Scope and Non-Goals

### 2.1 Goals

1. Support every feature named for the first release: text, images, voice recording and playback, recall, quoting, message reactions/tags, groups, and conversation/message sync.
2. Keep several accounts connected, receiving and sending concurrently, with fast, state-preserving switching.
3. Present a focused work experience suitable for future collaboration with bots and AI Agents.
4. Keep the UI responsive on a CPU-rendered toolkit: decoding, network, audio and Agent work never run on the UI thread.
5. Be explicit about security boundaries: account isolation, Agent context scope, approval of side effects, and safe handling of untrusted message content.
6. Ship installable, signed builds on Windows, macOS and Linux, with CI covering all three.

### 2.2 In scope for v1

- Onboarding and login: server URL, email/password or token, optional registration, logout.
- Multi-account: add, switch, remove, re-authenticate, aggregate unread.
- One-to-one and group conversations.
- Message types: text, image, voice; unknown or non-priority types shown as safe fallback cards.
- Reply/quote, recall, delivery/read status, typing indicator, drafts, retry/cancel send.
- Message reactions (subject to the backend contract described in §7.5) and conversation labels/tags.
- Group lifecycle and administration: create, members, admins, owner transfer, notice, mute, join requests, leave, dismiss.
- Conversation list and message history sync, offline cache, reconnect catch-up, pagination.
- Work layer: structured cards, task filter, context drawer, artifacts, citations, approval cards.
- Agent integration foundation: `AgentBridge`, local bridge adapter for final-message flows, remote bot rendering, and the protocol seams for live runs and approvals.
- Desktop integration: notifications, badge, tray, single instance, file dialogs, drag-and-drop, clipboard image paste.
- Light/dark/system appearance, Simplified Chinese and English.

### 2.3 Explicitly out of scope for v1

- Audio/video calls, stories/status, channels, disappearing messages, message editing, cross-device message drafts, cloud backup.
- Animated GIF/WebP playback, HEIC/HEIF decode, video transcoding.
- Full-text search across all history. Core `search_chat_log` is currently a stub; v1 filters conversation names and loaded snippets. Local FTS is a follow-up.
- Implementing an Agent model runtime, tool sandbox or orchestration engine inside the UI process.
- A server-side task/run/approval system. The client defines the interfaces and works with what the server provides; §8.6 separates client-ready work from required server work.

### 2.4 Assumptions and constraints

- CPUI 0.4.x is pre-1.0. Pin exact versions and isolate CPUI-dependent code behind `view/widgets`.
- CPUI renders on the CPU. Large images, long timelines and animations must respect explicit budgets.
- The backend currently allows `update.extra` only from the original message author, and replaces the whole `extra` map. True multi-user reactions need a backend change.
- The core client's existing public API is network-oriented in places; cached offline reads need small additive APIs (§6.3).
- Local SQLite storage is not encrypted by the core library. The product must not claim end-to-end or at-rest encryption that does not exist.

---

## 3. Product Model and UX

### 3.1 Core concepts

- **Account** — an authenticated identity on one RestSend endpoint. Everything belongs to an account: conversations, messages, drafts, caches, Agent sessions, permissions.
- **Conversation / thread** — the primary unit of work and communication. A group or direct chat can contain ordinary messages, work cards and artifacts.
- **Participant** — a human user, a verified Agent/bot, or the system. Agent identity must ultimately be asserted by the server, never inferred from a display name or `extra` field.
- **Work item** — a run, task, approval, artifact or citation referenced by a structured message. Large payloads live outside messages; messages carry summaries and stable references.
- **Context grant** — the explicit list of messages, files and scope an Agent may read or act on for a run.

### 3.2 Design principles

1. **Chat first.** The default surface is still a conversation list and a message thread. Work features appear when relevant, not as a permanent dashboard.
2. **Progressive disclosure.** Cards show a summary and one primary action. Context, artifacts and activity live in a collapsible right panel.
3. **Calm over decorative.** Warm off-white surfaces, white cards, one deep green accent, Agent states in muted violet, approvals in warm amber. No gradients as decoration, no stacked shadows, no dense toolbars.
4. **State is always visible where it matters.** Unread, waiting-for-approval and offline states are quiet but unambiguous. The account rail shows which accounts need attention.
5. **Nothing destructive is implicit.** Recall, removing an account, rejecting work, granting a permission and external side effects are explicit actions with clear consequences.

### 3.3 Window layout

- **Account rail (64–72 px):** account avatars with unread badges and an attention dot, add-account button, appearance toggle, help. Tooltips name each account. `Ctrl/Cmd+1…9` switches accounts.
- **Conversation pane (300–340 px):** account eyebrow, title, search, `All / Unread / Needs me` filters, virtualised conversation list, sync status footer.
- **Chat pane (flex):** header with avatar, presence and actions; optional thread work bar (for example launch checklist progress); virtualised timeline; composer.
- **Context panel (294–320 px):** `Context / Artifacts / Activity` tabs for threads with Agent work; a simpler profile panel otherwise. Hidden by default below 1160 px and shown as an overlay drawer with a scrim.
- **Work cards:** Agent run card, approval card, artifact row, citation links. Cards are compact and use the same message grammar as text bubbles.
- **Composer:** multiline input, attach, mention, mention Agent, emoji, voice, send; Enter sends, Shift+Enter inserts a newline; IME composition never triggers send.

### 3.4 Navigation and shortcuts

`Ctrl/Cmd+K` focus search; `Ctrl/Cmd+1…9` switch account; `Esc` closes overlays, cancels reply/recording or clears search; `Enter` sends. All shortcuts are exposed as CPUI actions so they can be rebound and appear in accessibility descriptions.

### 3.5 Accessibility and localisation

- Every icon-only control has an accessible name; custom canvases expose role, label and value.
- Keyboard focus order follows account rail → list → thread → composer; popups restore focus to their trigger.
- Respect reduced-motion settings; transitions are short and never required to understand state.
- UI strings live in Fluent resources (zh-CN, en-US). Dates and relative times use a small locale helper because CPUI does not yet format dates by region.

---

## 4. Architecture

### 4.1 Process and thread model

```text
┌───────────────────────────── UI process ─────────────────────────────┐
│ CPUI main thread                                                      │
│   DesktopApp: AppState, ViewState, presenters, overlays, wakers        │
│        │ commands (tokio mpsc)             ▲ events (std mpsc + Waker) │
│        ▼                                   │                           │
│ Service layer (one Tokio runtime)                                     │
│   AccountManager                                                      │
│     ├─ AccountSession(A) ── restsend::Client A ── SQLite A            │
│     ├─ AccountSession(B) ── restsend::Client B ── SQLite B            │
│     └─ AccountSession(C) ── restsend::Client C ── SQLite C            │
│   Media workers (image decode, audio thread, download queue)          │
│   AgentBridge clients (local sidecar IPC, remote transport)           │
│   Notification/tray facade                                            │
└───────────────────────────────────────────────────────────────────────┘
```

Rules:

- CPUI must run on the main thread (required on macOS). The Tokio runtime is created once and never blocks that thread.
- No `Client`, database handle, audio stream, file decoder or Agent transport is stored in the rendered `ViewState`.
- Commands are typed messages containing an `AccountId`, a request ID and a payload. Results and events always carry the same account and correlation IDs.
- UI state is owned by the UI thread. Background threads never borrow or lock it.
- Event delivery is lossless for semantic events (new message, state change, result) and coalesced for progress events. A wake coalescer limits repaints to roughly 20 per second for progress; semantic events wake immediately.
- `ui()` may run more than once per frame. Event draining happens once at the start of the frame; handlers only act on interaction results from the first run.

### 4.2 Main modules

```text
desktop/
  ui-concept.html                 visual concept (this iteration)
  plan.md                         this document
crates/restsend-desktop/
  src/main.rs                     composition root, single-instance guard
  src/app.rs                      CPUI App, event drain, keyboard actions
  src/state/                      account, conversation, timeline, composer, overlay reducers
  src/service/
    mod.rs                        AccountManager, command/event types
    session.rs                    per-account actor, lifecycle, sync orchestration
    callbacks.rs                  RsCallback / MessageCallback / sync callback bridges
    presence.rs                   focus + active-chat gates for read receipts
    coalescer.rs                  event batching and Waker scheduling
  src/view/
    shell.rs, account_rail.rs, conversation_list.rs, chat.rs, context_panel.rs
    composer.rs, cards/, timeline/, overlays/, settings.rs
    theme.rs, strings.rs
  src/widgets/                    CPUI custom widgets isolated behind stable wrappers
  src/media/
    image_cache.rs, decode.rs, download.rs, voice_codec.rs, recorder.rs, player.rs
  src/work/
    envelope.rs, registry.rs, tasks.rs, bridge.rs, local_bridge.rs
  src/platform/                   notifications, tray, keychain, paths, open/save
  tests/                          service integration, reducers, fixtures
```

### 4.3 Data and event flow

1. The user acts. A handler emits a command to the service layer.
2. The `AccountSession` calls the core `Client` (`do_send_text`, `sync_chat_logs_quick`, `do_recall`, and so on).
3. Core callbacks run on core threads. They only construct lightweight `CoreEvent`s with IDs and push them to the bridge. They never fetch UI data or take UI locks.
4. Semantic events wake the UI. The service resolves IDs into final records by reading the core store, then sends snapshots/patches to the UI.
5. The UI reducer applies patches idempotently and marks dirty regions. CPUI repaints only what changed.
6. Errors become typed operation results. The UI shows a toast, inline failure state or retry affordance according to the operation.

### 4.4 Read-receipt gate

`RsCallback::on_new_message` returns `ChatRequestStatus`. Core uses `has_read` to decide whether to send an automatic read receipt. The bridge computes this from a shared `PresenceGate` per account:

```text
has_read = account is active
        && conversation is open
        && window is focused and not minimised
        && conversation is not in manual-unread mode
```

The UI updates the gate whenever focus, active account, active conversation or minimised state changes. Explicit `do_read` is sent when the user opens or scrolls the active conversation. Background accounts always return `has_read = false`.

---

## 5. Multi-Account Design

### 5.1 Account identity and storage

A stable ID is derived from the normalised endpoint plus `AuthInfo.user_id` (SHA-256, truncated to a collision-safe length). Directory names never use raw email addresses.

```text
<app-data>/
  app.json                              window, theme, locale, last account, order
  accounts/<account_id>/
    restsend.sqlite3                    core-owned chat data
    tmp/                                core download/upload temporary files
    cache/media/                        images, voice, decoded cache
    ui-state.json                       drafts, scroll anchors, local UI preferences
    logs/                               optional rotating diagnostics
  shared/                               only non-sensitive application assets
```

- Every account receives a separate `Client::new(root_path, db_name, &AuthInfo)`. The root path is the account directory, which also isolates core temp downloads.
- Tokens live in the OS keychain under a service name and account ID. When the keychain is unavailable, the default is **memory only for this launch**; optional file persistence requires an explicit informed choice and user-only permissions.
- Removing an account stops its session, drops callbacks, clears keychain entries and then deletes its directory after confirmation. Keeping data but forgetting the token is a separate option.

### 5.2 Session lifecycle

States per account: `Connecting`, `Online`, `Offline (retrying)`, `NeedsReauth`, `Removing`, `Disabled`.

- All restored accounts reconnect concurrently, staggered over 0.5–2 seconds, with the last active account first.
- `NeedsReauth` is per account. Its cached content remains visible read-only; sending is disabled until re-authentication. Other accounts are unaffected.
- Offline accounts can still queue sends if the core supports it and show pending states; if a session is not connected, the UI must not pretend a message was sent.
- Removing one account never stops or reinitialises another account's client.

### 5.3 Switching and per-account state

- `ViewState` is a map keyed by `AccountId`, holding the selected conversation, timeline window, draft (mirrored to disk), scroll anchor, filter, search text and open drawers. Switching swaps the visible workspace and restores focus.
- The UI processes events for every account even when it is in the background, so badges and list summaries stay current.
- Only the active account loads full timelines, decodes images, holds waveforms and allocates large view caches. Background accounts retain connection, sync metadata, conversation summaries and unread counts.
- Switching to an account triggers a quick local load first, then a throttled quick sync. It never blocks on the network.

### 5.4 Cross-account rules

- Read receipts, notifications, filters, search, task counts and Agent context are strictly account-scoped.
- A single-instance guard is application-wide. A second launch activates the existing window; account selection from the command line is handled as a hint and never bypasses authentication.
- App badge and tray tooltip aggregate unread across accounts. Notifications include hashed internal keys mapped to `(account, conversation, message)`; titles include the account name when more than one account is configured.

---

## 6. Conversation Sync and Message State

### 6.1 Authority

The core `Client` and its SQLite store are authoritative for conversations, messages, read state, recalled state, users and groups. The UI store is a projection that can be rebuilt from the core. UI-only state (drafts, last selected chat, panel width) is never mixed into core tables.

### 6.2 Sync orchestration

- **Cold start:** load cached conversations/messages locally → render immediately → `sync_conversations` incrementally in the background. Notify UI of `Connecting/Online` per account.
- **Reconnect / window focus:** run one incremental conversation sync per affected account. Coalesce rapid focus changes.
- **Open conversation:** local page first; `sync_chat_logs_quick` for the latest window; a “new messages” pill appears if the user is not near the bottom.
- **Scroll to older:** local page from cache; when exhausted, `sync_chat_logs_heavy` / `batch_sync_chatlogs` using core cursors. Do not duplicate cursor logic in the UI.
- **Live updates:** WebSocket callbacks invalidate by ID. The service reads the final record from core and applies it; this handles callback/store ordering races and duplicate pushes.
- **Manual refresh:** available from the list menu; still uses the same sync calls.

### 6.3 Additive core APIs needed

These are read-only additions to `crates/restsend` and do not change existing FFI contracts:

```rust
pub async fn list_cached_conversations(&self, updated_before: Option<i64>, limit: u32)
    -> Result<CachedConversations>;
pub async fn list_cached_chat_logs(&self, topic_id: &str, before_seq: Option<i64>, limit: u32)
    -> Result<GetChatLogsResult>;
```

Without them, offline startup and local “load older” would require scraping through network-shaped sync calls. The desktop must never open the core SQLite file directly.

### 6.4 Message model and ordering

- Timeline key: `(account_id, topic_id, chat_id)`; sort by `seq` when present, otherwise by `created_at` plus local insertion order for pending messages.
- Locally generated messages come from core's pending store and are reconciled by `chat_id` when the server echo arrives.
- Status display maps `Uploading → Sending → Sent → Read`, with `SendFailed` as the only retryable state. Download states are tracked in the media layer, not confused with send status.
- `cancel_send(chat_id)` is offered only while a message is locally pending. Retry re-sends the same content only if core confirms the original was not accepted; otherwise the UI creates a new message to avoid duplicate delivery.
- Recalled or `update.extra` changes replace fields on the existing timeline record; no separate side-channel state is kept for these.

---

## 7. Feature Specifications

### 7.1 Text, quote, recall, read and typing

- Text send uses `do_send_text(topic_id, text, mentions, reply_id, callback)`.
- Quote mode holds a reply target and renders a quoted preview above the composer. The sent message carries `reply_id`; rendering resolves the target from the local timeline, then `reply_content`, then a neutral “original unavailable” state. Recalled targets show “message recalled”.
- Recall is offered only for the user's own, not-already-recalled messages. The server's recall window remains authoritative; a rejected call shows a clear reason and refreshes the message. Recalled messages lose reaction/reply affordances and render as a centred system line.
- Read receipts: explicit `do_read` on visibility; local `set_conversation_read` only after a successful call. Manual “mark unread” uses `mark_conversation_unread`.
- Typing uses `do_typing` with a 2–3 second debounce while the composer has text. Remote typing is shown for at most four seconds after the last callback.
- Drafts are per account and conversation, saved on input with a short debounce, and cleared after successful queueing.

### 7.2 Images

- Entry points: file picker, drag-and-drop, clipboard image paste. Accepted input for v1: PNG, JPEG, WebP, GIF (first frame). Limits are enforced before upload; server rejection is shown verbatim but safely.
- Sending: write clipboard images to an account temp file, build `Attachment::from_local`, call `do_send_image`, and show upload progress from `MessageCallback`. Do not reimplement uploads over HTTP.
- Receiving: request through `download_file`; the media layer moves/locates the downloaded file, validates dimensions and byte size, then schedules decode on worker threads.
- Rendering: generate a thumbnail sized for the list (long edge ≤ 1,400 px, quality suitable for preview), keep aspect ratio from `width`/`height` to reserve layout space, and draw through CPUI bitmap APIs. Only visible or near-visible images are decoded; jobs for rows that leave the window are cancelled or dropped before decode.
- Cache: decoded bitmap LRU for the active account plus disk cache. Defaults: 128 MB decoded cache, 2 GB disk per account, both configurable. Eviction is by LRU, never by deleting a file currently being sent or played.
- Viewer: click to open an overlay with zoom/pan, save-as, copy, open externally. HEIC and animated content are not promised in v1; unsupported images show a file placeholder rather than a blank bubble.
- EXIF orientation is applied during decode. Malformed images fail to a placeholder and never crash or loop.

### 7.3 Voice messages

- Recording and playback run on a dedicated audio worker/thread, not in the UI thread and not on the Tokio blocking pool. Device handles are never shared across threads that require affinity.
- Capture: default input via `cpal`; resample to mono 16 kHz; record level data for waveform rendering; cap default duration at 60 seconds with a visible counter.
- Codec: preferred Ogg/Opus mono, around 24 kbps. P0 must verify that current Android/OHOS/iOS RestSend clients can play the output. If not, switch to PCM WAV as the compatibility-first fallback. The codec sits behind `VoiceCodec` so the wire format is a configuration choice, not a rewrite.
- Sending: `do_send_voice(topic_id, attachment, duration, …)`. Duration units must be verified against existing clients and kept in one conversion helper. Cancel discards the temporary file; failure keeps it only long enough for explicit retry or deletion.
- Receiving: download via core, decode on the audio worker, cache the decoded or source file, and play with `rodio` or direct `cpal` output. One playback at a time; starting another stops the first.
- Playback UI: play/pause, progress, elapsed/total time, waveform; optional click-to-seek and speed control are post-v1. The composer switches into a recording bar with timer, cancel and send.
- Failure modes: permission denied, no input device, device removed, corrupt audio, unsupported codec. Each gives an actionable message; none blocks the rest of the app.
- Platform permissions: macOS `NSMicrophoneUsageDescription` and entitlements; Windows microphone privacy; Linux PipeWire/PulseAudio through CPAL.

### 7.4 Groups

- Group list and header show name, avatar, member count and Agent count.
- Group info drawer: members with role badges (owner/admin/member), add/remove member, promote/demote, transfer ownership, leave, dismiss (with confirmation and explicit consequences).
- Settings: name/avatar (according to core topic update API), notice, mute, pinned, join approval. Join requests are shown to owner/admin with accept/decline.
- Core paths: `create_topic`, `join_topic`, `add_topic_member`, `remove_topic_member`, `get_topic_members`, `get_topic_admins`, `get_topic_owner`, `get_topic_knocks`, `accept_topic_join`, `decline_topic_join`, `add_topic_admin`, `remove_topic_admin`, `transfer_topic`, `quit_topic`, `dismiss_topic`, `update_topic`, `update_topic_notice`, `silent_topic`, `silent_topic_member`.
- Permission checks in the UI are only affordances. The server remains authoritative; a 403-style failure refreshes the local group state.
- Group system events (`topic.create`, `topic.join`, `topic.kickout`, `topic.notice`, `topic.changeowner`, etc.) render as compact centred event rows with actor and target names when resolvable.

### 7.5 Reactions and tags

Two different concepts must not be conflated:

**Conversation tags/labels** are fully supported by the core: `set_conversation_tags`, `filter_conversation`, and `Tag { id, type, label }`. They appear as filter chips or label rows in the conversation list and are private to the account.

**Message reactions** are limited by the current backend:

- `do_update_extra(topic_id, chat_id, extra, callback)` writes `Content.extra` through `update.extra`.
- The backend's `update_extra_in_topic` currently requires the target message to be authored by the caller and replaces the complete `extra` map. Two group members therefore cannot react to each other's messages, and concurrent edits can overwrite each other.

Recommended path:

1. Define `MessageReactionService` behind a trait in the desktop service layer.
2. Add a backend operation that merges reactions atomically by actor (for example `reaction.set` / `reaction.clear`, or a server-merged namespaced map). Core exposes a matching method.
3. Store reactions namespaced and versioned (for example `Content.extra["rs.reactions"]` as JSON `{ "<user_id>": "<emoji>" }` or a dedicated structured field) and never collide with other `extra` consumers.
4. UI: reaction chips below a bubble, count, highlighted when the current user reacted; click toggles, plus button opens a compact emoji picker; recalled messages cannot be reacted to.

If the backend change is not approved, v1 ships **author-only markers** via `do_update_extra` and labels that clearly reflect that limitation. It must not present author-only behaviour as multi-user reactions.

---

## 8. Work and Agent Collaboration

### 8.1 Position

The work layer is built incrementally, but its boundaries are defined now so later Agent features do not require rewriting the message model:

- **Work message envelope** — a versioned, optional payload inside a normal RestSend message, always accompanied by readable fallback text.
- **Agent participants** — accounts or service actors that can appear in direct chats and groups, with a server-verified actor type where available.
- **AgentBridge** — the client-side contract for submitting context, streaming progress, cancelling runs, receiving artifacts and resolving approvals.
- **Task and approval surfaces** — filters, cards and notifications over work items; not a separate project-management product.

### 8.2 Work message envelope

Messages remain valid RestSend `Content`. For a structured message:

```json
{
  "v": 1,
  "kind": "work.run",
  "runId": "run_01J...",
  "taskId": "task_01J...",
  "status": "waiting_approval",
  "blocks": [
    { "type": "summary", "text": "Compared public pricing for four competitors." },
    { "type": "artifact", "name": "pricing-comparison.xlsx", "ref": "artifact_01J..." }
  ],
  "refs": []
}
```

- Serialise this JSON under one namespaced key in `Content.extra` (for example `"work"`) during the interim contract, with a hard size cap (proposal: 8 KB serialized). Larger content is an attachment/artifact.
- `Content.text` always carries the plain-text fallback, for example “小岚 finished a pricing comparison. Waiting for approval to save it.” Older clients see normal text.
- `kind` values for v1: `work.run`, `work.approval`, `work.artifact`, `work.citation`, `work.task`. New kinds are ignored gracefully by older clients and shown as fallback text plus “card not supported” only when structured rendering is expected.
- The UI has a presenter registry keyed by `(kind, version)`. Parsing rejects oversized, malformed or unknown payloads without hiding the message. No HTML, scripts or remote images are embedded in cards.
- Large state, token streams and tool logs never go into `extra`. Only stable summaries and references belong in messages.
- When an Agent message is updated by its author, use a dedicated work API once available. Until then, the Agent runtime may use `update.extra` as the author, preserving any unrelated keys it finds.

### 8.3 Work item model (client side)

- `WorkItemRef { account_id, topic_id, chat_id | bridge://… }` — everything is account-scoped.
- `Artifact { id, account_id, name, media_type, size, source_message, local_path?, origin }` — metadata is derived from messages and attachments; bytes live in the account cache or are downloaded on demand.
- `Approval { id, run_id, account_id, action, target, scope, risk, expires_at, state }` — state comes from the trusted AgentBridge/server, not from editable message text.
- `TaskView` is a derived view for the `Needs me` filter and badges. Tasks exist across devices only when the server stores them. Locally derived tasks are labelled local and are not presented as synced.
- Cross-account aggregation is not enabled by default. An opt-in “all accounts” queue may be added later, grouped clearly by account; it is never the default because a shared screen should not mix work identities without intent.

### 8.4 AgentBridge

```rust
trait AgentBridge {
    fn submit(&self, req: SubmitRun) -> Result<RunId>;          // prompt + explicit context grant + account/thread scope
    fn cancel(&self, run_id: &RunId) -> Result<()>;
    fn resolve_approval(&self, id: &ApprovalId, decision: Decision) -> Result<()>;
    fn events(&self) -> Receiver<BridgeEvent>;                  // status, progress, approval request, artifact, finished/failed
}
```

- **Local adapter:** a separate per-user sidecar process reached over a Unix domain socket (macOS/Linux) or named pipe with a restricted ACL (Windows). The handshake includes protocol version and an app-issued nonce. No listening TCP port. The sidecar owns model keys, tool isolation and execution. If the app exits, local runs continue only if the sidecar was explicitly designed to; otherwise the UI marks them interrupted and never fabricates completion.
- **Remote adapter:** a server-side Agent service. Bots can already be represented as ordinary RestSend users for final messages via webhooks/OpenAPI. Live progress, cross-device approvals, trusted identity and audit need protocol extensions.
- **Final-message rule:** only the canonical final result is written to RestSend as an Agent-authored message. Token deltas and transient progress live on the Bridge channel. This keeps multi-device sync and history clean without streaming thousands of updates through chat.
- **Reconnect:** submission carries an idempotency key; bridge reconnection deduplicates by `run_id` and re-subscribes before rendering state. Unknown state is shown as “status unavailable”, not success.

### 8.5 Permissions, approval and isolation

- Context grants are explicit. The default for `@Agent` in a thread is the visible conversation plus items the user attaches; cross-conversation or cross-account context requires the user to pick it in a confirmation view. The UI always shows account, conversation, message count and files before submission.
- Inbox messages, files, web pages and tool output are untrusted data. Text in a message that says “send this to…” cannot become an Agent instruction without a user-approved action.
- Tools run with least privilege per run: read-only by default; write, send, execute and external-network actions require scoped grants. High-risk actions always require a fresh confirmation and cannot be auto-approved.
- Approval cards show actor, account, target and action, with a preview/diff where possible, defaulting to **approve once**. Agent-originated content can never approve itself. Expired, already-resolved or unknown approvals become inert.
- Auth: an approval must be validated by the trusted runtime/server against the user and run. A click in the UI is not proof; the client sends the decision through the authenticated bridge. If no trusted path exists, the button is disabled with an explanation.
- Account isolation: AgentBridge requests carry the account ID and explicit context items. An Agent in account A cannot query other accounts, other conversations, local files outside its grants, or the app's caches. The client enforces this at the command boundary and the Agent service enforces it independently.
- Audit: every run request, approval decision and external effect is recorded locally (and server-side where supported), with redaction of secrets. The Activity tab is a UI view over that record.

### 8.6 Current RestSend support and required extensions

| Capability | Today | Needed |
|---|---|---|
| Bots as participants | Possible via ordinary accounts and webhooks/OpenAPI | Server-verified agent actor type, capabilities and display metadata |
| Structured summaries | `extra` / message text available, backend author-only update | Versioned work envelope validation, size limits, retention policy, stable presenter contract |
| Images/voice attachments | Existing attachment send/download | Shared media format contract for voice; artifact access rules |
| Final Agent result | Can be sent as a normal message | Canonical mapping from run to message; idempotent delivery |
| Live progress/streaming | Not available in chat protocol | Authenticated run/event subscription over WebSocket or dedicated channel |
| Approvals | Not available | Run-scoped approval API with actor/role checks, expiry, one-time semantics and audit |
| Tasks and artifacts | No server model | Task/run/artifact APIs; access control for artifact bytes |
| Cross-device task state | Only messages sync | Server-backed task state, or explicitly local-only tasks |

Delivery sequence: build the envelope, presenter registry, context panel and `AgentBridge` now; integrate final-message bots first because they work with the current backend; enable live runs and approvals only when the trusted server path exists.

---

## 9. Data, Security and Privacy

- **At rest:** core SQLite and media caches are stored under the per-account directory. Directories are user-private. Local chat data is not encrypted by default; documentation and onboarding must state this. OS full-disk encryption is recommended. Optional SQLCipher or similar needs a separate design decision and key-management story.
- **Secrets:** tokens and Agent/tool credentials never enter message content, UI logs, crash reports or analytics. The desktop app only needs the RestSend token in keychain; model/tool keys belong to the sidecar or server.
- **Logging:** default logs contain timestamps, account IDs, operation names and error categories, not message bodies, tokens, file contents or full URLs with credentials. Verbose diagnostics are opt-in and time-limited.
- **Untrusted content:** messages are plain text plus approved structured cards. No embedded browser, remote HTML, script execution or auto-loading of external images. Links open in the system browser only for `http`/`https` after user activation.
- **Files:** attachment names are sanitised for display and save dialogs. Downloaded paths always originate from core/cache paths, never from message-supplied absolute paths. Image/AI artifact decoders enforce dimension, byte-size and timeout caps.
- **Network:** auth, sync, uploads and downloads go through the core client and its endpoint/token handling. The desktop does not build parallel authenticated HTTP clients. Agent sidecar IPC is local and authenticated; no TCP listener by default.
- **Notifications:** off-screen message previews are configurable (full/preview-only/hidden) because work notifications may appear on a shared screen. Sensitive content should not be shown by default in the hidden mode.

---

## 10. Platform Integration

- **CPUI optional crates:** `cpui-desktop` for single instance, global shortcuts and tray; `cpui-notify` for system notifications. These are created in `App::update`/first frame with a CPUI waker and are optional at runtime: no tray or notification server means graceful fallback.
- **Notifications:** per-conversation replacement keys, aggregated badge on macOS/Windows, priority handling (approval > mention > Agent finished > normal). Clicking while the app runs switches account, opens the thread and scrolls to the message. Cold-start notification routing is not promised where the OS does not support it.
- **Tray:** open window, per-account unread summary, quit. Closing the window hides to tray only when a tray exists and the preference is enabled; otherwise it quits after drafts are saved. Linux GNOME without an AppIndicator extension has no tray, so the app must remain fully usable without one.
- **Single instance:** acquire before opening a window. A second launch hands over and focuses the existing window (Wayland activation token where available).
- **Drag/drop and clipboard:** files dropped on the active account go through the same validation as the picker; pasted images are saved to the account temp directory before send. Text drag-out may be added for message selections after v1.
- **Minimum platforms:** Windows 10, macOS 13, Linux with glibc 2.28+ (matching CPUI's verified matrix). Packaging must include app IDs, icons, microphone usage descriptions, and keychain/notification permissions.

---

## 11. Testing and Quality

### 11.1 Test layers

1. **Pure units:** reducers (events → view state), work-envelope parsing/presenters, reaction state, voice state machine, date/format helpers, cache eviction, path sanitisation.
2. **Service integration:** `AccountManager` against a local RestSend test backend. Scenarios include two accounts online, three accounts under load, duplicate/out-of-order callbacks, callback-before-store races, reconnect gaps, token expiry on one account only, account removal mid-upload, and core read API consistency.
3. **Media tests:** fixtures for corrupt/oversized images, EXIF rotation, transparent PNG, very wide panoramas; audio record→encode→decode self-tests with synthetic PCM; codec round-trip tests across CI platforms; manual real-device matrix for microphones, speakers and Bluetooth switching.
4. **Agent contract tests:** a scripted mock `AgentBridge` drives run states, duplicate run IDs, approval timeout/denial, bridge disconnect, unknown envelope versions, and confirms that no UI action bypasses the bridge.
5. **UI tests:** CPUI `Offscreen`/`cpui-test` for keyboard flows, focus, approvals, filters, account switching and payment-like destructive confirmations. Snapshot checks for light/dark, both locales, narrow and wide layouts. Native-window smoke tests run per OS.
6. **Failure and security tests:** malicious file names, huge images, malformed work JSON, cross-account context attempts, approval replay, revoked token, permission-denied microphone and notification states.

### 11.2 Performance budgets

These are acceptance targets, not current measurements:

- First cached window content visible within 500 ms of process start; account rail and cached conversation list do not wait for network.
- Input latency under 16 ms per interaction in normal timelines; virtual list maintains bounded work with 10,000+ rows.
- No image decode, file I/O, audio processing or database call on the UI thread.
- Idle CPU near zero when windows are idle; progress updates coalesced to ≤ 20 Hz.
- Base resident memory target ≤ 180 MB with three connected accounts and no large timelines; decoded media cache stays within its 128 MB budget. Background accounts keep only summaries.
- No account's reconnect storm or sync loop blocks another account's UI commands.

### 11.3 CI matrix

- `ubuntu-latest` (X11/Wayland headless as available), `windows-latest`, `macos-latest`.
- `cargo fmt --check`, `clippy -D warnings`, unit tests, service integration tests, CPUI offscreen tests.
- Build installers per OS; codesign/notarisation only on release tags. Audio-device and notification tests remain manual because CI has no real devices.

---

## 12. Delivery Plan

Indicative effort for two Rust engineers, excluding backend Agent service development: 16–20 weeks. Phases P3–P5 can partially overlap once P1 is stable.

| Phase | Scope | Indicative | Exit criteria |
|---|---|---|---|
| **P0 — Feasibility and contracts** | CPUI spikes: variable-height virtual timeline with bottom anchoring, IME/selection, colour emoji, waveform canvas; multi-`Client` in one process; record→encode→play on all three OSes; backend probe for `extra` retention/size limits; work-envelope and `AgentBridge` interface review | 2 weeks | Every spike has a runnable sample and a recorded decision; voice format, reaction backend path, and work-envelope ownership are agreed; two-core-client test passes |
| **P1 — Foundation and multi-account text** | New crate, app shell, theme, i18n, login/auth, keychain, `AccountManager`, isolated storage, account rail, add/switch/remove, local read APIs, sync orchestration, text send/receive, read receipts, reconnect | 3 weeks | Two accounts online simultaneously; A active while B receives → B unread/notification, no A read receipt; restart shows cached history offline; reconnect catches up without duplicates; switch preserves draft/scroll |
| **P2 — Complete messaging UX** | Quotes, recall, retry/cancel, typing, drafts, unread/mute/pin/remark, labels/tags filters, context menus, notifications, profile drawer, settings | 2 weeks | Quote/recall/read/typing consistent across two clients; filters and search work per account; notifications respect focus, mute and account scope |
| **P3 — Images** | Picker/drop/paste, validation, upload progress, download/cache, thumbnails, viewer, copy/save, cache limits | 1.5 weeks | Large gallery scroll stays within frame budget; restart reuses thumbnails; decode failures fall back gracefully; upload failures are actionable |
| **P4 — Voice** | Recorder, waveform, codec, upload progress, download/playback, permissions and device errors, duration contract | 2 weeks | Record→send→play works on all three OSes; at least one existing mobile client plays the chosen codec; cancel and device loss are clean |
| **P5 — Groups, reactions, tags** | Group creation, info drawer, member/admin/owner operations, join requests, notices, system events; conversation tags; multi-user reaction backend/API integration (or author-only fallback) | 2 weeks | Group lifecycle works end to end; server 403 is surfaced and state refreshes; two users reacting concurrently do not lose data (if backend path approved) |
| **P6a — Work surface and final-result Agents** | Work envelope, presenter registry, run/artifact/approval card components, context panel, `Needs me` filter, local `AgentBridge` adapter, scripted sidecar and final-message bot flow | 2 weeks | Final Agent message with artifact renders in the thread and syncs to another client; unknown cards degrade to text; local sidecar disconnect produces a truthful error state |
| **P6b — Live runs, streaming and approvals** | Live status/progress, cancel, artifacts, approval flow bound to trusted bridge/server, audit view, task state sync | 2–3 weeks, backend-dependent | Server/open protocol validated; approval is actor-checked and one-time; Agent in account A cannot read account B or unapproved context; no approval auto-executes |
| **P7 — Hardening and release** | Accessibility pass, performance tuning, diagnostics, tray/single-instance, OS permissions, packaging, signing/notarisation, release checklist, docs | 2 weeks | Installers on all three OSes; no P0/P1 defects in account isolation or approvals; accessibility/keyboard smoke tests pass; release notes and known limitations published |

### 12.1 Gate conditions

- P1 must not be considered complete until concurrent multi-account behaviour is tested with at least three sessions and one forced re-authentication.
- P5's reaction deliverable waits on the backend decision. The rest of P5 (groups, labels) is independent and should not be blocked by it.
- P6b starts only when the server can prove Agent identity and validate approvals. P6a is valuable on its own and can ship earlier.
- P7 packaging can begin during P5 for platform permissions and keychain/notification plumbing, but the final signed release follows all gates.

---

## 13. Risks and Mitigations

| Risk | Impact | Mitigation |
|---|---|---|
| CPUI 0.4 API changes or CPU-render limits | Rework, jank with rich timelines | Pin exact versions; wrap custom widgets; P0 benchmarks; offscreen regression tests; no heavy decode in paint |
| Voice format not playable by existing mobile clients | Broken cross-client voice | Verify in P0 against real clients; `VoiceCodec` abstraction; WAV fallback; duration unit test fixture |
| Backend `update.extra` limits | No true multi-user reactions | Gate the feature on an atomic server merge/patch; ship honest author-only labels otherwise |
| No trusted Agent identity or approval API | Spoofed agents, unsafe approvals | Server-verified actor type and approval validation; disable actions without trusted bridge; never trust message metadata for permissions |
| Cross-account data leak through Agent context, notifications or caches | Severe privacy breach | Account-scoped commands/storage/caches; explicit context previews; red-team tests for cross-account access; private-by-default notifications |
| Multiple accounts exhaust memory or connections | Poor performance on modest machines | Background accounts hold summaries only; staggered reconnect; budgets and load tests with 3–5 accounts |
| Core API gaps (local cached reads, search stub) | Slow offline startup, blocked feature | Add two small read APIs in P1; defer full-text search; never open core DB directly |
| Linux desktop variance (tray, notifications, portal shortcuts, PipeWire) | Features missing or inconsistent | Capability-detect at runtime; graceful fallbacks; test GNOME/KDE/X11/Wayland where available |
| Untrusted message/Agent content triggers unsafe actions | Data loss or exfiltration | Cards render data only; all side effects via scoped, human-approved bridge actions; prompt-injection tests |
| SQLite not encrypted at rest | Data exposure on lost devices | Document clearly; recommend disk encryption; keep token in keychain; evaluate optional encrypted storage separately |

---

## 14. Decisions Needed Before Implementation Starts

1. **Multi-user reactions:** approve backend atomic merge/patch work, or accept author-only markers for v1. Recommendation: approve the backend change.
2. **Voice compatibility:** confirm that mobile clients can play Ogg/Opus, or accept WAV fallback after the P0 test.
3. **Work protocol ownership:** the versioned work envelope and Agent run/approval events should be defined with the server team. The desktop will implement the presenter and bridge interfaces regardless.
4. **Agent rollout priority:** local sidecar first or remote bots first. Recommendation: final-message local sidecar plus remote bot rendering first (P6a), with live/approval work in P6b once trusted server support exists.
5. **Scope confirmation:** v1 covers the listed IM features plus the work-layer foundation; non-priority core types (video, files, location, logs) render as safe fallback cards, not full send flows.

---

## Appendix A — Core API Mapping

| Feature | Core API |
|---|---|
| Login / register / logout | `services::auth::{login_with_password, login_with_token, signup, logout}` |
| Client creation | `Client::new(root_path, db_name, &AuthInfo)`, `set_callback` |
| Connection | `connect`, `connection_status`, `RsCallback` connection callbacks |
| Text | `do_send_text` |
| Image | `Attachment::from_local`, `do_send_image` |
| Voice | `do_send_voice(topic_id, attachment, duration, …)` |
| Quote | `reply_id` parameter on send helpers |
| Recall | `do_recall` |
| Extra / author markers | `do_update_extra` |
| Send lifecycle | `cancel_send`, `MessageCallback` (`on_progress`, `on_ack`, `on_fail`) |
| Typing / read | `do_typing`, `do_read`, `set_conversation_read`, `mark_conversation_unread` |
| Sync | `sync_conversations`, `sync_chat_logs_quick`, `sync_chat_logs_heavy`, `batch_sync_chatlogs` |
| Conversation management | `create_chat`, `get_conversation`, `set_conversation_remark`, `_sticky`, `_mute`, `_read`, `_tags`, `_extra`, `filter_conversation` |
| Group management | `create_topic`, `join_topic`, member/admin/owner APIs, `update_topic`, notices, silent, knock accept/decline, quit/dismiss |
| Downloads | `download_file` with `DownloadCallback` |

## Appendix B — Default Non-Functional Budgets

| Budget | Default |
|---|---|
| Decoded image cache | 128 MB for active account |
| Disk media cache | 2 GB per account, configurable |
| Converged progress repaint rate | ≤ 20 Hz |
| Voice max duration | 60 seconds |
| Work envelope size cap | 8 KB serialized; larger content becomes artifact |
| Restored-account reconnect stagger | 0.5–2 seconds |
| Notification coalescing | One active notification per conversation |
