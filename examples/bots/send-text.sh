#!/usr/bin/env bash
# Send a plain text message (WeCom/Feishu style payload).
set -euo pipefail
BASE_URL="${RESTSEND_URL:-http://127.0.0.1:8080}"
TOKEN="${RESTSEND_BOT_TOKEN:?set RESTSEND_BOT_TOKEN to the bot token}"

curl -sS -X POST "$BASE_URL/api/bot/webhook/$TOKEN" \
  -H 'content-type: application/json' \
  -d '{"msg_type":"text","content":{"text":"Hello from the bot webhook"}}'
