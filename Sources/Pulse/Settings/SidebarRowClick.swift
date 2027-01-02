// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import AppKit
import SwiftUI

/// Reports a mouse press on the list row behind a view, selected or not.
///
/// A `List` says nothing about a press on the row already selected, and a tap
/// gesture on a row can take the press from the list. This only watches: every
/// event goes on to the list unchanged.
struct SidebarRowClick: NSViewRepresentable {
    let action: @MainActor () -> Void

    func makeNSView(context: Context) -> SidebarRowClickView { SidebarRowClickView() }

    func updateNSView(_ view: SidebarRowClickView, context: Context) { view.action = action }

    static func dismantleNSView(_ view: SidebarRowClickView, coordinator: ()) { view.stop() }
}

final class SidebarRowClickView: NSView {
    var action: (@MainActor () -> Void)?
    private var monitor: Any?

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        stop()
        guard window != nil else { return }
        monitor = NSEvent.addLocalMonitorForEvents(matching: .leftMouseDown) { [weak self] event in
            MainActor.assumeIsolated { self?.handle(event) }
            return event
        }
    }

    func stop() {
        if let monitor { NSEvent.removeMonitor(monitor) }
        monitor = nil
    }

    /// Never the press itself, which is the list's.
    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    func handle(_ event: NSEvent) {
        guard event.window === window, window != nil, !isHiddenOrHasHiddenAncestor else { return }
        // The whole row, not only what is drawn in it.
        let row = sequence(first: self as NSView, next: \.superview).first { $0 is NSTableRowView } ?? self
        if row.bounds.contains(row.convert(event.locationInWindow, from: nil)) { action?() }
    }
}
