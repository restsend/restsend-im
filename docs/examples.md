# Examples Guide

All runnable examples live under [`examples/`](../examples/README.md). This guide
explains how to use them end to end.

## 1. Backend + Desktop quick start

```bash
# local backend
cp examples/backend.env.example .env
cargo run -p restsend-backend --release

# in another terminal: native desktop client
cargo run -p restsend-desktop

# or the built-in demo workspace without a server
RESTDESK_DEMO=1 cargo run -p restsend-desktop

# GUI server launcher (deploy wizard, config, backups, monitoring, admin setup)
cargo run -p restsend-launcher
```

Launcher configuration sample: [`examples/launcher-config.json`](../examples/launcher-config.json).
Override config path with `RESTSEND_LAUNCHER_CONFIG=/path/launcher.json`.

Docker demo server:

```bash
docker run -p 8080:8080 -e RS_DEMO=true ghcr.io/restsend/restsend-im:latest
```

## 2. OEM and OAuth bootstrap examples

Use any bootstrap example via environment variable:

```bash
# OEM branding, default endpoint, updates and telemetry
RESTSEND_DESKTOP_BOOTSTRAP_FILE=examples/oem.bootstrap.json \
  cargo run -p restsend-desktop

# OAuth 2.0 + PKCE SSO + OEM branding
RESTSEND_DESKTOP_BOOTSTRAP_FILE=examples/oauth.bootstrap.json \
  cargo run -p restsend-desktop
```

Files:

- [`examples/oauth.bootstrap.json`](../examples/oauth.bootstrap.json)
- [`examples/oem.bootstrap.json`](../examples/oem.bootstrap.json)
- [`examples/update-latest.json`](../examples/update-latest.json)
- [`examples/backend.env.example`](../examples/backend.env.example)

Embedded profiles (build time):

```bash
# embed bootstrap/example.bootstrap.json (and optional bootstrap/example.icon.png)
RESTSEND_DESKTOP_BOOTSTRAP_PROFILE=example cargo build -p restsend-desktop --release
```

OAuth flow in short:

1. Desktop builds an authorize URL from bootstrap (`authorize_url`, `client_id`,
   `scopes`, `redirect_uri=restsend-im://oauth/callback`, `state`, PKCE `S256`).
2. Browser authenticates and redirects to the custom scheme with `code` + `state`.
3. Desktop validates one-time state (10 min TTL), exchanges code at `token_url`
   (sending `code_verifier`), then calls RestSend `/auth/login` with the token.
4. Backend accepts native RestSend tokens or, when `JWT_SECRET` is set, external
   HS256 JWTs (`JWT_USERID_FIELD`, default `uid`) mapped to an enabled local user.

## 3. URL handler examples (`restsend-im://`)

```bash
# Linux/macOS (uses registered OS handler)
xdg-open 'restsend-im://send?to=alice&text=Hello%20from%20a%20deep%20link'
open 'restsend-im://chat?to=alice'

# cold start or explicit forwarding
cargo run -p restsend-desktop -- 'restsend-im://settings?tab=files'
cargo run -p restsend-desktop -- --url 'restsend-im://compose?to=alice&text=Draft'
```

Script: [`examples/url-handler-examples.sh`](../examples/url-handler-examples.sh).

| Link | Result |
| --- | --- |
| `restsend-im://send?to=alice&text=Hi` | Select chat matching name/remark/peer/topic (`alice`) and send plain text; creates/opens a direct chat when target is a user ID |
| `restsend-im://send?topic=<topic-id>&text=Hi&account=bob` | Send to a specific topic under account `bob` |
| `restsend-im://chat?to=alice` | Select/open chat without sending |
| `restsend-im://compose?to=alice&text=Draft` | Select and pre-fill draft |
| `restsend-im://search?q=release` | Open global search filled with `release` |
| `restsend-im://settings?tab=about` | Open About tab |
| `restsend-im://oauth/callback?code=...&state=...` | Complete OAuth login |

`url_handler.deny_actions: ["send"]` disables the send action. Schemes are
configurable with `url_handler.schemes` (default `["restsend-im"]`).

## 4. Group bot / agent webhook examples

Register a bot mapped to a group topic via admin runtime config. An admin/staff token
is required:

```bash
# 1. Create/obtain a group topic id (e.g. via /api/topic/create or admin UI)
# 2. Configure BOT_WEBHOOKS (edits examples/bots/bot-config.json values)
RESTSEND_ADMIN_TOKEN=... RESTSEND_GROUP_TOPIC_ID=group-... \
RESTSEND_BOT_TOKEN=... ./examples/bots/configure-webhook.sh
```

Or set the environment variable directly on the server:
`BOT_WEBHOOKS='{"bots":[{"id":"deploy","name":"Deploy Bot","token":"secret","topicId":"group-id"}]}'`.

Send messages:

```bash
export RESTSEND_URL=http://127.0.0.1:8080
export RESTSEND_BOT_TOKEN=secret

./examples/bots/send-text.sh
./examples/bots/send-markdown.sh
./examples/bots/send-agent-card.sh
```

Raw curl payloads:

```bash
# Markdown
curl -sS -X POST "$RESTSEND_URL/api/bot/webhook/$RESTSEND_BOT_TOKEN" \
  -H 'content-type: application/json' \
  -d '{"msgtype":"markdown","markdown":{"content":"## Deploy\n**Build passed**\n- 24 tests"}}'

# Interactive approval/automation card
curl -sS -X POST "$RESTSEND_URL/api/bot/webhook/$RESTSEND_BOT_TOKEN" \
  -H 'content-type: application/json' \
  -d '{
    "msgtype":"agent_card",
    "card":{
      "title":"Deploy api v1.2.3",
      "subtitle":"production · deploy-bot",
      "markdown":"**Changes**\n- fix login retry",
      "template":"orange",
      "fields":[{"label":"Service","value":"api"},{"label":"Commit","value":"abc123f"}],
      "actions":[
        {"id":"approve","label":"Approve","style":"primary","type":"approval","value":"approved","confirm":"Approve deployment?"},
        {"id":"reject","label":"Reject","style":"danger","type":"approval","value":"rejected"},
        {"id":"logs","label":"View logs","type":"url","url":"https://example.com/logs"}
      ],
      "footer":"Automation · deploy-bot"
    }
  }'
```

Action callback receiver:

```bash
./examples/bots/agent_callback_server.py
# Configure bot callbackUrl: http://127.0.0.1:9099/bot/callback
# Click Approve/Reject in Desktop; the callback receives:
# {"event":"bot.action","botId":"deploy","topicId":"...","messageId":"...",
#  "actionId":"approve","label":"Approve","value":"approved","actionType":"approval",
#  "user":{"id":"alice","name":"Alice"},"ts":"..."}
```

The desktop renders Markdown (`#` headings, **bold**, *italic*, `code`, fenced
blocks, lists, quotes, links) and interactive cards; actions update the card state
and post a visible confirmation message into the group. See
[`docs/bot-framework.md`](./bot-framework.md) for complete schemas.

## 5. Update/telemetry server examples

Minimum update metadata (serve JSON over HTTPS; loopback HTTP allowed for testing):

```json
{
  "version": "0.4.0",
  "url": "https://downloads.example.com/restsend-desktop-windows-x64-gnu.exe",
  "sha256": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
  "notes": "Release notes",
  "size_bytes": 12345678,
  "force": false,
  "min_supported": "0.3.0"
}
```

Telemetry collector receives `POST {telemetry_url}` with `Content-Type:
application/gzip`, body compressed JSON (`context`, `event`, `ts`, `detail`) and
`X-Restsend-*` headers/query metadata. Return `{"ok":true}` for success; permanent
4xx drops the outbox item, network errors retry with backoff.

RestSend backend includes a built-in collector: set bootstrap
`"telemetry_url": "https://chat.example.com/api/telemetry/report"` (or
`http://127.0.0.1:8080/api/telemetry/report` locally). Reports are stored in
`telemetry_reports` and viewable in **Admin → Telemetry**. Query examples:

```bash
# list reports filtered by version (admin/staff or OpenAPI token)
curl -sS -H "Authorization: Bearer $ADMIN_TOKEN" \
  "$RESTSEND_URL/admin/api/telemetry?version=0.4.0&limit=50"

# per-version counts and first/last timestamps
curl -sS -H "Authorization: Bearer $ADMIN_TOKEN" \
  "$RESTSEND_URL/admin/api/telemetry/versions"

# clear all reports (or add ?before=<unix timestamp>)
curl -sS -X DELETE -H "Authorization: Bearer $ADMIN_TOKEN" \
  "$RESTSEND_URL/admin/api/telemetry"
```

Manual ingest test:

```bash
echo '{"context":{"app":"restsend-desktop","version":"0.4.0","environment":"testing"},"event":"manual_test","ts":1798170615,"detail":{"source":"curl"}}' \
  | gzip -c | curl -sS -X POST "$RESTSEND_URL/api/telemetry/report" \
    -H 'Content-Type: application/gzip' --data-binary @-
```

## 6. API examples

```bash
# register/login on the bundled server
curl -sS -X POST http://127.0.0.1:8080/api/auth/register \
  -H 'content-type: application/json' \
  -d '{"email":"alice","password":"pass-1"}'

curl -sS -X POST http://127.0.0.1:8080/api/auth/login \
  -H 'content-type: application/json' \
  -d '{"email":"alice","password":"pass-1","remember":true}'
```

Use the returned token as `Authorization: Bearer <token>` for `/api/*` routes (or
use the OpenAPI `/open/*` routes with `OPENAPI_TOKEN`). See
[`docs/development.md`](./development.md) for the full route/env reference.
