# SSO (OAuth 2.0) & URL Handler (`restsend-im://`)

## Standard OAuth 2.0 SSO

RestSend Desktop supports standard OAuth 2.0 Authorization Code + PKCE (S256).
Configure it in a bootstrap JSON:

```json
{
  "oauth": {
    "authorize_url": "https://sso.example.com/oauth/authorize",
    "token_url": "https://sso.example.com/oauth/token",
    "userinfo_url": "https://sso.example.com/oauth/userinfo",
    "client_id": "restsend-desktop",
    "scopes": ["openid", "profile", "email"],
    "redirect_uri": "restsend-im://oauth/callback",
    "use_pkce": true,
    "authorization_params": {"prompt": "login"},
    "token_params": {}
  },
  "sso_login": false
}
```

- `authorize_url` / `token_url` can be absolute HTTPS URLs, relative paths
  resolved against the sign-in server URL (`/oauth/authorize`), or use
  `{endpoint}`. Plain HTTP is only allowed for loopback development.
- `sso_login: true` automatically opens the SSO browser on a fresh signed-out
  launch. The welcome and Add Account screens always show **Sign in with SSO**
  when OAuth is configured.
- **Broker shorthand** compatible with `restsend-call`:

```json
{"sso_flow": {"mode": "broker", "base_url": "https://sso.example.com/sso"}}
```

which maps to `{base}/authorize` and `{base}/token`.
- The desktop opens the system browser, receives `code` + `state` through the
  custom URL scheme, validates the one-time state (10-minute TTL, single use),
  exchanges the code with `code_verifier`, and logs in through `/auth/login`
  with the returned access token.
- The server accepts an external HS256 JWT at `/auth/login` when
  `JWT_SECRET` (and optionally `JWT_USERID_FIELD`, default `uid`) is configured,
  mapping the claim to an enabled local user.

## URL Handler

Default scheme: **`restsend-im://`** (configurable via
`url_handler.schemes`; set an empty list to disable). The app registers the
scheme with the OS on startup (Linux `.desktop` + `xdg-mime`, Windows registry
HKCU, macOS app bundle + `lsregister`) and forwards launches to the running
instance via the CPUI single-instance channel.

Supported links:

```text
restsend-im://oauth/callback?code=...&state=...
restsend-im://send?to=<user-or-chat>&text=<message>
restsend-im://send?topic=<topic-id>&text=<message>&account=<id>
restsend-im://chat?to=<user-or-chat>
restsend-im://compose?to=<user-or-chat>&text=<draft>
restsend-im://settings?tab=files|chat|accounts|contacts|tags|about
restsend-im://search?q=<query>
restsend-im://login
```

- `send` sends plain text to an existing chat (matched by topic/id, direct peer
  ID, name or remark), or opens/creates a direct chat for the target user ID
  before sending. It never attaches files or performs destructive actions.
- `chat` selects/opens the target conversation; `compose` selects it and
  pre-fills the draft.
- `account` (optional) picks a saved account by account ID, user ID or display
  name before executing the action.
- `url_handler.deny_actions` can disable actions such as `send`.
- Launch arguments `--url <url>` and positional `restsend-im://...` are
  supported for cold starts and CLI testing; forwarded URLs are queued to the
  running window and focused automatically.
