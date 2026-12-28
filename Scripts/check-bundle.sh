#!/bin/bash
#
# Verifies a finished Pulse.app before it is offered to anyone.
#
# Shared by bundle.sh, CI and the release preflight so the checks cannot drift:
# one script is the single definition of what a shippable bundle is.
#
#   ./Scripts/check-bundle.sh                     → build.noindex/Pulse.app
#   ./Scripts/check-bundle.sh path/to/Pulse.app   → that bundle
#
# It reads the version and public key from the repository and checks the
# *finished* product after signing, not the intermediate build directory.

set -euo pipefail

cd "$(dirname "$0")/.."
ROOT="$PWD"

VERSION="$(tr -d '[:space:]' < VERSION)"
PUBLIC_KEY="$(tr -d '[:space:]' < Scripts/sparkle-public-key.txt)"
APP="${1:-build.noindex/Pulse.app}"
case "$APP" in
    /*) ;;
    *) APP="$ROOT/$APP" ;;
esac

PLIST="$APP/Contents/Info.plist"
EXE="$APP/Contents/MacOS/Pulse"
RESOURCES="$APP/Contents/Resources"

fail() {
    echo "check-bundle: $*" >&2
    exit 1
}

plist_value() {
    plutil -extract "$1" raw -o - "$PLIST" 2>/dev/null || true
}

expect_plist() {
    local key="$1" expected="$2" actual
    actual="$(plist_value "$key")"
    if [ "$actual" != "$expected" ]; then
        fail "Info.plist $key is '${actual:-<missing>}', expected '$expected'"
    fi
}

[ -n "$VERSION" ] || fail "VERSION is empty"
[ -n "$PUBLIC_KEY" ] || fail "Scripts/sparkle-public-key.txt is empty"
[ -d "$APP" ] || fail "no bundle at $APP"
[ -x "$EXE" ] || fail "missing executable $EXE"
[ -f "$PLIST" ] || fail "missing Info.plist in $APP"

# Version: both keys must match VERSION, which the tag must also agree with.
expect_plist CFBundleShortVersionString "$VERSION"
expect_plist CFBundleVersion "$VERSION"
expect_plist CFBundleIdentifier "io.github.qunqin24.Pulse"
expect_plist CFBundleIconName "AppIcon"
expect_plist LSUIElement "true"

# Sparkle's public key is baked into the app; a mismatch with the committed
# key would let an installed copy reject every update we sign.
expect_plist SUPublicEDKey "$PUBLIC_KEY"

# Resources the app needs to behave and look like Pulse in every language.
[ -d "$RESOURCES/Pulse_Pulse.bundle" ] || fail "missing resource bundle Pulse_Pulse.bundle"
[ -d "$RESOURCES/KubaiIcons_KubaiIcons.bundle" ] || fail "missing resource bundle KubaiIcons_KubaiIcons.bundle"
[ -d "$APP/Contents/Frameworks/Sparkle.framework" ] || fail "missing Sparkle.framework in Contents/Frameworks"
[ -f "$RESOURCES/AppIcon.icns" ] || fail "missing AppIcon.icns"
[ -f "$RESOURCES/Assets.car" ] || fail "missing Assets.car"

for relative in \
    Integrations/pulse-status.sh \
    Integrations/pulse-sketchybar.sh \
    Integrations/raycast/package.json \
    Integrations/raycast/package-lock.json \
    Integrations/raycast/tsconfig.json \
    Integrations/raycast/src/report.ts \
    Integrations/raycast/src/usage.tsx \
    Integrations/raycast/assets/icon.png \
    Integrations/raycast/tests/report.mjs
do
    [ -f "$RESOURCES/$relative" ] || fail "missing bundled resource $relative"
done

[ -f "$RESOURCES/THIRD_PARTY_NOTICES.md" ] || fail "missing bundled THIRD_PARTY_NOTICES.md"
cmp -s "$ROOT/THIRD_PARTY_NOTICES.md" "$RESOURCES/THIRD_PARTY_NOTICES.md" \
    || fail "bundled THIRD_PARTY_NOTICES.md differs from the repository copy"
grep -q '^uniffi_core ' "$RESOURCES/THIRD_PARTY_LICENSES.txt" 2>/dev/null \
    || fail "missing the Rust libraries' licences (THIRD_PARTY_LICENSES.txt)"

LOCALIZATIONS="$(plutil -extract CFBundleLocalizations json -o - "$PLIST" 2>/dev/null || true)"
for language in en zh-Hans zh-Hant ja ko ru; do
    case "$LOCALIZATIONS" in
        *"\"$language\""*) ;;
        *) fail "Info.plist CFBundleLocalizations has no $language" ;;
    esac
    if [ -z "$(find "$RESOURCES/Pulse_Pulse.bundle/Contents/Resources" -iname "$language.lproj" -print -quit)" ]; then
        fail "Pulse_Pulse.bundle has no $language.lproj"
    fi
done

# The year in review is a folder of web files: without it its window is empty.
for file in posters/index.html posters/main.js; do
    if [ -z "$(find "$RESOURCES/Pulse_Pulse.bundle" -path "*/YearRecap/$file" -print -quit)" ]; then
        fail "Pulse_Pulse.bundle has no YearRecap/$file"
    fi
done

# Universal app: both slices must carry the framework rpath. A missing rpath
# in one slice launches on one Mac family and dies in dyld on the other.
ARCHES="$(lipo -archs "$EXE" 2>/dev/null || true)"
for arch in arm64 x86_64; do
    case " $ARCHES " in
        *" $arch "*) ;;
        *) fail "Pulse is not universal: missing $arch slice (found: ${ARCHES:-none})" ;;
    esac

    RPATHS="$(otool -arch "$arch" -l "$EXE" 2>/dev/null | awk '
        /cmd LC_RPATH/ { in_rpath = 1; next }
        in_rpath && /^[[:space:]]*path / {
            sub(/^[[:space:]]*path /, "")
            sub(/[[:space:]]*\(offset .*$/, "")
            print
            in_rpath = 0
            next
        }
        in_rpath && /cmd / { in_rpath = 0 }
    ' || true)"
    if ! grep -qxF '@executable_path/../Frameworks' <<< "$RPATHS"; then
        fail "$arch slice has no @executable_path/../Frameworks LC_RPATH (found: ${RPATHS:-none})"
    fi
done

# The finished bundle must still be valid after its inside-out ad-hoc signing.
if ! codesign --verify --deep --strict "$APP"; then
    fail "codesign --verify --deep --strict failed for $APP"
fi

echo "Bundle OK: Pulse $VERSION (architectures: $ARCHES)"
