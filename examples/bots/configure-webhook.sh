#!/usr/bin/env bash
# Configure BOT_WEBHOOKS through the admin runtime-config endpoint.
# Requires an admin/staff bearer token and an existing group topic id.
set -euo pipefail
BASE_URL="${RESTSEND_URL:-http://127.0.0.1:8080}"
ADMIN_TOKEN="${RESTSEND_ADMIN_TOKEN:?set RESTSEND_ADMIN_TOKEN}"
TOPIC_ID="${RESTSEND_GROUP_TOPIC_ID:?set RESTSEND_GROUP_TOPIC_ID}"
BOT_TOKEN="${RESTSEND_BOT_TOKEN:-replace-with-a-long-random-webhook-token}"
SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"

VALUE=$(python3 - "$SCRIPT_DIR/bot-config.json" "$TOPIC_ID" "$BOT_TOKEN" <<'PY'
import json, sys
cfg = json.load(open(sys.argv[1]))
cfg["bots"][0]["topicId"] = sys.argv[2]
cfg["bots"][0]["token"] = sys.argv[3]
print(json.dumps(cfg, ensure_ascii=False))
PY
)

BODY=$(python3 - "$VALUE" <<'PY'
import json, sys
print(json.dumps({"value": sys.argv[1]}))
PY
)

curl -sS -X PUT "$BASE_URL/admin/api/configs/BOT_WEBHOOKS" \
  -H "Authorization: Bearer $ADMIN_TOKEN" \
  -H 'content-type: application/json' \
  -d "$BODY"
