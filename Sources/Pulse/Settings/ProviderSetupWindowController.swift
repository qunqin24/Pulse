// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import AppKit
import SwiftUI

/// A regular window so closing the chooser leaves the menu bar usable.
@MainActor
final class ProviderSetupWindowController: NSObject, NSWindowDelegate {
    private let settings: AppSettings
    private let providers: Set<Provider>
    private let isInitial: Bool
    private let window: NSWindow
    private let closed: @MainActor () -> Void
    /// The first choice was made here, so the window stays to say where the panel is.
    private(set) var saysWhere = false

    init(
        settings: AppSettings, placement: PanelPlacement, providers: Set<Provider>, isInitial: Bool,
        closed: @escaping @MainActor () -> Void
    ) {
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 700, height: 620),
            styleMask: [.titled, .closable, .resizable],
            backing: .buffered, defer: false
        )
        self.window = window
        self.closed = closed
        self.settings = settings
        self.providers = providers
        self.isInitial = isInitial
        super.init()
        window.delegate = self
        window.isReleasedWhenClosed = false
        let ordered = providers.sorted {
            let left = settings.detectedProviders.contains($0)
            let right = settings.detectedProviders.contains($1)
            if left != right { return left }
            return $0.displayName.localizedStandardCompare($1.displayName) == .orderedAscending
        }
        window.contentView = NSHostingView(rootView: ProviderSetupView(
            settings: settings, providers: ordered, isInitial: isInitial, placement: placement,
            finish: { [weak self] selected in self?.choose(selected) },
            dismiss: { [weak window] in window?.close() }
        ))
        refreshTitle()
    }

    func show() {
        NSApp.activate(ignoringOtherApps: true)
        window.center()
        window.makeKeyAndOrderFront(nil)
    }

    func close() { window.close() }

    /// What **Done** does with the boxes that are checked.
    func choose(_ selected: Set<Provider>) {
        guard !isInitial || !selected.isEmpty else { return }
        if isInitial, settings.isPanelVisible { saysWhere = true } else { window.close() }
        settings.selectProviders(selected.intersection(providers))
    }

    func windowWillClose(_ notification: Notification) {
        saysWhere = false
        closed()
    }

    func refreshTitle() {
        window.title = .localized("Choose services to monitor")
    }
}
