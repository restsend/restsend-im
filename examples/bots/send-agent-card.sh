#!/usr/bin/env bash
# Send an interactive agent/automation approval card to a group.
set -euo pipefail
BASE_URL="${RESTSEND_URL:-http://127.0.0.1:8080}"
TOKEN="${RESTSEND_BOT_TOKEN:?set RESTSEND_BOT_TOKEN to the bot token}"
VERSION="${VERSION:-v1.2.3}"
SERVICE="${SERVICE:-api}"
ENVIRONMENT="${ENVIRONMENT:-production}"

curl -sS -X POST "$BASE_URL/api/bot/webhook/$TOKEN" \
  -H 'content-type: application/json' \
  -d @- <<JSON
{
  "msgtype": "agent_card",
  "card": {
    "title": "Deploy ${SERVICE} ${VERSION}",
    "subtitle": "${ENVIRONMENT} · deploy-bot",
    "markdown": "**Changes**\n- fix login retry\n- bump SDK to 0.4\n\n[View pipeline](https://example.com/pipeline)",
    "template": "orange",
    "fields": [
      {"label": "Service", "value": "${SERVICE}"},
      {"label": "Environment", "value": "${ENVIRONMENT}"},
      {"label": "Commit", "value": "abc123f"}
    ],
    "actions": [
      {"id": "approve", "label": "Approve", "style": "primary", "type": "approval", "value": "approved", "confirm": "Approve deploying ${SERVICE} to ${ENVIRONMENT}?"},
      {"id": "reject", "label": "Reject", "style": "danger", "type": "approval", "value": "rejected"},
      {"id": "logs", "label": "View logs", "type": "url", "url": "https://example.com/logs/abc123f"}
    ],
    "footer": "Automation · deploy-bot"
  }
}
JSON
