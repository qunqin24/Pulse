// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
// swift-tools-version: 6.0

import PackageDescription
import Foundation

let rust = URL(fileURLWithPath: #filePath).deletingLastPathComponent().appending(path: "build.noindex/Rust")

let package = Package(
    name: "Pulse",
    // Required for the localized resources in Sources/Pulse/Resources/*.lproj.
    defaultLocalization: "en",
    platforms: [
        .macOS(.v14)
    ],
    products: [
        .executable(name: "Pulse", targets: ["Pulse"])
    ],
    dependencies: [
        .package(url: "https://github.com/kubai087/kubai-icons-swift", exact: "0.24.2"),
        // In-place updates. Sparkle needs its framework embedded in the app
        // bundle, which Scripts/bundle.sh does — a bare `swift run` build
        // links against it but has nowhere to put it, so the updater is
        // inert there. See AppUpdate.swift.
        .package(url: "https://github.com/sparkle-project/Sparkle", from: "2.6.0")
    ],
    targets: [
        .systemLibrary(name: "pulse_ffiFFI"),
        .target(name: "PulseRust", dependencies: ["pulse_ffiFFI"],
                swiftSettings: [.swiftLanguageMode(.v5)],
                linkerSettings: [
                    .unsafeFlags(["-L", rust.appending(path: "release").path], .when(configuration: .release)),
                    .unsafeFlags(["-L", rust.path]), .linkedLibrary("pulse_ffi")
                ]),
        .executableTarget(
            name: "Pulse",
            dependencies: [
                .product(name: "Sparkle", package: "Sparkle"),
                .product(name: "KubaiIcons", package: "kubai-icons-swift"),
                "CZstd", "PulseRust"
            ],
            path: "Sources/Pulse",
            resources: [
                .process("Resources"),
                // A web page the app plays offline (Docs/recap.md): its files
                // find one another by folder, which `.process` would flatten.
                .copy("YearRecap")
            ],
            linkerSettings: [
                // macOS picks which control design to draw from the SDK
                // version recorded in LC_BUILD_VERSION, not from the version
                // it is running on. Below 26 it draws the pre-Tahoe controls,
                // and no Info.plist key opts back in.
                //
                // SwiftPM records the wrong thing here: given `.macOS(.v14)`
                // above it stamps that **deployment target** into the SDK
                // field, so every build — `swift run`, `swift build`, and
                // running the package from Xcode — comes out drawn the old
                // way. Measured 2026-09-20: 14.0 draws the old controls, 26.5
                // and 27.0 both draw the current ones.
                //
                // 26.0 is the floor this app already requires (`glassEffect`
                // needs that SDK to compile at all), stated as a floor rather
                // than as whichever SDK happens to be installed, because a
                // manifest cannot ask the toolchain. Scripts/bundle.sh stamps
                // the real SDK over this for releases and then reads the
                // result back off every slice.
                .unsafeFlags(["-Xlinker", "-platform_version",
                              "-Xlinker", "macos",
                              "-Xlinker", "14.0",
                              "-Xlinker", "26.0"])
            ]
        ),
        // zstd 1.5.7's official decoder-only single-file build, for compressed
        // transcripts (Codex's archived rollouts, Zed, DeepSeek Harness).
        // macOS ships no libzstd, so it is compiled in rather than loaded.
        // Where it came from and how it was generated: Sources/CZstd/README.md.
        .target(
            name: "CZstd",
            path: "Sources/CZstd",
            exclude: ["README.md", "LICENSE"],
            sources: ["zstddeclib.c"],
            publicHeadersPath: "include"
        ),
        // Tests the executable target directly rather than through a library
        // split. Pulse is one app, not a framework with an app on top, and
        // carving the app's files into two targets to make them reachable
        // would be a refactor in service of the test runner. SwiftPM has been
        // able to `@testable import` an executable target since Swift 5.5.
        .testTarget(
            name: "PulseTests",
            // CZstd directly, too: BundledZstdTests checks which decoder runs.
            dependencies: ["Pulse", "CZstd"],
            path: "Tests/PulseTests",
            // Captured provider replies, kept as the files they arrived as so
            // a diff against a changed schema is readable.
            resources: [
                .copy("Fixtures")
            ]
        )
    ]
)
