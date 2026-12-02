// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation
import Network
import os

/// Whether this Mac has a route out at all, as `NWPathMonitor` says (#134).
///
/// Two uses. A program Pulse starts that takes a missing network for a
/// missing login — Antigravity's `agy` — is not started without one. And the
/// moment a route comes back after none, readings are asked again
/// (`returned`): waking from sleep refreshes at once, usually before Wi-Fi has
/// rejoined, and the timer's next pass can be half an hour off.
enum NetworkPath {
    /// Posted on the main queue when a route comes back after none.
    static let returned = Notification.Name("PulseNetworkPathReturned")

    private struct State {
        var started = false
        var offline = false
    }

    private static let state = OSAllocatedUnfairLock(initialState: State())
    /// Held for the life of the process; written once, under `state`'s guard.
    nonisolated(unsafe) private static var monitor: NWPathMonitor?

    /// Only a report of no route counts. Before the first report, or with
    /// nothing watching, the network is taken to be there, so nothing is held
    /// back on a guess. `.requiresConnection` (a VPN on demand) is a route.
    static var isOffline: Bool { state.withLock { $0.offline } }

    /// Starts watching, once per process.
    static func start() {
        let first = state.withLock { state -> Bool in
            defer { state.started = true }
            return !state.started
        }
        guard first else { return }

        let monitor = NWPathMonitor()
        monitor.pathUpdateHandler = { path in
            let offline = path.status == .unsatisfied
            let cameBack = state.withLock { state -> Bool in
                defer { state.offline = offline }
                return state.offline && !offline
            }
            if cameBack {
                DispatchQueue.main.async { NotificationCenter.default.post(name: returned, object: nil) }
            }
        }
        self.monitor = monitor
        monitor.start(queue: DispatchQueue(label: "Pulse.NetworkPath"))
    }
}
