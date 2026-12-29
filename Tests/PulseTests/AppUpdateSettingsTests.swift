// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import AppKit
import Foundation
import Testing
@testable import Pulse

@Suite("Update settings")
@MainActor
struct AppUpdateSettingsTests {
    @Test("The interval is one Sparkle accepts, and any other figure shows as the nearest choice", arguments: [
        (0, .hour), (3600, .hour), (7200, .twoHours), (4 * 3600 - 1, .twoHours), (5 * 3600, .sixHours),
        (86_400, .day), (3 * 86_400, .threeDays), (7 * 86_400, .week), (90 * 86_400, .week),
    ] as [(TimeInterval, AppUpdate.CheckInterval)])
    func interval(_ seconds: TimeInterval, _ choice: AppUpdate.CheckInterval) {
        #expect(AppUpdate.CheckInterval(closestTo: seconds) == choice)
        // Sparkle raises anything shorter to an hour.
        #expect(AppUpdate.CheckInterval.allCases.allSatisfy { $0.seconds >= 3600 })
    }

    @Test("The bundle is built with the interval Settings calls the default, and installs nothing by itself")
    func bundle() throws {
        let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        let script = try String(contentsOf: root.appending(path: "Scripts/bundle.sh"), encoding: .utf8)
        #expect(script.contains("<key>SUScheduledCheckInterval</key><integer>\(Int(AppUpdate.CheckInterval.default.seconds))</integer>"))
        #expect(script.contains("<key>SUAutomaticallyUpdate</key><false/>"))
    }

    @Test("A version Sparkle let go of is not kept waiting, so its button asks again")
    func abandoned() {
        let update = AppUpdate()
        var installed = 0
        update.downloaded("9.9.9") { installed += 1 }
        #expect(update.ready?.version == "9.9.9" && update.newer == update.ready)
        // Installing by itself is off here, and the row must not promise it.
        #expect(!update.installsWhenIdle)
        update.check()
        #expect(installed == 1)
        update.endCycle()
        #expect(update.ready == nil && update.newer?.version == "9.9.9")
        update.check()
        #expect(installed == 1)
    }

    @Test("A window hidden with Pulse still holds an update back")
    func hidden() {
        _ = NSApplication.shared
        let window = WindowCapture.ActiveWindow(contentRect: NSRect(origin: WindowCapture.offscreen, size: CGSize(width: 80, height: 80)), styleMask: .titled, backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        #expect(!DockPresence.holdsWindow([window], hidden: false, before: false))
        window.orderBack(nil)
        #expect(DockPresence.holdsWindow([window], hidden: false, before: false))
        window.orderOut(nil)
        #expect(DockPresence.holdsWindow([window], hidden: true, before: true))
        #expect(!DockPresence.holdsWindow([window], hidden: true, before: false))
        #expect(!DockPresence.holdsWindow([window], hidden: false, before: true))
    }

    @Test("Outside a bundle there is nothing to switch on")
    func unbundled() {
        let update = AppUpdate()
        update.installsAutomatically = true
        update.checkInterval = .week
        #expect(!update.canCheck && !update.installsAutomatically && update.ready == nil)
        #expect(update.checkInterval == .default)
    }
}
