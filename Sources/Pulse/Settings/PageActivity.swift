// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import SwiftUI

/// Whether a settings page is the one showing.
///
/// `PageDeck` keeps a page after it is left, so the page neither disappears nor
/// has its tasks cancelled. What has to stop, save or start again with the page
/// follows this instead, through the modifiers below.
@MainActor
@Observable
final class PageActivity {
    var isShowing = true
    /// The navigation request this page answers by going back to its top.
    var requestID: UUID?
}

extension EnvironmentValues {
    /// Nil outside the settings window, where a view that is there is showing.
    @Entry var pageActivity: PageActivity?
}

extension View {
    /// `.task(id:)` for a kept page: cancelled when the page is left, started
    /// again when it is back.
    func pageTask<ID: Equatable>(
        id: ID, _ action: @escaping @MainActor () async -> Void
    ) -> some View {
        modifier(PageTask(id: id, action: action))
    }

    func pageTask(_ action: @escaping @MainActor () async -> Void) -> some View {
        pageTask(id: true, action)
    }

    /// `.onAppear` for a kept page: every time it is shown, not only the first.
    func onPageShown(_ action: @escaping @MainActor () -> Void) -> some View {
        modifier(PageChange(shown: action, left: {}))
    }

    /// `.onDisappear` for a kept page: when it is left, or taken down while showing.
    func onPageLeft(_ action: @escaping @MainActor () -> Void) -> some View {
        modifier(PageChange(shown: {}, left: action))
    }
}

private struct PageTask<ID: Equatable>: ViewModifier {
    @Environment(\.pageActivity) private var activity
    let id: ID
    let action: @MainActor () async -> Void

    private struct Key: Equatable {
        let id: ID
        let isShowing: Bool
    }

    func body(content: Content) -> some View {
        let isShowing = activity?.isShowing ?? true
        content.task(id: Key(id: id, isShowing: isShowing)) {
            if isShowing { await action() }
        }
    }
}

private struct PageChange: ViewModifier {
    @Environment(\.pageActivity) private var activity
    let shown: @MainActor () -> Void
    let left: @MainActor () -> Void

    func body(content: Content) -> some View {
        let isShowing = activity?.isShowing ?? true
        content
            .onAppear { if isShowing { shown() } }
            .onDisappear { if isShowing { left() } }
            .onChange(of: isShowing) { _, isShowing in
                if isShowing { shown() } else { left() }
            }
    }
}
