// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import AppKit
import Testing
@testable import Pulse

/// With Liquid Glass in it, macOS counts the whole window, its empty part too, as
/// covering what is under it, and the App Store's sheet then asks for no Touch ID
/// (issue #148). So with no card open the window is the rail's size.
extension PanelGlobalsSuite {
    @Suite("The window at rest") @MainActor struct PanelRestingFrameTests {
        private typealias Layout = FloatingPanelController.Layout

        @Test("Docked to the top it leaves the middle of the screen alone")
        func topLeavesTheMiddle() {
            // The reporter's window: 282 by 908 from the top of a 1710 by 1107 screen.
            let full = CGRect(x: 714, y: 199, width: 282, height: 908)
            let rest = Layout.restingFrame(
                rail: CGRect(x: 40, y: 32, width: 202, height: 78),
                notchSize: CGSize(width: 185, height: 32), in: full
            )
            #expect(rest.maxY == full.maxY)
            #expect(rest.height < 160)
            #expect(full.contains(rest))
            #expect(!rest.intersects(CGRect(x: 655, y: 350, width: 400, height: 400)))
        }

        @Test("Every edge keeps the whole rail, and gives up the card's room", arguments: [PanelEdge.right, .left, .top, .bottom])
        func keepsTheRail(edge: PanelEdge) {
            let size = Layout.size(for: edge, capacity: 4)
            let full = CGRect(origin: CGPoint(x: 100, y: 50), size: size)
            let rail = DockLayout.size(for: 4, divided: false, on: edge.axis, docked: true)
            let at = CGPoint(
                x: edge == .left ? 0 : edge.isVertical ? size.width - rail.width : (size.width - rail.width) / 2,
                y: edge == .top ? 0 : edge.isVertical ? (size.height - rail.height) / 2 : size.height - rail.height
            )
            let rest = Layout.restingFrame(rail: CGRect(origin: at, size: rail), notchSize: nil, in: full)
            let onScreen = CGRect(x: full.minX + at.x, y: full.maxY - at.y - rail.height, width: rail.width, height: rail.height)
            #expect(full.contains(rest))
            #expect(rest.contains(onScreen))
            if edge.isVertical { #expect(rest.width < full.width / 2) } else { #expect(rest.height < full.height / 2) }
        }

        @Test("A rail outside the window leaves the window whole")
        func nothingToShow() {
            let full = CGRect(x: 0, y: 0, width: 300, height: 300)
            #expect(Layout.restingFrame(rail: CGRect(x: 900, y: 900, width: 60, height: 60), notchSize: nil, in: full) == full)
        }

        @Test("The window is whole before a card is drawn, and its content never moves", arguments: [PanelEdge.right, .top])
        func cutAndWhole(edge: PanelEdge) async throws {
            let name = "resting-\(UUID().uuidString)"
            let defaults = try #require(UserDefaults(suiteName: name))
            defer { defaults.removePersistentDomain(forName: name) }
            let settings = AppSettings(enabledAccounts: ["claudeCode", "codex"], defaults: defaults)
            let scratch = FileManager.default.temporaryDirectory.appendingPathComponent("\(name).json")
            let store = UsageStore(settings: settings, cache: UsageCache(file: scratch))
            let placement = PanelPlacement(dock: .edge(edge), horizontalRatio: 0.5, verticalRatio: 0.5)
            let before = Set(NSApplication.shared.windows.map(ObjectIdentifier.init))
            let controller = FloatingPanelController(store: store, settings: settings, placement: placement)
            // A test's windows do reach the screen: this one is made clear, and lets
            // the pointer through, before it is shown.
            let window = try #require(NSApplication.shared.windows.first {
                !before.contains(ObjectIdentifier($0)) && $0 is NSPanel
            })
            window.alphaValue = 0
            window.ignoresMouseEvents = true
            controller.show()
            defer { controller.toggle() }
            #expect(window.isVisible)
            let content = try #require(window.contentView?.subviews.first)
            func contentOnScreen() -> CGRect { window.convertToScreen(content.convert(content.bounds, to: nil)) }
            let whole = window.frame
            #expect(contentOnScreen() == whole)

            func waitForRest() async throws {
                for _ in 0..<60 where window.frame == whole { try await Task.sleep(for: .milliseconds(50)) }
            }
            try await waitForRest()
            #expect(window.frame.width * window.frame.height < whole.width * whole.height / 2)
            #expect(contentOnScreen() == whole)
            #expect(placement.panelSize == whole.size)

            placement.isCardOpen = true
            #expect(window.frame == whole)
            #expect(contentOnScreen() == whole)
            try await Task.sleep(for: .milliseconds(800))
            #expect(window.frame == whole)

            placement.isCardOpen = false
            #expect(window.frame == whole)
            try await waitForRest()
            #expect(window.frame != whole)
            #expect(contentOnScreen() == whole)
        }
    }
}
