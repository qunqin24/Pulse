// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import AppKit
import SwiftUI

/// When pointer samples should be taken and which ones change the view.
///
/// Kept separate from AppKit so the start/stop, deduplication and resampling
/// rules can be tested without a window, a timer or the real pointer. Hiding
/// only stops sampling: it never calls back into SwiftUI.
struct PointerSampleState {
    enum Outcome: Equatable {
        case skipped
        case report(CGPoint?)
    }

    private(set) var isActive = false
    private var lastReported: CGPoint??

    /// Changes the sampling state. Returns `true` only on a real transition,
    /// so repeated notifications neither restart the timer nor clear the
    /// last report that keeps a resting pointer quiet.
    mutating func setActive(_ active: Bool) -> Bool {
        guard active != isActive else { return false }
        isActive = active
        // A resumed sampler must report again even if the pointer has not
        // moved while hidden; it may have left and come back.
        lastReported = nil
        return true
    }

    mutating func stop() {
        isActive = false
        lastReported = nil
    }

    mutating func reportAgain() {
        lastReported = nil
    }

    mutating func sample(_ point: CGPoint?) -> Outcome {
        guard isActive else { return .skipped }
        // A resting pointer must not churn SwiftUI state every tick.
        if let lastReported, Self.isSame(lastReported, point) { return .skipped }
        lastReported = point
        return .report(point)
    }

    private static func isSame(_ a: CGPoint?, _ b: CGPoint?) -> Bool {
        switch (a, b) {
        case (nil, nil): true
        case let (a?, b?): abs(a.x - b.x) < 1 && abs(a.y - b.y) < 1
        default: false
        }
    }
}

/// Reports where the pointer is inside the panel by sampling its position,
/// never by enter/exit events.
///
/// The point is in the tracked view's top-left space (as SwiftUI), or `nil`
/// outside the panel. Callers decide what counts as "on the panel": most of
/// the window is transparent, so its frame is no answer.
///
/// Exit events are unusable here: views animating under a stationary pointer
/// fire spurious exits, closing the card puts the pointer back on a ring,
/// which reopens it, in a loop. See Docs/ui/input.md.
///
/// Sampling stops while AppKit reports the window ordered out or off screen,
/// and resumes with a fresh report when it is visible again.
///
/// Attach as a background of a view that fills the panel.
struct PanelPointerWatcher: NSViewRepresentable {
    let onChange: (CGPoint?) -> Void
    /// Answers where the pointer is now, in the same space, between samples.
    var probe: PointerProbe?

    func makeNSView(context: Context) -> WatcherView {
        let view = WatcherView()
        view.onChange = onChange
        probe?.view = view
        return view
    }

    func updateNSView(_ view: WatcherView, context: Context) {
        view.onChange = onChange
        probe?.view = view
    }

    static func dismantleNSView(_ view: WatcherView, coordinator: ()) {
        view.tearDown()
    }

    final class WatcherView: NSView {
        var onChange: ((CGPoint?) -> Void)?

        override var isFlipped: Bool { true }

        private static let interval: TimeInterval = 0.15

        private var timer: Timer?
        private var state = PointerSampleState()
        /// Read from `deinit`, which is nonisolated, like the controller's observer.
        nonisolated(unsafe) private var visibilityObserver: (any NSObjectProtocol)?
        private weak var observedWindow: NSWindow?

        /// AppKit's two answers for whether the window is really on screen:
        /// ordered in, and not fully occluded. An ordered-out window is not
        /// visible even though the view still belongs to it.
        static func shouldSample(orderedIn: Bool, onScreen: Bool) -> Bool {
            orderedIn && onScreen
        }

        deinit {
            if let visibilityObserver { NotificationCenter.default.removeObserver(visibilityObserver) }
        }

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            observeWindow()
            syncSampling()
        }

        fileprivate var isWindowVisible: Bool {
            guard let window else { return false }
            return Self.shouldSample(
                orderedIn: window.isVisible,
                onScreen: window.occlusionState.contains(.visible)
            )
        }

        private func observeWindow() {
            guard let window else {
                stopObservingWindow()
                return
            }
            // `viewDidMoveToWindow` can fire again for the same window. Keep one
            // observer per window instead of stacking registrations.
            if observedWindow === window, visibilityObserver != nil { return }
            stopObservingWindow()
            observedWindow = window
            visibilityObserver = NotificationCenter.default.addObserver(
                forName: NSWindow.didChangeOcclusionStateNotification,
                object: window,
                queue: .main
            ) { [weak self] _ in
                MainActor.assumeIsolated { self?.syncSampling() }
            }
        }

        private func stopObservingWindow() {
            if let visibilityObserver { NotificationCenter.default.removeObserver(visibilityObserver) }
            visibilityObserver = nil
            observedWindow = nil
        }

        private func syncSampling() {
            let visible = isWindowVisible
            guard state.setActive(visible) else { return }
            if visible { start() } else { stopTimer() }
        }

        /// Tears down the view when SwiftUI removes it: no timer, observer or
        /// remembered pointer left behind.
        func tearDown() {
            stopObservingWindow()
            stopTimer()
            state.stop()
        }

        private func stopTimer() {
            timer?.invalidate()
            timer = nil
        }

        private func start() {
            guard timer == nil else { return }

            let timer = Timer.scheduledTimer(withTimeInterval: Self.interval, repeats: true) { [weak self] _ in
                MainActor.assumeIsolated { self?.sample() }
            }
            // Keep sampling while menus or other modal run loops are up.
            RunLoop.main.add(timer, forMode: .common)
            self.timer = timer
        }

        /// Makes the next sample report wherever the pointer is, even where
        /// it was last reported. See `PointerProbe.reportAgain`.
        func reportAgain() {
            state.reportAgain()
        }

        /// The pointer now, or nil off the panel. Not throttled or deduplicated.
        func currentPoint() -> CGPoint? {
            guard let window else { return nil }
            let local = convert(window.convertPoint(fromScreen: NSEvent.mouseLocation), from: nil)
            return bounds.contains(local) ? local : nil
        }

        private func sample() {
            guard window != nil else { return }
            let point = currentPoint()

            switch state.sample(point) {
            case .skipped:
                return
            case .report(let point):
                onChange?(point)
            }
        }
    }
}

/// Where the pointer is at this moment, for a decision that cannot wait for
/// the next sample: the last one reported can be 150ms old, which is most of
/// `PanelIntent.notchDwell`, so a pointer that had already left would still
/// read as inside.
@MainActor
final class PointerProbe {
    fileprivate weak var view: PanelPointerWatcher.WatcherView?

    func current() -> CGPoint? { view?.currentPoint() }

    /// Whether anybody can see the panel, by the rule the sampling itself keeps.
    var isOnScreen: Bool { view?.isWindowVisible ?? false }

    /// Has the next sample report the pointer even if it has not moved.
    ///
    /// **Samples are deduplicated, so whatever opens the panel by another path
    /// must call this.** A tracking-area enter that arrives late (busy main
    /// thread, ring crossed between samples) lands after the sampler already
    /// reported "gone"; every later sample is the same "gone", so the card
    /// stayed open until the pointer came back and left again.
    func reportAgain() { view?.reportAgain() }
}
