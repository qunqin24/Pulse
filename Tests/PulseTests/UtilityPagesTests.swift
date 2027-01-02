import AppKit
import SwiftUI
import Testing
@testable import Pulse

/// Each utility with settings of its own has a page, opened from its row on
/// Settings → Utilities.
@MainActor
@Suite("Utility pages", .serialized)
struct UtilityPagesTests {
    @Test("A tool has a page when it has a setting of its own that this Mac can use")
    func pages() {
        #expect(!SystemTool.battery.hasSettingsPage)
        #expect(!SystemTool.network.hasSettingsPage)
        #expect(SystemTool.cpu.hasSettingsPage)
        #expect(SystemTool.memory.hasSettingsPage)
        #expect(SystemTool.gpu.hasSettingsPage == SystemTool.gpu.isAvailable)
        for tool in SystemTool.allCases {
            let unavailable = tool.options.filter { !$0.isAvailable }
            #expect(unavailable.isEmpty)
            #expect(SettingsPane.utility(tool).resolved == (tool.hasSettingsPage ? .utility(tool) : .utilities))
        }
        // No card detail is left without a page to switch it on.
        let listed = SystemTool.allCases.flatMap(\.options)
        for detail in SystemToolDetail.allCases where detail.isAvailable {
            #expect(listed.filter { $0 == .detail(detail) }.count == 1)
        }
    }

    @Test("Back returns from a tool's page, and forward opens it again")
    func history() {
        let navigation = SettingsNavigation()
        navigation.pane = .utilities
        navigation.open(.utility(.cpu))
        #expect(navigation.pane == .utility(.cpu))
        navigation.goBack { $0.resolved == $0 }
        #expect(navigation.pane == .utilities)
        navigation.goForward { $0.resolved == $0 }
        #expect(navigation.pane == .utility(.cpu))
        #expect(SettingsPane.utility(.cpu).title == SystemTool.cpu.title)
    }

    @Test("Utilities stays selected on a tool's page, and search lists the page a setting is on")
    func sidebar() {
        LocalizationSource.use(.english)
        defer { LocalizationSource.use(.system) }
        let fixed = SettingsPane.panelRows(search: "")
        #expect(fixed == SettingsPane.panel)
        #expect(SettingsPane.utility(.cpu).sidebarRow(among: fixed) == .utilities)
        #expect(SettingsPane.rings.sidebarRow(among: fixed) == .rings)

        #expect(SettingsPane.panelRows(search: "Memory formula") == [.utility(.memory)])
        #expect(SettingsPane.panelRows(search: "thermal") == [.utility(.cpu)])
        #expect(SettingsPane.panelRows(search: "Update every") == [.utilities])
        #expect(SettingsPane.panelRows(search: "Faster while") == [.utilities])
        if SystemTool.battery.isAvailable { #expect(SettingsPane.panelRows(search: "Battery") == [.utilities]) }
        #expect(SettingsPane.panelRows(search: "Network speed") == [.utilities])
        // A tool's name is on Utilities, and in its own settings' names too.
        let memory = SettingsPane.panelRows(search: "Memory")
        #expect(memory == [.utilities, .utility(.memory)])
        #expect(SettingsPane.utility(.memory).sidebarRow(among: memory) == .utility(.memory))
        #expect(SettingsPane.utility(.cpu).sidebarRow(among: memory) == .utilities)
    }

    // MARK: - In a real window

    /// The whole settings window, far off every display, with throwaway settings.
    @MainActor private final class Rig {
        let settings: AppSettings
        let navigation = SettingsNavigation()
        let window: NSWindow
        private let cleanup: () -> Void

        init(size: CGSize = CGSize(width: 920, height: 660)) throws {
            let (defaults, clean) = TestDefaults.make("utility-pages")
            let folder = FileManager.default.temporaryDirectory.appendingPathComponent("utility-pages-\(UUID().uuidString)")
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            settings = AppSettings(enabledAccounts: [Provider.cursor.rawValue], defaults: defaults)
            let alerts = UsageAlerts(settings: settings, file: folder.appendingPathComponent("alerts.json"),
                                     outageFile: folder.appendingPathComponent("outages.json"))
            let store = UsageStore(settings: settings, cache: UsageCache(file: folder.appendingPathComponent("usage.json")))
            _ = NSApplication.shared
            navigation.isWindowVisible = true
            window = WindowCapture.ActiveWindow(
                contentRect: NSRect(origin: WindowCapture.offscreen, size: size),
                styleMask: [.titled, .closable, .resizable, .fullSizeContentView], backing: .buffered, defer: false
            )
            window.isReleasedWhenClosed = false
            window.animationBehavior = .none
            window.toolbarStyle = .unified
            let content = NSHostingView(rootView: SettingsView(
                store: store, settings: settings, placement: PanelPlacement(), update: AppUpdate(), alerts: alerts,
                shortcuts: GlobalShortcutMonitor(), navigation: navigation
            ).environment(\.controlActiveState, .key))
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

        func settle(_ milliseconds: Int = 400) async throws {
            window.contentView?.layoutSubtreeIfNeeded()
            try await Task.sleep(for: .milliseconds(milliseconds))
        }

        func sidebar() throws -> NSTableView {
            try #require(Self.all(in: window.contentView!).compactMap { $0 as? NSTableView }.first)
        }

        static func all(in view: NSView) -> [NSView] { [view] + view.subviews.flatMap(all) }
    }

    /// The press is handed to the row's watcher directly: an event sent to a
    /// window by a test does not drive a SwiftUI list.
    @Test("A press on the selected Utilities row goes back from a tool's page")
    func sidebarPress() async throws {
        let rig = try Rig()
        defer { rig.close() }
        rig.navigation.pane = .utilities
        rig.navigation.open(.utility(.cpu))
        try await rig.settle()
        let table = try rig.sidebar()
        // The section's heading is row 0; Utilities is the fourth pane under it.
        let selected = table.selectedRow
        #expect(selected == 4)
        let watcher = try #require(Rig.all(in: table).compactMap { $0 as? SidebarRowClickView }.first)
        func press(row: Int) throws {
            let rect = table.rect(ofRow: row)
            let event = try #require(NSEvent.mouseEvent(
                with: .leftMouseDown, location: table.convert(NSPoint(x: rect.maxX - 20, y: rect.midY), to: nil),
                modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
                windowNumber: rig.window.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1
            ))
            watcher.handle(event)
        }
        // A press on another row is not this one's.
        try press(row: 3)
        #expect(rig.navigation.pane == .utility(.cpu))
        try press(row: 4)
        #expect(rig.navigation.pane == .utilities)
        #expect(rig.navigation.back.last == .utility(.cpu))
    }

    // MARK: - Rendered for review

    /// `PULSE_UTILITY_PAGES_SHOT=<folder> swift test --filter UtilityPagesTests`
    @Test(.enabled(if: ProcessInfo.processInfo.environment["PULSE_UTILITY_PAGES_SHOT"] != nil))
    func render() async throws {
        let folder = URL(fileURLWithPath: try #require(ProcessInfo.processInfo.environment["PULSE_UTILITY_PAGES_SHOT"]))
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { LocalizationSource.use(.system) }
        let (defaults, cleanup) = TestDefaults.make("utility-pages-render")
        defer { cleanup() }
        let settings = AppSettings(defaults: defaults)
        settings.systemTools = [.cpu, .memory]

        _ = NSApplication.shared
        for (code, language) in [("zh-Hans", AppLanguage.chineseSimplified), ("ru", .russian)] {
            LocalizationSource.use(language)
            for (scheme, appearance) in [("light", NSAppearance.Name.aqua), ("dark", .darkAqua)] {
                // The narrowest the pane gets, and its usual width.
                for width in [430.0, 630.0] {
                    for (name, pane) in [("overview", SettingsPane.utilities), ("cpu", .utility(.cpu)),
                                         ("gpu", .utility(.gpu)), ("memory", .utility(.memory))] where pane.resolved == pane {
                        let view = Group {
                            if case .utility(let tool) = pane {
                                UtilityPane(tool: tool, settings: settings)
                            } else {
                                UtilitiesPane(settings: settings)
                            }
                        }
                        .frame(width: width)
                        .padding(24)
                        .background(Color(nsColor: .windowBackgroundColor))
                        let host = NSHostingView(rootView: view)
                        let window = WindowCapture.ActiveWindow(
                            contentRect: CGRect(origin: WindowCapture.offscreen, size: host.fittingSize),
                            styleMask: .borderless, backing: .buffered, defer: false)
                        window.isReleasedWhenClosed = false
                        window.animationBehavior = .none
                        window.appearance = NSAppearance(named: appearance)
                        window.contentView = host
                        window.setFrameOrigin(WindowCapture.offscreen)
                        window.orderFrontRegardless()
                        try await Task.sleep(for: .milliseconds(500))
                        window.setContentSize(host.fittingSize)
                        window.setFrameOrigin(WindowCapture.offscreen)
                        try await Task.sleep(for: .milliseconds(300))
                        try Self.save(window, to: folder.appendingPathComponent("\(code)-\(scheme)-\(Int(width))-\(name).png"))
                        window.close()
                    }
                }
            }
        }

        LocalizationSource.use(.chineseSimplified)
        let rig = try Rig()
        defer { rig.close() }
        rig.settings.systemTools = [.cpu]
        rig.window.appearance = NSAppearance(named: .aqua)
        for (name, pane) in [("window-overview", SettingsPane.utilities), ("window-cpu", .utility(.cpu))] {
            rig.navigation.open(pane)
            try await rig.settle(1500)
            try Self.save(rig.window, to: folder.appendingPathComponent("\(name).png"))
        }
    }

    private static func save(_ window: NSWindow, to url: URL) throws {
        let image = try #require(WindowCapture.image(of: window), "the window could not be read back")
        try #require(NSBitmapImageRep(cgImage: image).representation(using: .png, properties: [:])).write(to: url)
    }
}
