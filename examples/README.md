# Examples

Run these examples against a local or deployed RestSend server. For the full
explanations see [`docs/examples.md`](../docs/examples.md).

| Example | Purpose |
| --- | --- |
| [`oauth.bootstrap.json`](./oauth.bootstrap.json) | Standard OAuth 2.0 + PKCE SSO bootstrap |
| [`oem.bootstrap.json`](./oem.bootstrap.json) | OEM brand, endpoint, update and telemetry bootstrap |
| [`update-latest.json`](./update-latest.json) | Update server metadata sample |
| [`backend.env.example`](./backend.env.example) | Backend runtime environment sample |
| [`launcher-config.json`](./launcher-config.json) | RestSend Launcher server configuration sample |
| [`url-handler-examples.sh`](./url-handler-examples.sh) | `restsend-im://` deep-link commands |
| [`bots/bot-config.json`](./bots/bot-config.json) | `BOT_WEBHOOKS` group bot registration |
| [`bots/configure-webhook.sh`](./bots/configure-webhook.sh) | Apply `BOT_WEBHOOKS` through admin API |
| [`bots/send-text.sh`](./bots/send-text.sh) | Send plain text through a bot webhook |
| [`bots/send-markdown.sh`](./bots/send-markdown.sh) | Send Markdown through a bot webhook |
| [`bots/send-agent-card.sh`](./bots/send-agent-card.sh) | Send approval/automation card |
| [`bots/agent_callback_server.py`](./bots/agent_callback_server.py) | Receive `bot.action` callbacks |
