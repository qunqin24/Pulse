#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/../core"
export MACOSX_DEPLOYMENT_TARGET=14.0
export CARGO_TARGET_DIR="$PWD/target"
out="$PWD/../build.noindex/Rust"
# Both exist from the start: the linker warns about a search path that does
# not, and a build with a warning stops a release.
mkdir -p "$out/release"
if [[ ${1:-} == --universal ]]; then
    # Stripping host proc macros can produce an unaligned LINKEDIT string
    # pool on newer macOS. The final executable is linked by SwiftPM.
    export CARGO_PROFILE_RELEASE_STRIP=none
    for target in aarch64-apple-darwin x86_64-apple-darwin; do
        cargo build --locked --release --target "$target" -p pulse-ffi
    done
    lipo -create target/{aarch64,x86_64}-apple-darwin/release/libpulse_ffi.a -output "$out/release/libpulse_ffi.a"
else
    cargo build --locked -p pulse-ffi
    # SwiftPM's new build system links a debug build against the release
    # folder first, so an older release library there hides new exports.
    rm -f "$out/release/libpulse_ffi.a"
    cp target/debug/libpulse_ffi.a "$out/libpulse_ffi.a"
fi
if [[ ${1:-} == --bindings ]]; then
    cargo run --locked --manifest-path tools/bindgen/Cargo.toml -- generate --no-format \
        --language swift --out-dir "$out" target/debug/libpulse_ffi.dylib
    mkdir -p ../Sources/{PulseRust,pulse_ffiFFI}
    clean() { perl -0777 -pe 's/[ \t]+$//mg; s/\s+\z/\n/' "$1" > "$2"; }
    clean "$out/pulse_ffi.swift" ../Sources/PulseRust/pulse_ffi.swift
    clean "$out/pulse_ffiFFI.h" ../Sources/pulse_ffiFFI/pulse_ffiFFI.h
    clean "$out/pulse_ffiFFI.modulemap" ../Sources/pulse_ffiFFI/module.modulemap
fi
