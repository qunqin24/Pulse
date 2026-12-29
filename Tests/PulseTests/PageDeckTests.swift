import AppKit
import SwiftUI
import Testing
@testable import Pulse

/// The settings window's pages are kept once built (`PageDeck`), so what a page
/// used to do by disappearing has to happen some other way. Drawn in a real
/// window far off every display, as the screenshot suites are.
@MainActor
@Suite("Settings pages kept", .serialized)
struct PageDeckTests {
    @MainActor private final class Rig {
        let settings: AppSettings
        let navigation = SettingsNavigation()
        let window: NSWindow
        private let cleanup: () -> Void

        /// The one account switched on is never opened: a switched-off one's
        /// page reads no saved key, no conversations and no status page.
        init() throws {
            let (defaults, clean) = TestDefaults.make("page-deck")
            let folder = FileManager.default.temporaryDirectory.appendingPathComponent("page-deck-\(UUID().uuidString)")
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            settings = AppSettings(enabledAccounts: [Provider.cursor.rawValue], defaults: defaults)
            let alerts = UsageAlerts(settings: settings, file: folder.appendingPathComponent("alerts.json"),
                                     outageFile: folder.appendingPathComponent("outages.json"))
            let store = UsageStore(settings: settings, cache: UsageCache(file: folder.appendingPathComponent("usage.json")))
            _ = NSApplication.shared
            navigation.isWindowVisible = true
            window = WindowCapture.ActiveWindow(
                contentRect: NSRect(origin: WindowCapture.offscreen, size: CGSize(width: 920, height: 660)),
                styleMask: [.titled, .closable, .resizable, .fullSizeContentView], backing: .buffered, defer: false
            )
            window.isReleasedWhenClosed = false
            window.animationBehavior = .none
            let content = NSHostingView(rootView: SettingsView(
                store: store, settings: settings, placement: PanelPlacement(), update: AppUpdate(), alerts: alerts,
                shortcuts: GlobalShortcutMonitor(), navigation: navigation
            ))
            content.sceneBridgingOptions = [.toolbars, .title]
            window.contentView = content
            window.setFrameOrigin(WindowCapture.offscreen)
            cleanup = {
                clean()
                try? FileManager.default.removeItem(at: folder)
            }
            window.orderFrontRegardless()
            #expect(!NSScreen.screens.contains { $0.frame.intersects(window.frame) })
        }

        func close() {
            window.close()
            cleanup()
        }

        func settle(_ milliseconds: Int = 200) async throws {
            window.contentView?.layoutSubtreeIfNeeded()
            try await Task.sleep(for: .milliseconds(milliseconds))
        }

        func go(_ pane: SettingsPane) async throws {
            navigation.pane = pane
            try await settle()
        }

        func deck() throws -> PageDeckView {
            try #require(Self.all(in: window.contentView!).compactMap { $0 as? PageDeckView }.first)
        }

        /// The page showing's own scroll view.
        func scroll() throws -> NSScrollView {
            try #require(Self.all(in: try deck()).compactMap { $0 as? NSScrollView }
                .first { !$0.isHiddenOrHasHiddenAncestor && $0.frame.width > 400 })
        }

        func fields() throws -> [NSTextField] {
            Self.all(in: try deck()).compactMap { $0 as? NSTextField }.filter { !$0.isHiddenOrHasHiddenAncestor }
        }

        private static func all(in view: NSView) -> [NSView] { [view] + view.subviews.flatMap(all) }
    }

    @Test("A page left is kept, and closing the window keeps only the one showing")
    func kept() async throws {
        let rig = try Rig()
        defer { rig.close() }
        try await rig.settle()
        try await rig.go(.rings)
        try await rig.go(.general)
        let deck = try rig.deck()
        #expect(deck.keptPanes == [.appearance, .rings, .general])
        #expect(deck.subviews.filter { !$0.isHidden }.count == 1)

        let views = Set(deck.subviews.map(ObjectIdentifier.init))
        try await rig.go(.rings)
        #expect(Set(deck.subviews.map(ObjectIdentifier.init)) == views)

        rig.navigation.isWindowVisible = false
        try await rig.settle()
        #expect(deck.keptPanes == [.rings])
    }

    @Test("Account pages are kept only for the last few")
    func accountLimit() async throws {
        let rig = try Rig()
        defer { rig.close() }
        try await rig.settle()
        let accounts = rig.settings.orderedAccounts.filter { !rig.settings.isEnabled($0) }
            .prefix(PageDeckView.keptAccounts + 3).map(SettingsPane.account)
        for account in accounts { try await rig.go(account) }
        #expect(try rig.deck().keptPanes == Set(accounts.suffix(PageDeckView.keptAccounts + 1) + [.appearance]))
    }

    @Test("A page comes back where it was scrolled to, and a link opens it at its top")
    func scrollPosition() async throws {
        let rig = try Rig()
        defer { rig.close() }
        try await rig.settle()
        try await rig.go(.general)
        let scroll = try rig.scroll()
        let top = scroll.contentView.bounds.origin.y
        scroll.contentView.scroll(to: NSPoint(x: 0, y: top + 120))
        try await rig.go(.rings)
        try await rig.go(.general)
        #expect(scroll.contentView.bounds.origin.y == top + 120)

        try await rig.go(.rings)
        rig.navigation.open(.general)
        try await rig.settle(600)
        // The heading sits under the page's 24 pt padding.
        #expect(scroll.contentView.bounds.origin.y <= top + 24)
    }

    @Test("A proxy being typed is saved when its page is left")
    func unfinishedProxy() async throws {
        let rig = try Rig()
        defer { rig.close() }
        rig.settings.networkProxy = NetworkProxySettings(mode: .manual, kind: .http, host: "127.0.0.1", port: 7897)
        try await rig.settle()
        try await rig.go(.network)
        let host = try #require(try rig.fields().first { $0.stringValue == "127.0.0.1" })
        rig.window.makeFirstResponder(host)
        try await rig.settle()
        let editor = try #require(rig.window.firstResponder as? NSTextView)
        editor.selectAll(nil)
        editor.insertText("10.0.0.1", replacementRange: NSRange(location: NSNotFound, length: 0))
        try await rig.go(.rings)
        #expect(rig.window.fieldBeingEdited() == nil)
        #expect(rig.settings.networkProxy.host == "10.0.0.1")
    }

    /// The typed fields are one set shared by every account's page.
    @Test("An account's page shows its own address the moment it is back")
    func ownFields() async throws {
        let rig = try Rig()
        defer { rig.close() }
        let first = AccountKey(.sub2api), second = AccountKey(.newAPI)
        rig.settings.setServerAddress("https://first.example", for: first)
        rig.settings.setServerAddress("https://second.example", for: second)
        try await rig.settle()
        try await rig.go(.account(first))
        try await rig.go(.account(second))
        for (account, address) in [(first, "https://first.example"), (second, "https://second.example")] {
            // Before anything has had a turn of the run loop: the first frame.
            rig.navigation.pane = .account(account)
            rig.window.contentView?.layoutSubtreeIfNeeded()
            rig.window.displayIfNeeded()
            let shown = try rig.fields().map(\.stringValue).filter { $0.contains("example") }
            #expect(shown == [address])
        }
    }

    @Test("A page's task stops when it is left and starts again when it is back")
    func tasks() async throws {
        let log = Log()
        let activity = PageActivity()
        let window = WindowCapture.ActiveWindow(
            contentRect: NSRect(origin: WindowCapture.offscreen, size: CGSize(width: 100, height: 100)),
            styleMask: .borderless, backing: .buffered, defer: false
        )
        window.isReleasedWhenClosed = false
        window.contentView = NSHostingView(rootView: Color.clear
            .pageTask {
                log.entries.append("start")
                try? await Task.sleep(for: .seconds(60))
                log.entries.append(Task.isCancelled ? "cancelled" : "finished")
            }
            .onPageShown { log.entries.append("shown") }
            .onPageLeft { log.entries.append("left") }
            .environment(\.pageActivity, activity))
        window.orderFrontRegardless()
        defer { window.close() }
        try await Task.sleep(for: .milliseconds(200))
        #expect(log.entries.sorted() == ["shown", "start"])

        log.entries = []
        activity.isShowing = false
        try await Task.sleep(for: .milliseconds(200))
        #expect(log.entries.sorted() == ["cancelled", "left"])

        log.entries = []
        activity.isShowing = true
        try await Task.sleep(for: .milliseconds(200))
        #expect(log.entries.sorted() == ["shown", "start"])
    }

    @MainActor private final class Log { var entries: [String] = [] }
}
