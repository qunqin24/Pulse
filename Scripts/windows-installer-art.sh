#!/bin/bash
# Draws the pictures of the Windows setup program again, after a change to windows/installer/art/side.svg or
# the app icon. macOS only. The sizes are those Inno Setup uses at 100%, 150%, 200% and 250%.
set -euo pipefail
cd "$(dirname "$0")/.."
art=windows/installer/art
large=$(mktemp -d)
trap 'rm -rf "$large"' EXIT
sips -s format png "$art/side.svg" --out "$large/side.png" >/dev/null
for size in 202x386 336x643 430x824 534x1022; do
    sips -z "${size#*x}" "${size%x*}" "$large/side.png" --out "$art/side-${size%x*}.png" >/dev/null
done
for size in 58 97 124 159; do
    sips -z "$size" "$size" AppIcon/pulse-icon-1024.png --out "$art/icon-$size.png" >/dev/null
done
ls -l "$art"
