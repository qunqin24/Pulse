#!/bin/bash
#
# Assembles Pulse.app from the SwiftPM build.
#
# Pulse has no Xcode project on purpose — it is a plain package, and this is
# what turns the package's bare executable into something macOS treats as an
# app. That matters for more than tidiness: without a bundle there is no
# version number to compare against (so no update check), `SMAppService` cannot
# register a login item, and there is nothing to hand anyone but a build folder.
#
#   ./Scripts/bundle.sh            → build.noindex/Pulse.app
#   ./Scripts/bundle.sh --zip      → and build.noindex/Pulse-<version>.zip to attach
#                                    to the release
#   ./Scripts/bundle.sh --open     → and reveal it in Finder
#
# The version comes from the VERSION file, which is the single source of truth:
# tag the release `v$(cat VERSION)` so the update check — which reads GitHub's
# latest release tag — is comparing like with like.

set -euo pipefail

cd "$(dirname "$0")/.."

VERSION="$(tr -d '[:space:]' < VERSION)"
APP="build.noindex/Pulse.app"
BUNDLE_ID="io.github.qunqin24.Pulse"
FEED_URL="https://raw.githubusercontent.com/qunqin24/Pulse/main/appcast.xml"
# Public half of the EdDSA key updates are signed with. Safe to commit — it is
# what *verifies* an update, and Sparkle refuses anything not signed by its
# private half. See Scripts/appcast.py.
PUBLIC_KEY="$(tr -d '[:space:]' < Scripts/sparkle-public-key.txt)"

echo "Building Pulse $VERSION (universal)…"

# macOS picks which design an app gets from the SDK version recorded in its
# binary's LC_BUILD_VERSION, not from the version it is running on. Below 26 it
# draws the pre-Tahoe controls, and no Info.plist key opts back in. Liquid
# Glass (`glassEffect`) needs the same SDK to compile at all.
#
# The stamp itself is set in Package.swift, so that every way of building this
# package agrees — including running it from Xcode, which does not come
# through here. What this script adds is the check: read the stamp back off
# every slice after linking and refuse to package anything below 26.
#
# That check is here rather than left to the flag because the failure is
# silent. SwiftPM stamped the deployment target into that field under one
# toolchain and the real SDK under the previous one, with no error either way
# — what shipped was simply an app drawn the old way, which no build log and
# no test would have caught. See Docs/decisions/sdk-stamp-and-appearance.md.
SDK_VERSION="$(xcrun --sdk macosx --show-sdk-version)"

if [ "${SDK_VERSION%%.*}" -lt 26 ]; then
    echo "Need the macOS 26 SDK or newer to build a release; found $SDK_VERSION." >&2
    echo "Point xcode-select at an Xcode that ships it." >&2
    exit 1
fi

echo "  SDK $SDK_VERSION"

# Both architectures, so the same download runs on Apple Silicon and Intel.
bash Scripts/build-rust.sh --universal
swift build -c release --product Pulse --arch arm64 --arch x86_64

BUILT="$(swift build -c release --product Pulse --arch arm64 --arch x86_64 --show-bin-path)"

for arch in arm64 x86_64; do
    stamped="$(otool -arch "$arch" -l "$BUILT/Pulse" \
        | awk '/LC_BUILD_VERSION/{f=1} f&&/^ *sdk /{print $2; exit}')"
    if [ -z "$stamped" ] || [ "${stamped%%.*}" -lt 26 ]; then
        echo "The $arch slice records sdk ${stamped:-none}, so macOS would draw it the old way." >&2
        echo "Package.swift's linkerSettings are no longer taking effect." >&2
        exit 1
    fi
done

rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"

# Spotlight indexes an .app wherever it finds one, so a build sitting in the
# project folder turns up in Launchpad and search beside the installed copy —
# two identical Pulses, and no way to tell which is which. It is the directory's
# `.noindex` suffix that Spotlight actually honours; this marker was tried on
# its own and did not work, and is kept only as a second line. Do not rely on
# it, and do not rename the directory. See Docs/releasing.md.
touch "build.noindex/.metadata_never_index"

cp "$BUILT/Pulse" "$APP/Contents/MacOS/Pulse"

# The package's resource bundle carries the provider marks and both .lproj
# folders. `Bundle.module` looks in the main bundle's Resources, so this is
# where it has to land — the app is silently English with no icons without it.
cp -R "$BUILT/Pulse_Pulse.bundle" "$BUILT/KubaiIcons_KubaiIcons.bundle" "$APP/Contents/Resources/"
# The icon is an Icon Composer document, compiled the way Xcode would: an
# Assets.car that macOS 26 draws as Liquid Glass — light, dark, clear and
# tinted — and an AppIcon.icns that actool flattens for the systems before it.
# A hand-made .icns alone is drawn by macOS 26 as a flat picture set inside the
# system's own squircle. Needs Xcode 26 or later; CI is on it for the SDK.
xcrun actool AppIcon/AppIcon.icon \
    --compile "$APP/Contents/Resources" \
    --platform macosx --target-device mac \
    --minimum-deployment-target 14.0 \
    --app-icon AppIcon \
    --output-partial-info-plist "$(mktemp -t pulse-icon)" \
    --errors --warnings >/dev/null

# A ready-to-copy developer kit. Never ship local npm dependencies or build output.
mkdir -p "$APP/Contents/Resources/Integrations/raycast"
cp Integrations/pulse-status.sh Integrations/pulse-sketchybar.sh "$APP/Contents/Resources/Integrations/"
cp Integrations/raycast/package.json Integrations/raycast/package-lock.json Integrations/raycast/tsconfig.json "$APP/Contents/Resources/Integrations/raycast/"
cp -R Integrations/raycast/src Integrations/raycast/assets Integrations/raycast/tests "$APP/Contents/Resources/Integrations/raycast/"

# The notices of what the binary carries go with it. zstd's BSD licence asks
# for its notice "in the documentation and/or other materials provided with
# the distribution", and Sparkle's and Lobe Icons' MIT ones for theirs in every
# copy; the .app (and the ZIP and DMG made from it) is that copy, and the
# repository is not shipped with it. Checked before it is copied, so a notices
# file that has lost a section stops the build instead of shipping without it.
# Keep the headings in step with what is bundled; see Docs/releasing.md.
NOTICES="THIRD_PARTY_NOTICES.md"
if [ ! -f "$NOTICES" ]; then
    echo "$NOTICES is missing; the bundle would ship without its third-party licences." >&2
    exit 1
fi
for section in "## Kubai Icons" "## Lobe Icons" "## Sparkle" "## Zstandard"; do
    if ! grep -qxF "$section" "$NOTICES" 2>/dev/null; then
        echo "$NOTICES has no '$section' section; the bundle would ship without that licence." >&2
        exit 1
    fi
done
if ! grep -qF "For Zstandard software" "$NOTICES"; then
    echo "$NOTICES no longer carries zstd's BSD licence text." >&2
    exit 1
fi
cp "$NOTICES" "$APP/Contents/Resources/$NOTICES"
# The Rust core's libraries, from the packages just linked.
python3 Scripts/library-licences.py mac "$APP/Contents/Resources/THIRD_PARTY_LICENSES.txt"

# Sparkle has to travel inside the app. SwiftPM links the executable against
# the framework but has no app to put it in, which is why a `swift run` build
# cannot update itself and `AppUpdate` doesn't start the updater there.
FRAMEWORK="$(find .build/artifacts -maxdepth 6 -type d -name 'Sparkle.framework' | head -1)"
if [ -z "$FRAMEWORK" ]; then
    echo "Sparkle.framework not found — run 'swift build' so SwiftPM fetches it." >&2
    exit 1
fi
mkdir -p "$APP/Contents/Frameworks"
cp -R "$FRAMEWORK" "$APP/Contents/Frameworks/"

# The executable looks for it at @rpath; SwiftPM only ever pointed that at the
# build directory, so without this the app launches into a dyld failure.
install_name_tool -add_rpath "@executable_path/../Frameworks" "$APP/Contents/MacOS/Pulse" 2>/dev/null || true

cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>Pulse</string>
    <key>CFBundleDisplayName</key><string>Pulse</string>
    <key>CFBundleExecutable</key><string>Pulse</string>
    <key>CFBundleIdentifier</key><string>$BUNDLE_ID</string>
    <key>CFBundleIconFile</key><string>AppIcon</string>
    <!-- Points at the asset catalog's icon; without it macOS falls back to
         the flattened .icns and the glass is never drawn. -->
    <key>CFBundleIconName</key><string>AppIcon</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
    <!-- Without this the app is English on a Chinese Mac. The strings ship
         correctly inside Pulse_Pulse.bundle, but CFBundle resolves a nested
         bundle's language against the *main* bundle's declared localizations:
         with none declared, Bundle.module.preferredLocalizations comes back
         ["en"] under AppleLanguages ("zh-Hans-CN") and every lookup returns
         the English key. Declaring them here flips it to ["zh-Hans"]. Keep in
         step with Sources/Pulse/Resources/*.lproj. -->
    <key>CFBundleDevelopmentRegion</key><string>en</string>
    <key>CFBundleLocalizations</key>
    <array>
        <string>en</string>
        <string>zh-Hans</string>
        <string>zh-Hant</string>
        <string>ja</string>
        <string>ko</string>
        <string>ru</string>
    </array>
    <key>CFBundleShortVersionString</key><string>$VERSION</string>
    <key>CFBundleVersion</key><string>$VERSION</string>
    <key>LSMinimumSystemVersion</key><string>14.0</string>
    <!-- A menu bar app: no Dock icon, and no flash of one at launch. The code
         also sets .accessory, but that runs after the Dock has already been
         told what to show. -->
    <key>LSUIElement</key><true/>
    <key>CFBundleURLTypes</key>
    <array><dict>
        <key>CFBundleURLName</key><string>$BUNDLE_ID.navigation</string>
        <key>CFBundleURLSchemes</key><array><string>pulse</string></array>
        <key>CFBundleTypeRole</key><string>Viewer</string>
    </dict></array>
    <key>NSHighResolutionCapable</key><true/>
    <key>NSHumanReadableCopyright</key><string>github.com/qunqin24/Pulse</string>
    <key>SUFeedURL</key><string>$FEED_URL</string>
    <key>SUPublicEDKey</key><string>$PUBLIC_KEY</string>
    <!-- Checked on a schedule without asking first. Sparkle would normally put
         up a permission prompt, but Pulse is an .accessory app whose panel
         never becomes key, so that window can open behind everything and go
         unanswered. The toggle is in Settings instead, where it can be found. -->
    <key>SUEnableAutomaticChecks</key><true/>
    <!-- Two hours, against Sparkle's default of one day. A day is sized for
         apps that ship every few months; this one ships fixes for things it
         is doing wrong right now, and a user burning a core on a bug that was
         fixed yesterday should not have to wait out the rest of the day to
         hear about it. Sparkle clamps anything under an hour, and the check
         is measured from the last one rather than from launch, so this is at
         most twelve requests a day and usually fewer.
         The default only: Settings has the choice (AppUpdate.CheckInterval). -->
    <key>SUScheduledCheckInterval</key><integer>7200</integer>
    <!-- Downloading and installing on its own is off until the user turns it
         on in Settings: by default an update is offered. -->
    <key>SUAutomaticallyUpdate</key><false/>
</dict>
</plist>
PLIST

# Unsigned builds are quarantined on download and refused by Gatekeeper. An
# ad-hoc signature does not fix that — only a Developer ID and notarisation do
# — but it does keep macOS from complaining about a *damaged* bundle when the
# app is moved or the binary is touched.
# Inside out: a nested bundle signed after its container invalidates the
# container's signature, and Sparkle brings several of them (XPC services and
# its own updater app).
codesign --force --deep --sign - "$APP/Contents/Frameworks/Sparkle.framework"
codesign --force --deep --sign - "$APP"

# Read back from the finished bundle, after signing, as the SDK stamp is: what
# is zipped and put on the DMG is this folder. The check is shared with CI and
# release preflight so there is one definition of a shippable bundle.
./Scripts/check-bundle.sh "$APP"

echo "→ $APP"

# `ditto`, not `zip`: an app bundle carries symlinks and resource forks that a
# plain zip quietly flattens, and the unzipped copy then refuses to launch.
if [ "${1:-}" = "--zip" ]; then
    ZIP="build.noindex/Pulse-$VERSION.zip"
    rm -f "$ZIP"
    ditto -c -k --keepParent "$APP" "$ZIP"
    echo "→ $ZIP"
fi

[ "${1:-}" = "--open" ] && open -R "$APP"
exit 0
