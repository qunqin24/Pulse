#!/bin/bash
# Run every integration gate, even if an earlier independent check failed.
set -uo pipefail
cd "$(dirname "$0")/.." || exit 1
umask 077
logs=$(mktemp -d "${TMPDIR:-/tmp}/pulse-checks.XXXXXXXX") || exit 1
trap 'rm -rf "$logs"' EXIT
run() {
    local name=$1
    shift
    if "$@" >"$logs/$name" 2>&1 && ! grep -q 'warning:' "$logs/$name"; then
        echo "$name passed"
        grep 'Test run with' "$logs/$name" || true
        if [[ $name == rust ]]; then
            awk '/^test result: ok/ { n += $4 } END { print n " Rust tests" }' "$logs/$name"
        fi
    else
        echo "$name failed"
        grep -E 'error:|warning:|^error\[|^error$|^---- |^✘|^ *-->|FAILED|^note:|^fatal' "$logs/$name" | head -30
        touch "$logs/failed"
    fi
}
(
    cd core || exit 1
    run format cargo fmt --check
    run clippy cargo clippy --locked --all-targets -- -D warnings
    run rust cargo test --locked
    run replay cargo run --locked --bin pulse-core -- parity
) &
rust=$!
run library bash Scripts/build-rust.sh
run build swift build
run swift swift test
run localization ./Scripts/check-localization.sh
run export env PULSE_PARITY=check swift test --filter ParityExport
wait "$rust" || exit 1
test ! -e "$logs/failed"
