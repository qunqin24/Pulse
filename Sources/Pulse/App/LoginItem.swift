// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation
import ServiceManagement

/// Starting Pulse when the user logs in, by one of two routes.
///
/// - `SMAppService.mainApp` is the supported API and the one System Settings
///   shows under Login Items, but it only works for an app in a real `.app`
///   bundle. Run as a bare executable — which is what `swift run Pulse`
///   produces — it reports `notFound` and registration cannot succeed.
/// - So when there is no bundle, a launch agent is written to
///   `~/Library/LaunchAgents` instead. launchd reads that directory at login,
///   so nothing has to be loaded for it to take effect next time.
///
/// The agent deliberately does **not** set `KeepAlive`: quitting Pulse should
/// leave it quit until the next login, not have it immediately restarted.
enum LoginItem {
    /// Whether this build is an app bundle, and so can use the modern route.
    static var usesAppService: Bool {
        Bundle.main.bundleIdentifier != nil && Bundle.main.bundlePath.hasSuffix(".app")
    }

    enum State: Equatable {
        case on
        case off
        /// Registered, but macOS wants the user to approve it in System
        /// Settings before it will actually run.
        case needsApproval
    }

    static var state: State {
        guard usesAppService else {
            return FileManager.default.fileExists(atPath: agentURL.path) ? .on : .off
        }

        return switch SMAppService.mainApp.status {
        case .enabled: .on
        case .requiresApproval: .needsApproval
        default: .off
        }
    }

    static var isEnabled: Bool { state != .off }

    /// The state as last read, for Settings to draw at once.
    @MainActor private(set) static var lastKnown: State?

    /// `state`, read off the main thread, and kept as `lastKnown`.
    ///
    /// **Never read `state` from a view's body.** `SMAppService.status` is a
    /// synchronous round trip to `smd`: measured 2026-12-19 at 50–150 ms each
    /// time, and the General pane asked twice per render, so every visit to it
    /// held the main thread for about 200 ms and clicks in the sidebar went
    /// unanswered.
    @MainActor
    @discardableResult
    static func refreshState() async -> State {
        let state = await Task.detached(priority: .userInitiated) { Self.state }.value
        lastKnown = state
        return state
    }

    @discardableResult
    static func setEnabled(_ enabled: Bool) -> Bool {
        guard usesAppService else {
            return enabled ? writeAgent() : removeAgent()
        }

        do {
            if enabled {
                try SMAppService.mainApp.register()
            } else {
                try SMAppService.mainApp.unregister()
            }
            return true
        } catch {
            return false
        }
    }

    /// Turns it on the first time Pulse runs, and never again.
    ///
    /// The flag stops this from fighting the user: switching it off, here or in
    /// System Settings, has to stick.
    static func applyDefaultOnFirstRun() {
        let defaults = UserDefaults.standard
        guard !defaults.bool(forKey: Key.decided) else { return }
        defaults.set(true, forKey: Key.decided)
        setEnabled(true)
    }

    /// Hands a launch agent over to the supported route once there is a bundle
    /// to register.
    ///
    /// A build that became an app bundle leaves its old agent behind, naming the
    /// loose binary, so at login launchd starts the old build *and*
    /// `SMAppService` the new one. The agent existing proves it was switched on,
    /// so that decision is moved across, not dropped.
    static func adoptBundleIfNeeded() {
        guard usesAppService, FileManager.default.fileExists(atPath: agentURL.path) else { return }

        _ = removeAgent()
        setEnabled(true)
    }

    /// Rebuilding moves the executable, which leaves the agent pointing at a
    /// binary that is no longer there. Same problem, and same fix, as
    /// `StatusLineHook.repairPathIfNeeded`.
    static func repairPathIfNeeded() {
        guard !usesAppService, FileManager.default.fileExists(atPath: agentURL.path) else { return }

        guard
            let data = try? Data(contentsOf: agentURL),
            let plist = try? PropertyListSerialization.propertyList(from: data, format: nil) as? [String: Any],
            let arguments = plist["ProgramArguments"] as? [String],
            arguments.first != Bundle.main.executablePath
        else { return }

        _ = writeAgent()
    }

    private static let label = "com.pulse.launch-at-login"

    private static var agentURL: URL {
        URL(fileURLWithPath: NSHomeDirectory())
            .appending(path: "Library/LaunchAgents/\(label).plist")
    }

    private static func writeAgent() -> Bool {
        guard let executable = Bundle.main.executablePath else { return false }

        let plist: [String: Any] = [
            "Label": label,
            "ProgramArguments": [executable],
            "RunAtLoad": true
        ]

        guard let data = try? PropertyListSerialization.data(
            fromPropertyList: plist, format: .xml, options: 0
        ) else { return false }

        try? FileManager.default.createDirectory(
            at: agentURL.deletingLastPathComponent(), withIntermediateDirectories: true
        )
        return (try? data.write(to: agentURL, options: .atomic)) != nil
    }

    private static func removeAgent() -> Bool {
        guard FileManager.default.fileExists(atPath: agentURL.path) else { return true }
        return (try? FileManager.default.removeItem(at: agentURL)) != nil
    }

    private enum Key {
        static let decided = "settings.launchAtLogin.decided"
    }
}
