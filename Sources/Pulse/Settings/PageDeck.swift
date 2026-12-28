// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import AppKit
import SwiftUI

/// The settings window's pages, each built on its first visit and then kept:
/// going back to one hides the page showing and shows the one already built.
///
/// **AppKit does the switching.** Building a page is most of what a sidebar
/// click costs, and SwiftUI kept no cheaper: pages held at no height in a
/// `ZStack` were laid out again on every click. See `Docs/ui/settings.md`.
struct PageDeck<Page: View>: NSViewRepresentable {
    let pane: SettingsPane
    /// Changes when the page should be at its top (`SettingsNavigation.open`).
    let requestID: UUID
    /// A closed window keeps the page it was closed on and no other.
    let isWindowVisible: Bool
    /// An account that is gone takes its page with it.
    let accounts: [AccountKey]
    @ViewBuilder let page: @MainActor (SettingsPane) -> Page

    func makeNSView(context: Context) -> PageDeckView { PageDeckView() }

    func updateNSView(_ deck: PageDeckView, context: Context) {
        let icons = context.environment.extensionIcons
        deck.show(pane, requestID: requestID) { activity in
            let view = NSHostingView(rootView: page(pane)
                .environment(\.pageActivity, activity)
                .environment(\.extensionIcons, icons))
            // The column's size is the split view's to give; a page asking
            // for its own would push the window about.
            view.sizingOptions = []
            return view
        }
        deck.discard { kept in
            guard isWindowVisible else { return true }
            guard case .account(let account) = kept else { return false }
            return !accounts.contains(account)
        }
    }

    /// Whatever the column offers; the pages scroll inside it.
    func sizeThatFits(_ proposal: ProposedViewSize, nsView: PageDeckView, context: Context) -> CGSize? {
        proposal.replacingUnspecifiedDimensions()
    }
}

@MainActor
final class PageDeckView: NSView {
    /// How many account pages are kept behind the one showing. The fixed
    /// panes are a dozen; accounts are ninety and more.
    static let keptAccounts = 5

    private struct Kept {
        let view: NSView
        let activity: PageActivity
    }

    private var pages: [SettingsPane: Kept] = [:]
    /// Account pages, the least recently shown first.
    private var accounts: [SettingsPane] = []
    private(set) var showing: SettingsPane?

    var keptPanes: Set<SettingsPane> { Set(pages.keys) }

    func show(_ pane: SettingsPane, requestID: UUID, build: (PageActivity) -> NSView) {
        if pane != showing {
            if let showing, let left = pages[showing] {
                left.activity.isShowing = false
                left.view.isHidden = true
            }
            showing = pane
            if let kept = pages[pane] {
                kept.activity.isShowing = true
                kept.view.isHidden = false
            } else {
                let activity = PageActivity()
                activity.requestID = requestID
                let view = build(activity)
                view.frame = bounds
                view.autoresizingMask = [.width, .height]
                addSubview(view)
                pages[pane] = Kept(view: view, activity: activity)
            }
            if case .account = pane {
                accounts.removeAll { $0 == pane }
                accounts.append(pane)
            }
            let behind = accounts.filter { $0 != pane }
            let old = Set(behind.dropLast(Self.keptAccounts))
            discard(where: old.contains)
        }
        if let activity = pages[pane]?.activity, activity.requestID != requestID {
            activity.requestID = requestID
        }
    }

    /// Lets go of kept pages, never of the one showing.
    func discard(where isGone: (SettingsPane) -> Bool) {
        for (pane, kept) in pages where pane != showing && isGone(pane) {
            kept.view.removeFromSuperview()
            pages[pane] = nil
            accounts.removeAll { $0 == pane }
        }
    }
}
