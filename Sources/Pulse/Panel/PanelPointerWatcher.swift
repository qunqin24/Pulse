// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import AppKit
import SwiftUI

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
        view.stop()
    }

    final class WatcherView: NSView {
        var onChange: ((CGPoint?) -> Void)?

        override var isFlipped: Bool { true }

        private static let interval: TimeInterval = 0.15

        private var timer: Timer?
        private var lastReported: CGPoint??

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            window == nil ? stop() : start()
        }

        func stop() {
            timer?.invalidate()
            timer = nil
            lastReported = nil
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
            lastReported = nil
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

            // A resting pointer must not churn SwiftUI state every tick.
            if let lastReported, Self.isSame(lastReported, point) { return }

            lastReported = point
            onChange?(point)
        }

        private static func isSame(_ a: CGPoint?, _ b: CGPoint?) -> Bool {
            switch (a, b) {
            case (nil, nil): true
            case let (a?, b?): abs(a.x - b.x) < 1 && abs(a.y - b.y) < 1
            default: false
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

    /// Has the next sample report the pointer even if it has not moved.
    ///
    /// **Samples are deduplicated, so whatever opens the panel by another path
    /// must call this.** A tracking-area enter that arrives late (busy main
    /// thread, ring crossed between samples) lands after the sampler already
    /// reported "gone"; every later sample is the same "gone", so the card
    /// stayed open until the pointer came back and left again.
    func reportAgain() { view?.reportAgain() }
}
