#!/bin/bash
#
# Preflight before a release becomes a public download.
#
#   ./Scripts/check-release.sh [version]
#
# Always validates the finished app and both release artifacts, using the same
# check-bundle.sh as bundle.sh and CI. For a stable release (a VERSION with no
# `-` suffix) it also verifies everything Sparkle signing needs, and does one
# throwaway signature on the ZIP so a bad key or missing tool fails *before*
# Publish rather than after the release is already public.
#
# A pre-release skips the Sparkle part: the workflow publishes it as a GitHub
# pre-release and does not write the feed. Nothing here modifies the app, the
# archive, the feed or a GitHub release, so re-running a release is safe.

set -euo pipefail

cd "$(dirname "$0")/.."

REPO_VERSION="$(tr -d '[:space:]' < VERSION)"
VERSION="${1:-$REPO_VERSION}"
APP="build.noindex/Pulse.app"
ZIP="build.noindex/Pulse-$VERSION.zip"
DMG="build.noindex/Pulse-$VERSION.dmg"

fail() {
    echo "check-release: $*" >&2
    exit 1
}

[ -n "$REPO_VERSION" ] || fail "VERSION is empty"
[ "$VERSION" = "$REPO_VERSION" ] || fail "version '$VERSION' does not match VERSION ($REPO_VERSION)"

# Reuse the finished-product checks. This also catches a stale build.noindex
# left from another version before it can be uploaded.
./Scripts/check-bundle.sh "$APP"

for artifact in "$ZIP" "$DMG"; do
    [ -s "$artifact" ] || fail "missing or empty release artifact: $artifact"
done

# A non-empty ZIP of the wrong shape would only be discovered by someone
# downloading it. Check that it carries the app executable; ditto preserves
# the rest of the bundle.
unzip -tq "$ZIP" >/dev/null || fail "damaged archive: $ZIP"
unzip -p "$ZIP" Pulse.app/Contents/MacOS/Pulse | cmp -s - "$APP/Contents/MacOS/Pulse" \
    || fail "$ZIP does not contain the checked executable"
hdiutil verify "$DMG" -quiet || fail "damaged disk image: $DMG"

case "$VERSION" in
    *-*)
        echo "Release preflight OK: pre-release $VERSION — Sparkle signing is skipped (feed unchanged)."
        exit 0
        ;;
esac

./Scripts/appcast.py --preflight "$ZIP"

echo "Release preflight OK: Pulse $VERSION — bundle, artifacts and Sparkle signing are ready."
