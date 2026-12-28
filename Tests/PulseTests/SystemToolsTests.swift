import AppKit
import IOKit.ps
import SwiftUI
import Testing
@testable import Pulse

/// The battery, processor and memory rings. See `Docs/ui/utilities.md`.
@Suite("Utilities", .serialized)
struct SystemToolsTests {
    // MARK: What the figures mean

    @Test("The processor's share is what was busy between two samples, across the counters' wrap")
    func ticks() throws {
        let old = CPUTicks(user: .max - 9, system: 100, idle: 1000, nice: 0)
        let new = CPUTicks(user: 10, system: 110, idle: 1070, nice: 0)
        #expect(try #require(new.busyShare(since: old)) == 0.3)
        #expect(old.busyShare(since: old) == nil)
    }

    @Test("A battery's charge, what it is doing and the time macOS gives for it")
    func battery() throws {
        func read(_ changes: [String: Any]) -> BatteryReading? {
            SystemProbe.battery(from: [
                kIOPSTypeKey: kIOPSInternalBatteryType, kIOPSCurrentCapacityKey: 41, kIOPSMaxCapacityKey: 50,
                kIOPSPowerSourceStateKey: kIOPSBatteryPowerValue, kIOPSTimeToEmptyKey: 90, kIOPSTimeToFullChargeKey: 30,
            ].merging(changes) { $1 })
        }
        #expect(read([:]) == BatteryReading(charge: 0.82, power: .onBattery, secondsLeft: 5400))
        #expect(read([kIOPSTimeToEmptyKey: -1])?.secondsLeft == nil)
        let ac: [String: Any] = [kIOPSPowerSourceStateKey: kIOPSACPowerValue]
        #expect(read(ac)?.power == .pluggedIn)
        #expect(read(ac.merging([kIOPSIsChargingKey: true]) { $1 })
                == BatteryReading(charge: 0.82, power: .charging, secondsLeft: 1800))
        #expect(read(ac.merging([kIOPSIsChargedKey: true]) { $1 })?.power == .full)
        #expect(read([kIOPSTypeKey: "UPS"]) == nil)
        #expect(BatteryReading(charge: 0.2, power: .onBattery).isLow)
        #expect(!BatteryReading(charge: 0.21, power: .onBattery).isLow)
        #expect(!BatteryReading(charge: 0.05, power: .charging).isLow)
    }

    @Test("Apps are the sum of their processes; new and replaced processes are left out")
    func apps() {
        let old = ProcessSample(taken: 100, cores: 10, entries: [
            1: .init(name: "Browser", seconds: 5, bytes: 10), 2: .init(name: "Browser", seconds: 1, bytes: 5),
            3: .init(name: "Editor", seconds: 9, bytes: 40), 4: .init(name: "Gone", seconds: 9, bytes: 1),
            6: .init(name: "Still", seconds: 3, bytes: 2),
        ])
        let new = ProcessSample(taken: 102, cores: 10, entries: [
            1: .init(name: "Browser", seconds: 7, bytes: 10, app: "/Applications/Browser.app"), 2: .init(name: "Browser", seconds: 2, bytes: 5),
            3: .init(name: "Editor", seconds: 10, bytes: 40), 4: .init(name: "Reused", seconds: 90, bytes: 1),
            5: .init(name: "New", seconds: 50, bytes: 3), 6: .init(name: "Still", seconds: 3, bytes: 2),
        ])
        let busy = new.processor(since: old, limit: 4)
        #expect(busy.map(\.name) == ["Browser", "Editor"])
        #expect(busy.map(\.app) == ["/Applications/Browser.app", nil])
        #expect(zip(busy, [0.15, 0.05]).allSatisfy { abs($0.amount - $1) < 1e-9 })
        #expect(new.processor(since: new, limit: 4).isEmpty)
        #expect(new.memory(limit: 2) == [.init(name: "Editor", amount: 40), .init(name: "Browser", amount: 15, app: "/Applications/Browser.app")])
        #expect(SystemProbe.app(in: "/Applications/A.app/Contents/Helpers/B.app/Contents/MacOS/B") == "/Applications/A.app")
        #expect(SystemProbe.app(in: "/usr/bin/swift") == nil)
    }

    @Test("Speed is what moved, over a counter that wraps and interfaces that come and go")
    func speed() throws {
        let old = NetworkTraffic(taken: 10, interfaces: ["en0": .init(down: .max - 999, up: 500), "en5": .init(down: 9, up: 9)])
        let new = NetworkTraffic(taken: 12, interfaces: ["en0": .init(down: 5000, up: 2500), "en6": .init(down: 4_000_000, up: 7)])
        #expect(new.speed(since: old) == .init(down: 3000, up: 1000))
        #expect(new.speed(since: new) == nil)
        let busy = NetworkTraffic(taken: 10, interfaces: ["en0": .init(down: 700_000_000, up: 0)])
        let reconnected = NetworkTraffic(taken: 12, interfaces: ["en0": .init(down: 2000, up: 0)])
        #expect(reconnected.speed(since: busy) == .init(down: 0, up: 0), "set back, not wrapped")
        #expect(NetworkTraffic(taken: 14, interfaces: [:]).speed(since: new) == .init(down: 0, up: 0))
    }

    @Test("Speeds on the rail take three figures at most", arguments: [
        (0.0, "0K"), (400, "0K"), (85_300, "85K"), (999_400, "999K"), (999_600, "1.0M"), (1_240_000, "1.2M"),
        (9_960_000, "10M"), (125_000_000, "125M"), (1_200_000_000, "1.2G"),
    ])
    func shortSpeeds(speed: Double, text: String) {
        #expect(NetworkSpeed.short(speed).replacingOccurrences(of: ",", with: ".") == text)
    }

    @Test("A graphics driver without the figure gives no reading, not a zero")
    func graphics() {
        #expect(SystemProbe.gpu(from: ["Device Utilization %": 29, "In use system memory": 4096]) == .init(busy: 0.29, memory: 4096))
        #expect(SystemProbe.gpu(from: ["Device Utilization %": 104]) == .init(busy: 1, memory: nil))
        #expect(SystemProbe.gpu(from: ["GPU Activity(%)": 40]) == .init(busy: 0.4, memory: nil))
        #expect(SystemProbe.gpu(from: ["Renderer Utilization %": 29]) == nil)
    }

    @MainActor @Test("The curve holds a minute at every interval")
    func minute() {
        let monitor = SystemMonitor()
        for interval in SystemToolInterval.allCases {
            monitor.interval = interval
            #expect(monitor.shownSpeeds * interval.rawValue == 60)
        }
    }

    @MainActor @Test("Only trouble is coloured, and memory by pressure rather than share")
    func levels() {
        let monitor = SystemMonitor()
        #expect(SystemToolFigure(.cpu, in: monitor).text == "—")
        monitor.cpu = 0.899
        #expect(SystemToolFigure(.cpu, in: monitor).level == .calm)
        monitor.cpu = 0.9
        #expect(SystemToolFigure(.cpu, in: monitor).level == .warning)
        monitor.memory = .init(used: 97, total: 100, pressure: .normal)
        #expect(SystemToolFigure(.memory, in: monitor) == .init(fraction: 0.97, level: .calm, symbol: .memoryStick))
        monitor.memory = .init(used: 60, total: 100, pressure: .high)
        #expect(SystemToolFigure(.memory, in: monitor).level == .caution)
        monitor.battery = .init(charge: 0.1, power: .charging)
        #expect(SystemToolFigure(.battery, in: monitor) == .init(fraction: 0.1, level: .calm, symbol: .batteryCharging))
    }

    // MARK: This Mac

    @Test("This Mac answers, and a thread kept busy shows up at about one core")
    func live() async throws {
        let memory = try #require(SystemProbe.memory())
        #expect(memory.fraction > 0.05 && memory.fraction <= 1)
        #expect(SystemProbe.traffic() != nil)
        let ticks = try #require(SystemProbe.cpuTicks())
        let before = SystemProbe.processes()
        let mine = ProcessInfo.processInfo.processIdentifier
        let start = Date()
        var sum = 0.0
        while Date().timeIntervalSince(start) < 1 { sum += sin(sum) + 1 }
        #expect(sum != 0)
        let after = SystemProbe.processes()
        let share = try #require(SystemProbe.cpuTicks()?.busyShare(since: ticks))
        #expect(share > 0 && share <= 1)
        let used = try #require(after.entries[mine]).seconds - #require(before.entries[mine]).seconds
        // At least this thread's second; other tests may be running beside it.
        #expect(used > 0.7 && used < Double(after.cores) * (after.taken - before.taken) * 1.1, "\(used) s")
        #expect(try #require(after.entries[mine]).bytes > 1_000_000)
    }

    @MainActor @Test("Watching fills the figures and stops with its task")
    func watching() async throws {
        let monitor = SystemMonitor()
        let task = Task { await monitor.watch([.cpu, .memory, .network]) }
        for _ in 0..<60 where monitor.cpu == nil { try await Task.sleep(for: .milliseconds(100)) }
        #expect(monitor.cpu != nil && monitor.memory != nil)
        for _ in 0..<20 where monitor.network == nil { try await Task.sleep(for: .milliseconds(50)) }
        #expect(monitor.network != nil)
        #expect(monitor.battery == nil, "a tool that is off is not read")
        task.cancel()
        await task.value
        await monitor.watch([])
    }

    @MainActor @Test("A panel nobody can see is not read for")
    func unseen() async throws {
        let monitor = SystemMonitor()
        let task = Task { await monitor.watch([.cpu], isSeen: { false }) }
        try await Task.sleep(for: .seconds(1.5))
        #expect(monitor.cpu == nil)
        task.cancel()
        await task.value
    }

    @MainActor @Test("Going straight from memory to CPU never shows bytes as shares")
    func quickChange() async throws {
        let monitor = SystemMonitor()
        for gap in [0, 2, 5, 10, 20, 60] {
            let memory = Task { await monitor.watchApps(for: .memory) }
            try await Task.sleep(for: .milliseconds(gap))
            memory.cancel()
            let cpu = Task { await monitor.watchApps(for: .cpu) }
            for _ in 0..<15 {
                try await Task.sleep(for: .milliseconds(10))
                // On a busy machine its own list may already be in; bytes never.
                #expect(monitor.apps(for: .cpu)?.allSatisfy { $0.amount <= 1 } ?? true)
            }
            cpu.cancel()
            await cpu.value
            await memory.value
        }
        monitor.show([.init(name: "A", amount: 5e9)], for: .memory)
        #expect(monitor.apps(for: .cpu) == nil && monitor.apps(for: .memory)?.count == 1)
    }

    // MARK: The rail

    @MainActor @Observable final class Sweep {
        var tool: SystemTool?
        var height: CGFloat = 0
        /// How often a whole card came, rather than its contents.
        var shells = 0
    }

    /// The panel's card, between a service's content and a tool's.
    private struct SweepView: View {
        @Bindable var sweep: Sweep
        let monitor: SystemMonitor

        var body: some View {
            DetailCardShell(edge: .right, pointerCenter: 60) {
                if let tool = sweep.tool {
                    SystemToolCard(tool: tool, monitor: monitor).id(tool).transition(UsageDetailCard.headerTransition)
                } else {
                    Color.red.frame(width: DetailCardLayout.width, height: 340)
                        .transition(UsageDetailCard.headerTransition)
                }
            }
            .fixedSize()
            .background(GeometryReader { proxy in
                Color.clear.onChange(of: proxy.size.height, initial: true) { _, height in sweep.height = height }
            })
            .onAppear { sweep.shells += 1 }
            .frame(width: 400, height: 500)
            .animation(.spring(response: 0.28, dampingFraction: 0.84), value: sweep.tool)
        }
    }

    @MainActor @Test("Swept back and forth, one card stays and is as high as what it holds")
    func sweptAcross() async throws {
        _ = NSApplication.shared
        let sweep = Sweep(), monitor = Self.sample()
        func natural(_ tool: SystemTool) -> CGFloat {
            NSHostingView(rootView: SystemToolCard(tool: tool, monitor: monitor)).fittingSize.height
        }
        let window = NSWindow(contentRect: NSRect(origin: WindowCapture.offscreen, size: CGSize(width: 400, height: 500)),
                              styleMask: [.borderless], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = NSHostingView(rootView: SweepView(sweep: sweep, monitor: monitor))
        window.orderFrontRegardless()
        defer { window.close() }
        for gap in [30, 120, 250] {
            for (tool, wait) in [(SystemTool.battery, 600), (nil, gap), (.battery, 400), (.memory, gap), (.battery, 400)] {
                sweep.tool = tool
                try await Task.sleep(for: .milliseconds(wait))
            }
            #expect(abs(sweep.height - natural(.battery)) < 1, "\(gap) ms: \(sweep.height)")
            sweep.tool = nil
            try await Task.sleep(for: .milliseconds(500))
            #expect(abs(sweep.height - 340) < 1, "\(gap) ms: \(sweep.height)")
        }
        #expect(sweep.shells == 1)
    }

    @MainActor @Test("The rail and its budget have room for the tools switched on")
    func room() {
        let (defaults, cleanup) = TestDefaults.make("SystemTools")
        defer { cleanup() }
        let settings = AppSettings(enabledAccounts: ["codex"], defaults: defaults)
        let before = settings.railSlotCount
        let loading: (AccountKey) -> ProviderUsage = { .unavailable($0, reason: .loading) }
        settings.systemTools = [.memory, .cpu]
        #expect(settings.shownTools == [.cpu, .memory])
        #expect(settings.railSlotCount == before + 2)
        #expect(FloatingPanelController.shownSlotCount(settings, usage: loading) == before + 2)
        #expect(defaults.stringArray(forKey: "settings.systemTools") == ["cpu", "memory"])
        let restored = AppSettings(enabledAccounts: ["codex"], defaults: defaults)
        restored.restorePanel(from: defaults)
        #expect(restored.systemTools == [.cpu, .memory])
        #expect(restored.systemToolInterval == .threeSeconds)
        settings.systemToolInterval = .tenSeconds
        restored.restorePanel(from: defaults)
        #expect(restored.systemToolInterval == .tenSeconds)
    }

    @MainActor @Test("A card fits the room every card has, in every language")
    func cards() {
        defer { LocalizationSource.use(.system) }
        let monitor = Self.sample()
        for language in AppLanguage.allCases {
            LocalizationSource.use(language)
            for tool in SystemTool.allCases {
                let size = NSHostingView(rootView: DetailCardShell(edge: .right, pointerCenter: 40) {
                    SystemToolCard(tool: tool, monitor: monitor)
                }).fittingSize
                #expect(size.height > 60 && size.height <= DetailCardLayout.maximumHeight, "\(tool) \(language)")
            }
        }
    }

    @MainActor static func sample() -> SystemMonitor {
        let monitor = SystemMonitor()
        monitor.battery = .init(charge: 0.82, power: .charging, secondsLeft: 40 * 60)
        monitor.cpu = 0.34
        monitor.memory = .init(used: 21 << 30, total: 32 << 30, pressure: .high)
        monitor.gpu = .init(busy: 0.27, memory: 1_130_000_000)
        monitor.speeds = (0..<20).map { step in
            let step = Double(step)
            return NetworkReading(down: 1.2e6 + 9e5 * sin(step / 2) + step * 3e4, up: 2.4e5 + 1.5e5 * cos(step / 1.7))
        }
        return monitor
    }

    /// `PULSE_UTILITIES_SHOT=<folder>` writes the rail and the cards, down
    /// a side and lying across, on glass and on black. Nothing here checks a pixel.
    @MainActor @Test(.enabled(if: ProcessInfo.processInfo.environment["PULSE_UTILITIES_SHOT"] != nil))
    func render() async throws {
        let folder = URL(fileURLWithPath: try #require(ProcessInfo.processInfo.environment["PULSE_UTILITIES_SHOT"]))
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        LocalizationSource.use(WindowCapture.language)
        defer { LocalizationSource.use(.system) }
        _ = NSApplication.shared
        for glass in [true, false] {
            let size = CGSize(width: 1700, height: 860)
            let window = WindowCapture.ActiveWindow(
                contentRect: NSRect(origin: WindowCapture.offscreen, size: size),
                styleMask: [.borderless], backing: .buffered, defer: false
            )
            window.isReleasedWhenClosed = false
            window.contentView = NSHostingView(rootView: Self.board(glass: glass).frame(width: size.width, height: size.height))
            window.setFrameOrigin(WindowCapture.offscreen)
            window.orderFrontRegardless()
            try await Task.sleep(for: .seconds(1.2))
            let image = try #require(WindowCapture.image(of: window), "the window could not be read back")
            try #require(NSBitmapImageRep(cgImage: image).representation(using: .png, properties: [:]))
                .write(to: folder.appendingPathComponent("utilities-\(glass ? "glass" : "black").png"))
            window.close()
        }
    }

    @MainActor private static func board(glass: Bool) -> some View {
        let monitor = sample(), cpu = sample()
        // This Mac's own running apps, so that the icons are real ones.
        let running = NSWorkspace.shared.runningApplications.filter { $0.activationPolicy == .regular }.prefix(4)
            .compactMap { app in app.bundleURL.map { (app.localizedName ?? "", $0.path) } }
        monitor.show(zip(running, [5.2e9, 3.9e9, 1.4e9, 3.1e8]).map { .init(name: $0.0, amount: $1, app: $0.1) }, for: .memory)
        cpu.show(zip(running.prefix(3), [0.18, 0.07, 0.03]).map { .init(name: $0.0, amount: $1, app: $0.1) }
            + [.init(name: "node", amount: 0.01)], for: .cpu)
        let entries = [(Provider.claudeCode, 0.38), (.codex, 0.62), (.cursor, 0.21)].map { provider, used in
            let window = UsageWindow(id: "w", kind: .weekly, scope: nil, usedFraction: used, windowSeconds: 604_800, resetsAt: nil)
            return RailEntry(
                usage: ProviderUsage(account: AccountKey(provider), windows: [window], observedAt: Date(), state: .live,
                                     plan: nil, creditBalance: nil),
                headline: window, slot: RailSlot(AccountKey(provider)), title: provider.displayName)
        }
        func rail(_ edge: PanelEdge, docked: Bool) -> some View {
            UsageDockView(entries: entries, tools: SystemTool.allCases, monitor: monitor, selectedSlot: nil, edge: edge,
                          isDocked: docked, usesGlass: glass, onEnter: { _ in })
        }
        return ZStack(alignment: .topLeading) {
            LinearGradient(colors: [Color(red: 0.16, green: 0.2, blue: 0.42), Color(red: 0.5, green: 0.32, blue: 0.6),
                                    Color(red: 0.95, green: 0.6, blue: 0.5)], startPoint: .topLeading, endPoint: .bottomTrailing)
            rail(.right, docked: true).frame(maxWidth: .infinity, alignment: .trailing).padding(.top, 30)
            rail(.top, docked: false).padding(.leading, 60).padding(.top, 50)
            HStack(alignment: .top, spacing: 24) {
                DetailCardShell(edge: .right, pointerCenter: 50, usesGlass: glass) { SystemToolCard(tool: .battery, monitor: monitor) }
                DetailCardShell(edge: .right, pointerCenter: 50, usesGlass: glass) { SystemToolCard(tool: .cpu, monitor: cpu) }
                DetailCardShell(edge: .right, pointerCenter: 50, usesGlass: glass) { SystemToolCard(tool: .gpu, monitor: monitor) }
                DetailCardShell(edge: .right, pointerCenter: 50, usesGlass: glass) { SystemToolCard(tool: .memory, monitor: monitor) }
                DetailCardShell(edge: .right, pointerCenter: 50, usesGlass: glass) { SystemToolCard(tool: .network, monitor: monitor) }
            }
            .padding(.leading, 60).padding(.top, 260)
        }
        .foregroundStyle(.white)
        .environment(\.colorScheme, .dark)
    }
}
