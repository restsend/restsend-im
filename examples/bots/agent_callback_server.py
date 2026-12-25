#!/usr/bin/env python3
"""Minimal callback receiver for bot card actions (approval / automation UI).

Run it, configure a bot's `callbackUrl` to http://127.0.0.1:9099/bot/callback,
then click a card action in RestSend Desktop. The signed/trusted callback
payload records who approved/rejected and the action value.
"""
from http.server import BaseHTTPRequestHandler, HTTPServer
import json


class Handler(BaseHTTPRequestHandler):
    def log_message(self, fmt, *args):
        pass

    def do_POST(self):
        if self.path != "/bot/callback":
            self.send_response(404)
            self.end_headers()
            return
        length = int(self.headers.get("Content-Length", "0"))
        payload = json.loads(self.rfile.read(length) or b"{}")
        print(json.dumps(payload, ensure_ascii=False, indent=2), flush=True)
        # Real agents can now run the approved automation here, e.g. trigger CI/CD:
        # if payload.get("actionId") == "approve": trigger_deploy(payload)
        body = json.dumps({"ok": True}).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


if __name__ == "__main__":
    print("Bot callback receiver listening on http://127.0.0.1:9099/bot/callback")
    HTTPServer(("127.0.0.1", 9099), Handler).serve_forever()
