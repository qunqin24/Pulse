// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import AppKit
import SwiftUI

/// Reports when the pointer enters the view it is attached to (as a background).
///
/// SwiftUI's `.onHover` tracks only while the app is active, and Pulse is an
/// `.accessory` app behind a panel that never becomes key, so it stays silent.
/// An `.activeAlways` tracking area reports regardless of the frontmost app.
///
/// Only entering is reported, deliberately. Views appearing or animating under
/// a stationary pointer fire spurious exits; closing the card on one puts the
/// pointer back on a ring, which reopens it, in a loop. Leaving is decided by
/// `PanelPointerWatcher` sampling the real pointer. See Docs/ui/input.md.
struct PointerEntryReporter: NSViewRepresentable {
    let onEnter: () -> Void

    func makeNSView(context: Context) -> TrackingView {
        let view = TrackingView()
        view.onEnter = onEnter
        return view
    }

    func updateNSView(_ view: TrackingView, context: Context) {
        view.onEnter = onEnter
    }

    final class TrackingView: NSView {
        var onEnter: (() -> Void)?

        override func updateTrackingAreas() {
            super.updateTrackingAreas()

            // `.inVisibleRect` keeps the area sized to the view, so install it
            // once: re-adding it on every layout pass causes phantom events.
            guard trackingAreas.isEmpty else { return }

            addTrackingArea(
                NSTrackingArea(
                    rect: .zero,
                    options: [.mouseEnteredAndExited, .activeAlways, .inVisibleRect],
                    owner: self
                )
            )
        }

        override func mouseEntered(with event: NSEvent) {
            onEnter?()
        }
    }
}
