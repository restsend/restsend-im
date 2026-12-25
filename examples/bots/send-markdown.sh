#!/usr/bin/env bash
# Send a Markdown message to a group through a registered bot webhook.
set -euo pipefail
BASE_URL="${RESTSEND_URL:-http://127.0.0.1:8080}"
TOKEN="${RESTSEND_BOT_TOKEN:?set RESTSEND_BOT_TOKEN to the bot token}"

curl -sS -X POST "$BASE_URL/api/bot/webhook/$TOKEN" \
  -H 'content-type: application/json' \
  --data @- <<'JSON'
{
  "msgtype": "markdown",
  "markdown": {
    "content": "## Build passed\n\n**Commit** `abc123f` · **Branch** `main`\n\n- 24 unit tests\n- 6 integration tests\n- Deploy preview: [open preview](https://example.com/preview)"
  }
}
JSON
