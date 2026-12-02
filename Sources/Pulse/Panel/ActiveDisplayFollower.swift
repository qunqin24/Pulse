// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import AppKit

/// Watches which display the pointer is on, so the panel can be moved onto it.
///
/// **The pointer is the whole definition of "active" here**, not the key
/// window or the frontmost app: an app can be focused on one display while the
/// person works on another, and window positions would need Accessibility
/// permission.
///
/// Sampled on a timer rather than event-driven: a global mouse-moved monitor
/// stops firing over this app's own windows, and a pointer that comes to rest
/// on another display emits nothing further.
@MainActor
final class ActiveDisplayFollower {
    /// The pointer has settled on a display other than the one it was last
    /// reported on, named as `PanelScreen` names them. Return `false` when the
    /// move cannot be made now (the panel is under the hand) and the same
    /// display is offered again on the next tick.
    var onEnter: ((String) -> Bool)?

    /// Fast enough that the rail has arrived by the time the pointer has
    /// crossed the bezel; it fires once per crossing, not per frame.
    private static let interval: TimeInterval = 0.25

    private var timer: Timer?
    private var lastIdentifier: String?

    var isRunning: Bool { timer != nil }

    func start() {
        guard timer == nil else { return }

        let timer = Timer.scheduledTimer(withTimeInterval: Self.interval, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { self?.sample() }
        }
        // Keep sampling while a menu or another modal run loop is up: crossing
        // to the other display with the menu bar's menu open is still crossing.
        RunLoop.main.add(timer, forMode: .common)
        self.timer = timer
    }

    func stop() {
        timer?.invalidate()
        timer = nil
        lastIdentifier = nil
    }

    /// Makes the next tick report the pointer's display even though it has
    /// not moved. For display changes: unplugging the panel's monitor leaves
    /// the pointer where it was while the panel sits on a fallback screen.
    func forgetLastDisplay() {
        lastIdentifier = nil
    }

    private func sample() {
        guard NSScreen.screens.count > 1 else { return }

        guard
            let screen = PanelScreen.containing(NSEvent.mouseLocation),
            let identifier = PanelScreen.identifier(of: screen),
            identifier != lastIdentifier
        else { return }

        if onEnter?(identifier) == false { return }
        lastIdentifier = identifier
    }
}
