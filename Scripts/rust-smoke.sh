#!/bin/bash
# The host and worker are siblings only for the duration of this run.
set -euo pipefail
umask 077
cd "$(dirname "$0")/.."
case "${1:-}" in
    ""|-h|--help)
        echo "用法：./Scripts/rust-smoke.sh 服务商标识 [服务商标识 …]"
        echo "支持：claudeCode codex antigravity openCodeGo kiro codebuff deepSeek kimiCode elevenLabs synthetic venice zed ollamaCloud"
        echo "指定路线：claudeCode:desktopApp antigravity:desktopApp antigravity:tooling codex:endpoint codex:tooling openCodeGo:apiKey openCodeGo:browserSession"
        echo "只检查 Pulse 中已启用的主账号。Claude Code 可能请求钥匙串权限。"
        echo "离线自检：./Scripts/rust-smoke.sh --self-test"
        exit 0 ;;
esac
test "$(uname -s)" = Darwin || exit 2
if [[ "$1" != --self-test ]]; then
    for id in "$@"; do
        case "$id" in
            claudeCode|codex|antigravity|openCodeGo|kiro|codebuff|deepSeek|kimiCode|elevenLabs|synthetic|venice|zed|ollamaCloud) ;;
            claudeCode:desktopApp|antigravity:desktopApp|antigravity:tooling|codex:endpoint|codex:tooling|openCodeGo:apiKey|openCodeGo:browserSession) ;;
            *) echo "不支持该标识。请用 --help 查看列表，不要输入凭据。" >&2; exit 2 ;;
        esac
    done
fi
dir=$(mktemp -d "${TMPDIR:-/tmp}/pulse-smoke.XXXXXXXX")
trap 'rm -rf "$dir"' EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
target=${CARGO_TARGET_DIR:-"$PWD/core/target"}
cargo build --manifest-path core/Cargo.toml --target-dir "$target" --locked --offline --bin pulse-core
cp "$target/debug/pulse-core" "$dir/pulse-core"
if [[ "$1" != --self-test && ( "$*" == *claudeCode* || "$*" == *antigravity* ) ]]; then
    bash Scripts/build-rust.sh >&2
    swift build --disable-automatic-resolution --product Pulse >&2
    ln -s "$(swift build --show-bin-path)/Pulse" "$dir/pulse-desktop"
fi
sources=(core/mac-smoke/Host.swift Sources/Pulse/App/NetworkProxy.swift
    Sources/Pulse/Auth/{LocalSecrets,APIKeyStore}.swift Sources/Pulse/Providers/CommandLocator.swift)
if [[ "$1" = --self-test ]]; then
    xcrun swiftc -swift-version 6 -warnings-as-errors -parse-as-library -target "$(uname -m)-apple-macosx14.0" \
        "${sources[@]}" -o "$dir/pulse-smoke-host"
    # The test host is compiled separately and cannot read real preferences.
    sources+=(-D SMOKE_FIXTURES core/mac-smoke/Fixtures.swift)
fi
xcrun swiftc -swift-version 6 -warnings-as-errors -parse-as-library -target "$(uname -m)-apple-macosx14.0" \
    "${sources[@]}" -o "$dir/pulse-smoke-host"
if [[ "$1" = --self-test ]]; then
    python3 core/mac-smoke/check.py "$dir"
    exit 0
fi
result=0
for id in "$@"; do
    echo "正在检查 $id …" >&2
    if "$dir/pulse-core" smoke "$id"; then
        echo "$id：已取得实时读数，请与 Pulse 面板核对。" >&2
    else
        code=$?
        if (( code >= 128 )); then exit "$code"; fi
        if (( code > result )); then result=$code; fi
        if (( code == 1 )); then
            echo "$id：未取得实时读数，请查看上方的读取途径和原因。" >&2
        else
            echo "$id：未完成检查。disabled 表示主账号未启用，unsupportedRoute 表示暂不支持当前读取途径。" >&2
        fi
    fi
done
exit "$result"
