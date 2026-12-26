#!/bin/bash
# Starts a hidden, muted browser on port 9377 for the other tools. Stop it with: tools/browser.sh stop
set -euo pipefail
OUT="$(cd "$(dirname "$0")/../../.." && pwd)/build.noindex/year-recap"
mkdir -p "$OUT"
if [ "${1:-}" = stop ]; then kill "$(cat "$OUT/browser.pid")"; rm "$OUT/browser.pid"; exit; fi
B=$(find ~/Library/Caches/ms-playwright -type f -perm +111 -name chrome-headless-shell 2>/dev/null | sort | tail -1)
"${B:-/Applications/Google Chrome.app/Contents/MacOS/Google Chrome}" --headless=new --mute-audio --remote-debugging-port=9377 \
  --user-data-dir="$OUT/profile" --use-angle=metal --enable-gpu --hide-scrollbars about:blank > "$OUT/browser.log" 2>&1 &
echo $! > "$OUT/browser.pid"
for _ in $(seq 50); do curl -s -o /dev/null http://127.0.0.1:9377/json/version && exit; sleep .1; done
echo "The browser did not start; see $OUT/browser.log" >&2; exit 1
