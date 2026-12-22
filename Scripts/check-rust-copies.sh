#!/bin/bash
# The test only sees private copies, and never enumerates credentials.
set -euo pipefail
cd "$(dirname "$0")/.."
umask 077
copy=$(mktemp -d "${TMPDIR:-/tmp}/pulse-copies.XXXXXXXX")
trap 'rm -rf "$copy"' EXIT
src="$HOME/Library/Application Support/Pulse"
for file in "$src"/{keys.dat,last-readings.json,quota-history.json,ledger-*,archive-ledger-*.json}; do
    if [[ -f "$file" && ! -L "$file" ]]; then cp "$file" "$copy/"; fi
done
PULSE_COPY_DIR="$copy" swift test --filter RustCopies
