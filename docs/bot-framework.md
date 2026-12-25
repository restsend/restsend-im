# Bot & Agent Webhook Framework

RestSend IM includes a generic group bot/agent framework inspired by Feishu and
WeCom group robots. External services can post plain text, Markdown or
interactive agent cards to a group via a token webhook; users can approve or
trigger automation actions directly from the message card in RestSend Desktop.

## 1. Register a bot

Bot registrations are stored in the runtime config key `BOT_WEBHOOKS` (or the
`BOT_WEBHOOKS` environment variable when the config is empty). The value is JSON:
an array of bots, `{"bots":[...]}`, or a `{ "<token>": { ... } }` map.

```json
{
  "bots": [
    {
      "id": "deploy",
      "name": "Deploy Bot",
      "token": "replace-with-a-long-random-webhook-token",
      "topicId": "group-topic-id",
      "avatar": "🤖",
      "callbackUrl": "http://127.0.0.1:9099/bot/callback",
      "enabled": true
    }
  ]
}
```

- `id` is the bot identity (messages are sent as `bot:<id>`); defaults from `name`
  when omitted.
- `topicId` must be an enabled **group** topic (`multiple = true`).
- `token` is the webhook secret (URL path); keep it private.
- `callbackUrl` is optional; card actions are POSTed there.
- `enabled` defaults to `true`.

Configure via admin runtime config:

```bash
RESTSEND_ADMIN_TOKEN=... RESTSEND_GROUP_TOPIC_ID=... \
  ./examples/bots/configure-webhook.sh
```

Or set `BOT_WEBHOOKS` in the server environment to the same JSON.

## 2. Send messages

`POST {api_prefix}/bot/webhook/{token}` (default `/api/bot/webhook/{token}`)
accepts JSON. Supported formats:

### Plain text (WeCom / Feishu compatible)

```json
{"msgtype": "text", "text": {"content": "Hello from the bot"}}
```

```json
{"msg_type": "text", "content": {"text": "Hello from the bot"}}
```

### Markdown

```json
{
  "msgtype": "markdown",
  "markdown": {
    "content": "## Build passed\n**Commit** `abc123f`\n- 24 tests\n- [Preview](https://example.com)"
  }
}
```

The desktop renders headings, bold/italic, inline code, fenced code blocks,
lists, quotes, horizontal rules and clickable `http(s)` links.

### Interactive agent / automation card

```json
{
  "msgtype": "agent_card",
  "card": {
    "title": "Deploy api v1.2.3",
    "subtitle": "production · deploy-bot",
    "markdown": "**Changes**\n- fix login retry\n- bump SDK to 0.4",
    "template": "orange",
    "fields": [
      {"label": "Service", "value": "api"},
      {"label": "Environment", "value": "production"},
      {"label": "Commit", "value": "abc123f"}
    ],
    "actions": [
      {"id": "approve", "label": "Approve", "style": "primary", "type": "approval", "value": "approved", "confirm": "Approve deploying api to production?"},
      {"id": "reject", "label": "Reject", "style": "danger", "type": "approval", "value": "rejected"},
      {"id": "logs", "label": "View logs", "type": "url", "url": "https://example.com/logs/abc123f"}
    ],
    "footer": "Automation · deploy-bot"
  }
}
```

Card fields:

- `template`: `neutral` (default), `blue`/`info`, `green`/`success`,
  `orange`/`warning`, `red`/`danger`, `teal`.
- `fields`: up to 16 label/value rows.
- `actions`: up to 8 buttons:
  - `type: "url"` + `url` (`http`/`https`) opens in the system browser.
  - `type: "approval"` / `"callback"` / `"webhook"` posts an authenticated
    action result to `/api/bot/action`.
  - `style`: `primary`, `danger`, `success`, `warning`, `default`.
  - `value` is passed back to the bot callback; `confirm` can hold a
    confirmation prompt string.

The webhook response is compatible with both ecosystems:

```json
{"ok": true, "errcode": 0, "errmsg": "ok", "code": 0, "msg": "ok",
 "botId": "deploy", "topicId": "...", "chatId": "...", "messageId": "...", "seq": 3}
```

## 3. Card actions and callbacks

When a user clicks a non-URL action in RestSend Desktop:

1. The client calls `POST /api/bot/action` with the user's auth token:
   `{"topicId":"...","messageId":"...","actionId":"approve","value":"approved"}`.
2. The server verifies topic membership, ensures the card has not already been
   resolved, updates the card metadata with `rs.bot.action_result`, and posts a
   visible Markdown confirmation message into the group.
3. If the bot has `callbackUrl`, the server POSTs an agent callback:

```json
{
  "event": "bot.action",
  "botId": "deploy",
  "topicId": "...",
  "messageId": "...",
  "actionId": "approve",
  "label": "Approve",
  "value": "approved",
  "actionType": "approval",
  "user": {"id": "alice", "name": "Alice"},
  "ts": "2026-12-24T10:00:00Z"
}
```

A second action on the same message is rejected with HTTP 400. All group
members receive the bot message and the confirmation in real time.

## 4. Examples

- [`examples/bots/send-text.sh`](../examples/bots/send-text.sh)
- [`examples/bots/send-markdown.sh`](../examples/bots/send-markdown.sh)
- [`examples/bots/send-agent-card.sh`](../examples/bots/send-agent-card.sh)
- [`examples/bots/agent_callback_server.py`](../examples/bots/agent_callback_server.py)
- [`examples/bots/configure-webhook.sh`](../examples/bots/configure-webhook.sh)

```bash
./examples/bots/agent_callback_server.py &
RESTSEND_BOT_TOKEN=replace-with-a-long-random-webhook-token \
  ./examples/bots/send-agent-card.sh
```

Messages are stored in the normal chat log (`content.type = "bot.card"` with
`extra["rs.bot.card"]` JSON and `extra["rs.bot.name"]`), so history, sync and
offline clients keep the interactive card state.
