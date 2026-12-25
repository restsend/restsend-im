#!/usr/bin/env bash
# Examples of restsend-im:// deep links (Linux/macOS). On Windows use `start "" "restsend-im://..."`.
set -euo pipefail

OPEN="${OPEN_CMD:-}"

run() {
  if [ -n "$OPEN" ]; then
    "$OPEN" "$1"
  else
    echo "$1"
  fi
}

run 'restsend-im://chat?to=alice'
run 'restsend-im://send?to=alice&text=Hello%20from%20a%20deep%20link'
run 'restsend-im://send?topic=topic-id&text=Deploy%20finished&account=bob'
run 'restsend-im://compose?to=alice&text=Draft%20message'
run 'restsend-im://settings?tab=files'
run 'restsend-im://search?q=release'
run 'restsend-im://login'

echo "Tip: on Linux/macOS set OPEN_CMD=xdg-open or OPEN_CMD=open; on this machine the app registers restsend-im automatically."
