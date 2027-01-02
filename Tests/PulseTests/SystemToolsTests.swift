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

    /// As macOS 27 describes them, with made-up names and figures.
    private static func source(_ name: String, _ charge: Int, _ more: [String: Any] = [:]) -> [String: Any] {
        [kIOPSTypeKey: "Accessory Source", kIOPSNameKey: name, kIOPSCurrentCapacityKey: charge, kIOPSMaxCapacityKey: 100,
         "Low Warn Level": 20].merging(more) { $1 }
    }

    @Test("Connected devices, the emptiest first, and only what says how full it is")
    func accessories() {
        let read = SystemProbe.accessories(from: [
            Self.source("Keyboard", 90, ["Accessory Category": "Keyboard", kIOPSIsChargingKey: true]),
            Self.source("Mouse", 15, ["Accessory Category": "Mouse"]),
            Self.source("Away", 50, ["Is Present": false]),
            [kIOPSTypeKey: "Accessory Source", kIOPSNameKey: "Silent"],
            Self.source("This Mac", 80, [kIOPSTypeKey: kIOPSInternalBatteryType]),
        ])
        #expect(read == [
            AccessoryBattery(name: "Mouse", category: "Mouse", charge: 0.15),
            AccessoryBattery(name: "Keyboard", category: "Keyboard", charge: 0.9, isCharging: true),
        ])
        #expect(read.map(\.isLow) == [true, false])
        #expect(!AccessoryBattery(name: "m", charge: 0.1, isCharging: true).isLow)
        #expect(read[0].sides.isEmpty && read[0].caseCharge == nil && !read[0].isCaseAlone)
        #expect(SystemProbe.accessories(from: []).isEmpty)
    }

    @Test("Earphones are one device, whether their halves come inside it, beside it or alone")
    func earphones() throws {
        func half(_ part: String, _ charge: Int) -> [String: Any] {
            Self.source("Buds", charge, ["Part Identifier": part, "Group Identifier": "g"])
        }
        func whole(_ charge: Int, _ halves: [[String: Any]]) -> [String: Any] {
            Self.source("Buds", charge, ["Part Identifier": "Combined", "Group Identifier": "g", "Combined Parts": halves])
        }
        let even = SystemProbe.accessories(from: [whole(80, [half("Left", 80), half("Right", 80)])])
        #expect(even.map(\.charge) == [0.8])
        #expect(even.first?.sides.map(\.part) == [.left, .right], "the same two bars when they are as full")

        let cased = try #require(SystemProbe.accessories(from: [half("Case", 40), whole(70, [half("Right", 90), half("Left", 70)])]).first)
        #expect(cased.charge == 0.7)
        #expect(cased.parts == [.init(part: .left, charge: 0.7), .init(part: .right, charge: 0.9), .init(part: .case, charge: 0.4)])
        #expect(cased.sides.map(\.charge) == [0.7, 0.9] && cased.caseCharge?.charge == 0.4 && !cased.isCaseAlone)

        let alone = SystemProbe.accessories(from: [half("Left", 60), half("Right", 50), half("Case", 10)])
        #expect(alone.map(\.charge) == [0.5], "the case is not what runs out first")
        let away = SystemProbe.accessories(from: [half("Case", 10)])
        #expect(away.map(\.charge) == [0.1] && away.map(\.isCaseAlone) == [true])

        let charging = half("Case", 90).merging([kIOPSIsChargingKey: true]) { $1 }
        #expect(SystemProbe.accessories(from: [charging, half("Left", 10)]).map(\.isLow) == [true], "the case charges, they do not")
    }

    @Test("Each earphone is low or charging by its own word, in whatever order they come")
    func earphonesApart() throws {
        func half(_ part: String, _ charge: Int, _ more: [String: Any] = [:]) -> [String: Any] {
            Self.source("Buds", charge, ["Part Identifier": part, "Group Identifier": "g"].merging(more) { $1 })
        }
        let left = half("Left", 80, [kIOPSIsChargingKey: true]), right = half("Right", 10, [kIOPSIsChargingKey: false])
        for order in [[left, right], [right, left]] {
            let read = try #require(SystemProbe.accessories(from: order).first)
            #expect(read.sides.map(\.isLow) == [false, true])
            #expect(read.isCharging)
        }
        // Its own level for low, and the device's word where a side has none.
        let own = try #require(SystemProbe.accessories(from: [half("Left", 25, ["Low Warn Level": 30]), half("Right", 25)]).first)
        #expect(own.sides.map(\.isLow) == [true, false])
        var silent = half("Left", 10)
        silent["Low Warn Level"] = nil
        let whole = Self.source("Buds", 10, ["Part Identifier": "Combined", "Group Identifier": "g",
                                             kIOPSIsChargingKey: true, "Combined Parts": [silent]])
        #expect(SystemProbe.accessories(from: [whole]).first?.sides.map(\.isLow) == [false])
    }

    @MainActor @Test("VoiceOver hears every figure the row shows")
    func accessorySpoken() {
        let parts = { (parts: [(AccessoryBattery.Part, Double)]) in parts.map { AccessoryBattery.PartCharge(part: $0.0, charge: $0.1) } }
        let one = AccessoryBattery(name: "a", charge: 0.7, isCharging: true)
        #expect(AccessoryRow.spoken(one).hasPrefix(SystemToolFigure.percent(0.7) + ", "))
        // Earphones with one figure for both, and their case.
        let cased = AccessoryRow.spoken(.init(name: "a", charge: 0.7, parts: parts([(.case, 0.4)])))
        #expect(cased == "\(SystemToolFigure.percent(0.7)), \(AccessoryRow.parts(parts([(.case, 0.4)])))")
        let away = AccessoryRow.spoken(.init(name: "a", charge: 0.4, parts: parts([(.case, 0.4)])))
        #expect(away == AccessoryRow.parts(parts([(.case, 0.4)])))
        let both = parts([(.left, 0.7), (.right, 0.9), (.case, 0.4)])
        #expect(AccessoryRow.spoken(.init(name: "a", charge: 0.7, parts: both)) == AccessoryRow.parts(both))
    }

    @MainActor @Test("Every kind of device has a symbol that exists")
    func accessorySymbols() {
        for kind in ["Mouse", "Keyboard", "Trackpad", "Headset", "Headphone", "Speaker", "Game Controller", "Pencil", "Watch", "Phone", ""] {
            #expect(NSImage(systemSymbolName: AccessoryRow.symbol(kind), accessibilityDescription: nil) != nil, "\(kind)")
        }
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

    @Test("Speed is what moved, with nothing said for a counter that went back")
    func speed() throws {
        let old = NetworkTraffic(taken: 10, interfaces: ["en0": .init(down: 1000, up: 500), "en5": .init(down: 9, up: 9)])
        let new = NetworkTraffic(taken: 12, interfaces: ["en0": .init(down: 7000, up: 2500), "en6": .init(down: 4_000_000, up: 7)])
        #expect(new.speed(since: old) == .init(down: 3000, up: 1000))
        #expect(new.speed(since: new) == nil)
        let busy = NetworkTraffic(taken: 10, interfaces: ["en0": .init(down: 700_000_000, up: 0)])
        let reconnected = NetworkTraffic(taken: 12, interfaces: ["en0": .init(down: 2000, up: 0)])
        #expect(reconnected.speed(since: busy) == nil, "wrapped or set back: nothing is known")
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
        #expect(SystemProbe.gpuBreakdown(from: [
            "Device Utilization %": 50,
            "Renderer Utilization %": 42,
            "Tiler Utilization %": 18,
            "In use system memory": 8192,
        ]) == .init(renderer: 0.42, tiler: 0.18))
        #expect(SystemProbe.gpuBreakdown(from: ["Device Utilization %": 50]) == nil)

        // Multi-GPU: breakdown is omitted unless requested, and comes only from the busier GPU.
        let skippedWhenClosed = SystemProbe.busierGPU(from: [
            ["Device Utilization %": 70, "Renderer Utilization %": 62, "Tiler Utilization %": 18],
        ], includeBreakdown: false)
        #expect(skippedWhenClosed?.reading == .init(busy: 0.7, memory: nil))
        #expect(skippedWhenClosed?.breakdown == nil, "closed-card GPU reads must not parse breakdown")

        let busierWithoutBreakdown = SystemProbe.busierGPU(from: [
            ["Device Utilization %": 90, "In use system memory": 4096],
            ["Device Utilization %": 10, "Renderer Utilization %": 8, "Tiler Utilization %": 4],
        ], includeBreakdown: true)
        #expect(busierWithoutBreakdown?.reading == .init(busy: 0.9, memory: 4096))
        #expect(busierWithoutBreakdown?.breakdown == nil)

        let busierWithPartialBreakdown = SystemProbe.busierGPU(from: [
            ["Renderer Utilization %": 95], // No total busy figure -> ignored.
            ["Device Utilization %": 20, "Renderer Utilization %": 15, "Tiler Utilization %": 5],
            ["Device Utilization %": 70, "Renderer Utilization %": 62],
        ], includeBreakdown: true)
        #expect(busierWithPartialBreakdown?.reading == .init(busy: 0.7, memory: nil))
        #expect(busierWithPartialBreakdown?.breakdown == .init(renderer: 0.62, tiler: nil))
    }

    @MainActor @Test("Memory formulas switch between Activity Monitor and Active memory without breaking simple fixtures")
    func memoryFormulas() {
        let reading = MemoryReading(
            used: 18 << 30,
            total: 32 << 30,
            pressure: .normal,
            app: 10 << 30,
            active: 14 << 30,
            wired: 5 << 30,
            compressed: 3 << 30,
            cached: 9 << 30
        )
        #expect(reading.used(for: .activityMonitor) == 18 << 30)
        #expect(reading.used(for: .active) == 22 << 30)
        #expect(abs(reading.fraction(for: .activityMonitor) - 18.0 / 32.0) < 1e-9)
        #expect(abs(reading.fraction(for: .active) - 22.0 / 32.0) < 1e-9)

        // Legacy/minimal fixtures without breakdown still report their `used` value.
        let minimal = MemoryReading(used: 97, total: 100, pressure: .normal)
        #expect(minimal.used(for: .activityMonitor) == 97)
        #expect(minimal.used(for: .active) == 97)

        let compactRows = SystemToolCard.memoryRows(reading, formula: .active, showsBreakdown: false)
        #expect(compactRows.count == 2)
        let detailedNoSwap = SystemToolCard.memoryRows(reading, formula: .active, showsBreakdown: true)
        #expect(detailedNoSwap.count == 6)
        let detailedWithSwap = SystemToolCard.memoryRows(reading, formula: .active, showsBreakdown: true, swapUsed: 2 << 30)
        #expect(detailedWithSwap.count == 7)
        let zeroSwap = SystemToolCard.memoryRows(reading, formula: .activityMonitor, showsBreakdown: true, swapUsed: 0)
        #expect(zeroSwap.count == 6)
    }

    @Test("Per-core CPU shares wrap safely and reject mismatched core counts")
    func perCoreTicks() throws {
        let old = [
            CPUTicks(user: .max - 9, system: 0, idle: 100, nice: 0),
            CPUTicks(user: 50, system: 50, idle: 100, nice: 0),
        ]
        let now = [
            CPUTicks(user: 10, system: 0, idle: 180, nice: 0),
            CPUTicks(user: 100, system: 50, idle: 150, nice: 0),
        ]
        let shares = try #require(CPUTicks.perCoreBusyShares(now: now, since: old))
        #expect(shares.count == 2)
        #expect(abs(shares[0] - 0.2) < 1e-9)
        #expect(abs(shares[1] - 0.5) < 1e-9)
        #expect(CPUTicks.perCoreBusyShares(now: now, since: Array(old.prefix(1))) == nil)
        #expect(CPUTicks.perCoreBusyShares(now: [], since: []) == nil)
    }

    @MainActor @Test("Hover acceleration and independent GPU smoothing behave as configured")
    func hoverAndSmoothing() {
        let monitor = SystemMonitor()
        monitor.interval = .fiveSeconds
        monitor.fastOnHover = false
        monitor.pointedTool = .cpu
        #expect(monitor.effectiveInterval == .seconds(5))

        monitor.fastOnHover = true
        #expect(monitor.effectiveInterval == .seconds(1))
        monitor.pointedTool = nil
        #expect(monitor.effectiveInterval == .seconds(5))

        var history: [Double] = []
        #expect(abs(SystemMonitor.smoothed(0.6, history: &history) - 0.6) < 1e-9)
        #expect(abs(SystemMonitor.smoothed(0.0, history: &history) - 0.3) < 1e-9)
        #expect(abs(SystemMonitor.smoothed(0.6, history: &history) - 0.4) < 1e-9)
        #expect(abs(SystemMonitor.smoothed(0.6, history: &history) - 0.4) < 1e-9)

        monitor.gpu = .init(busy: 0.0, memory: nil)
        monitor.gpuSmoothed = 0.4
        // GPU breakdown on the card must not alter the GPU figure itself.
        monitor.details = [.gpuBreakdown]
        #expect(monitor.displayedGPUBusy == 0.0)
        // Smoothing is its own opt-in toggle.
        monitor.smoothGPU = true
        #expect(monitor.displayedGPUBusy == 0.4)
        monitor.smoothGPU = false
        #expect(monitor.gpuSmoothed == nil && monitor.displayedGPUBusy == 0.0)
    }

    @MainActor @Test("The network curve plots by real time and keeps a full 60 seconds across cadence changes")
    func timeBasedNetworkCurve() throws {
        // Mixed 3 s and 1 s samples must be spaced proportionally to time, not equally.
        let mixed = [
            NetworkSample(taken: 100, speed: .init(down: 100, up: 0)),
            NetworkSample(taken: 103, speed: .init(down: 200, up: 0)),
            NetworkSample(taken: 104, speed: .init(down: 300, up: 0)),
            NetworkSample(taken: 105, speed: .init(down: 400, up: 0)),
        ]
        let mixedPoints = NetworkSpeedCurve.visiblePoints(from: mixed, value: \.down, window: 60)
        #expect(mixedPoints.count == 4)
        let gap3s = mixedPoints[1].x - mixedPoints[0].x
        let gap1s = mixedPoints[2].x - mixedPoints[1].x
        #expect(abs(gap3s - 3.0 / 60.0) < 1e-9)
        #expect(abs(gap1s - 1.0 / 60.0) < 1e-9)
        #expect(abs(mixedPoints[3].x - 1.0) < 1e-9)

        // 20 samples at 3 s (0...57) followed by 1 s hover samples (58...64) keep a full 60 s.
        var samples: [NetworkSample] = []
        for second in stride(from: 0.0, through: 57.0, by: 3.0) {
            samples.append(.init(taken: second, speed: .init(down: second * 100, up: 50)))
            samples = SystemMonitor.trimmedSpeeds(samples, window: 60)
        }
        // Spike at t = 0 that will fall out of the 60 s window once t = 64 arrives.
        samples[0] = .init(taken: 0, speed: .init(down: 9_000_000, up: 0))
        for second in stride(from: 58.0, through: 64.0, by: 1.0) {
            samples.append(.init(taken: second, speed: .init(down: second * 100, up: 50)))
            samples = SystemMonitor.trimmedSpeeds(samples, window: 60)
        }
        // Window is [4, 64]: t = 0 is dropped, t = 3 is kept as the single pre-cutoff anchor.
        #expect(samples.first?.taken == 3.0)
        #expect(samples.last?.taken == 64.0)
        let points = NetworkSpeedCurve.visiblePoints(from: samples, value: \.down, window: 60)
        #expect(abs(try #require(points.first).x - 0.0) < 1e-9, "curve spans the full 60 s to the left edge")
        #expect(abs(try #require(points.last).x - 1.0) < 1e-9)
        // Interpolated value at t = 4 between (t=3, 300) and (t=6, 600) is 400.
        #expect(abs(try #require(points.first).value - 400.0) < 1e-9)
        // Old 9 MB/s spike at t = 0 is outside the visible 60 s window.
        #expect(abs(NetworkSpeedCurve.highest(samples, window: 60) - 6400.0) < 1e-9)

        // A gap longer than the window is not bridged by an anchor.
        let gapped = SystemMonitor.trimmedSpeeds([
            .init(taken: 0, speed: .init(down: 5000, up: 0)),
            .init(taken: 70, speed: .init(down: 1000, up: 0)),
        ], window: 60)
        #expect(gapped.count == 1 && gapped[0].taken == 70)

        // Upload exceeding download sets highest; exact 60 s boundary does not duplicate x=0.
        let exact = [
            NetworkSample(taken: 10, speed: .init(down: 100, up: 500)),
            NetworkSample(taken: 40, speed: .init(down: 200, up: 8000)),
            NetworkSample(taken: 70, speed: .init(down: 300, up: 400)),
        ]
        let exactPoints = NetworkSpeedCurve.visiblePoints(from: exact, value: \.up, window: 60)
        #expect(exactPoints.map(\.x) == [0.0, 0.5, 1.0])
        #expect(NetworkSpeedCurve.highest(exact, window: 60) == 8000.0)

        // Stale samples expire when `now` advances past the 60 s window with no valid new sample.
        #expect(SystemMonitor.trimmedSpeeds(exact, now: 131, window: 60).isEmpty)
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

        // Verify extended breakdown and per-core ticks on this Mac.
        #expect(memory.hasBreakdown && memory.used(for: .activityMonitor) > 0 && memory.used(for: .active) > 0)
        let coresBefore = try #require(SystemProbe.cpuCoreTicks())
        try await Task.sleep(for: .milliseconds(100))
        let coresAfter = try #require(SystemProbe.cpuCoreTicks())
        let perCore = try #require(CPUTicks.perCoreBusyShares(now: coresAfter, since: coresBefore))
        #expect(perCore.count == ProcessInfo.processInfo.activeProcessorCount)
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

    @Test("Shares of the graphics processor, summed by process and never made up")
    func gpuShares() throws {
        let old = GPUTimes(taken: 100, clients: [
            1: .init(pid: 10, seconds: 5), 2: .init(pid: 10, seconds: 1), 3: .init(pid: 11, seconds: 9),
            4: .init(pid: 12, seconds: 3), 5: .init(pid: 13, seconds: 7),
        ])
        let new = GPUTimes(taken: 102, clients: [
            1: .init(pid: 10, seconds: 5.5), 2: .init(pid: 10, seconds: 1.1), // Two clients of one process.
            3: .init(pid: 11, seconds: 8), // Closed a queue.
            4: .init(pid: 12, seconds: 3), // Did nothing.
            6: .init(pid: 14, seconds: 0.4), // New, so all its work is.
            7: .init(pid: 15, seconds: 60), // Was there before and missed.
        ])
        let shares = new.shares(since: old)
        #expect(Set(shares.keys) == [10, 14])
        #expect(abs((shares[10] ?? 0) - 0.3) < 1e-9 && abs((shares[14] ?? 0) - 0.2) < 1e-9)
        #expect(new.shares(since: new).isEmpty)

        let client = try #require(SystemProbe.gpuClient(creator: "pid 606, WindowServer", usage: [
            ["API": "Metal", "accumulatedGPUTime": 1_500_000_000], ["accumulatedGPUTime": 500_000_000], ["API": "Metal"],
        ]))
        #expect(client.pid == 606 && client.seconds == 2)
        #expect(SystemProbe.gpuClient(creator: "pid 606, WindowServer", usage: [[String: Any]]()) == nil)
        #expect(SystemProbe.gpuClient(creator: "606", usage: [["accumulatedGPUTime": 1]]) == nil)
        #expect(SystemProbe.gpuClient(creator: "pid 1, a", usage: nil) == nil)
        // Not this user's process, so its name comes another way.
        #expect(SystemProbe.apps(behind: [1: 0.5, 999_999: 0.4], limit: 4) == [.init(name: "launchd", amount: 0.5)])
    }

    @MainActor @Test("A panel nobody can see performs no reads")
    func unseen() async throws {
        final class Counter: @unchecked Sendable {
            var calls = 0
        }
        let counter = Counter()
        let monitor = SystemMonitor()
        monitor.interval = .second
        monitor.probes.cpuTicks = { counter.calls += 1; return nil }
        monitor.probes.processes = { counter.calls += 1; return ProcessSample(taken: 0, cores: 1, entries: [:]) }
        let task = Task { await monitor.watch([.cpu], isSeen: { false }) }
        try await Task.sleep(for: .milliseconds(600))
        #expect(monitor.cpu == nil && monitor.apps(for: .cpu) == nil)
        #expect(counter.calls == 0, "unseen panel must not probe before visibility is confirmed")
        task.cancel()
        await task.value
    }

    @MainActor @Test("The processors' lists are there before a card is open, and go with the rail")
    func listsAreReady() async throws {
        let monitor = SystemMonitor()
        monitor.show([.init(name: "Old", amount: 1)], for: .cpu)
        let task = Task { await monitor.watch([.cpu, .gpu]) }
        for _ in 0..<200 where monitor.apps(for: .cpu)?.contains(where: { $0.name == "Old" }) ?? true {
            try await Task.sleep(for: .milliseconds(50))
        }
        let apps = try #require(monitor.apps(for: .cpu))
        #expect(!apps.contains { $0.name == "Old" } && apps.count <= SystemMonitor.shownApps)
        #expect(apps.allSatisfy { $0.amount <= 1 })
        #expect((monitor.apps(for: .gpu) != nil) == SystemTool.gpu.listsApps)
        // Nobody asked for the memory's.
        #expect(monitor.apps(for: .memory) == nil)
        task.cancel()
        await task.value
    }

    @MainActor @Test("Sleep uses the full interval without 250 ms polling and wakes on pointedTool change")
    func pointedToolWakesSleep() async throws {
        let monitor = SystemMonitor()
        monitor.interval = .tenSeconds
        monitor.fastOnHover = true
        var requestedSleeps: [Duration] = []
        monitor.onSleepRequest = { requestedSleeps.append($0) }

        let task = Task { await monitor.watch([.network]) }
        defer { task.cancel() }
        for _ in 0..<40 where monitor.speeds.isEmpty { try await Task.sleep(for: .milliseconds(50)) }
        #expect(monitor.speeds.count == 1)
        // Wait briefly for `watch` to enter its full 10 s sleep (not a 250 ms polling loop).
        for _ in 0..<20 where requestedSleeps.count < 2 { try await Task.sleep(for: .milliseconds(20)) }
        try #require(requestedSleeps.count == 2)
        #expect(requestedSleeps[1] > .seconds(9), "must sleep the full interval, got \(requestedSleeps[1])")

        // Moving pointedTool from nil -> .network wakes the 10 s sleep immediately.
        let clock = ContinuousClock()
        let started = clock.now
        monitor.pointedTool = .network
        for _ in 0..<60 where monitor.speeds.count < 2 { try await Task.sleep(for: .milliseconds(50)) }
        let waited = started.duration(to: clock.now)
        #expect(monitor.speeds.count >= 2)
        #expect(waited < .seconds(4), "pointedTool should wake the 10 s sleep early, waited \(waited)")

        // Changing interval in place preserves accumulated network history.
        let countBeforeIntervalChange = monitor.speeds.count
        monitor.interval = .threeSeconds
        #expect(monitor.speeds.count == countBeforeIntervalChange)

        task.cancel()
        await task.value

        // When fastOnHover is off, changing pointedTool must not wake a full 10 s sleep.
        let quiet = SystemMonitor()
        quiet.interval = .tenSeconds
        quiet.fastOnHover = false
        var quietSleeps: [Duration] = []
        quiet.onSleepRequest = { quietSleeps.append($0) }
        let quietTask = Task { await quiet.watch([.network]) }
        defer { quietTask.cancel() }
        for _ in 0..<40 where quietSleeps.count < 2 { try await Task.sleep(for: .milliseconds(50)) }
        try #require(quietSleeps.count == 2)
        #expect(quietSleeps[1] > .seconds(9))
        quiet.pointedTool = .network
        try await Task.sleep(for: .milliseconds(400))
        #expect(quietSleeps.count == 2, "fastOnHover=false must not wake on pointedTool changes")
        quietTask.cancel()
        await quietTask.value
    }

    @MainActor @Test("Optional card details execute probes only while their card is open and clear on leave")
    func cardDetailsReadOnlyWhileOpen() async throws {
        final class Counts: @unchecked Sendable {
            var cpuCoreTicks = 0
            var perfLevelCores = 0
            var gpuBreakdown = 0
            var swapUsed = 0
        }
        let counts = Counts()
        let monitor = SystemMonitor()
        monitor.details = Set(SystemToolDetail.allCases)
        monitor.probes.cpuCoreTicks = {
            counts.cpuCoreTicks += 1
            return SystemProbe.cpuCoreTicks()
        }
        monitor.probes.perfLevelCores = {
            counts.perfLevelCores += 1
            return SystemProbe.perfLevelCores()
        }
        monitor.probes.gpuWithBreakdown = {
            counts.gpuBreakdown += 1
            return (.init(busy: 0.42, memory: 2048), GPUBreakdown(renderer: 0.35, tiler: 0.12))
        }
        monitor.probes.swapUsed = {
            counts.swapUsed += 1
            return 512 << 20
        }

        let watchTask = Task { await monitor.watch([.cpu, .gpu, .memory]) }
        for _ in 0..<60 where monitor.cpu == nil || monitor.memory == nil {
            try await Task.sleep(for: .milliseconds(50))
        }
        #expect(monitor.cpu != nil && monitor.memory != nil)
        #expect(counts.cpuCoreTicks == 0 && counts.perfLevelCores == 0, "CPU core probes must not run while rail is open without CPU card")
        #expect(counts.gpuBreakdown == 0, "GPU breakdown probe must not run without GPU card")
        #expect(counts.swapUsed == 0, "Swap probe must not run without Memory card")
        #expect(monitor.cpuCores == nil && monitor.gpuBreakdown == nil && monitor.memorySwap == nil)
        watchTask.cancel()
        await watchTask.value

        let cpuCard = Task { await monitor.watchCard(for: .cpu) }
        for _ in 0..<60 where monitor.cpuCores == nil { try await Task.sleep(for: .milliseconds(50)) }
        #expect(monitor.cpuCores?.cores.isEmpty == false && counts.cpuCoreTicks >= 2 && counts.perfLevelCores == 1)
        cpuCard.cancel()
        await cpuCard.value

        // Switching to Memory card clears CPU card details and probes only swap + memory apps.
        let memCard = Task { await monitor.watchCard(for: .memory) }
        for _ in 0..<60 where monitor.memorySwap == nil { try await Task.sleep(for: .milliseconds(50)) }
        #expect(monitor.cpuCores == nil)
        #expect(monitor.memorySwap == 512 << 20 && counts.swapUsed >= 1)
        memCard.cancel()
        await memCard.value

        // Switching to GPU card clears Memory swap and probes GPU breakdown.
        let gpuCard = Task { await monitor.watchCard(for: .gpu) }
        for _ in 0..<60 where monitor.gpuBreakdown == nil { try await Task.sleep(for: .milliseconds(50)) }
        #expect(monitor.memorySwap == nil)
        #expect(monitor.gpuBreakdown == GPUBreakdown(renderer: 0.35, tiler: 0.12) && counts.gpuBreakdown >= 1)
        gpuCard.cancel()
        await gpuCard.value

        // Closing the card clears stale details immediately.
        await monitor.watchCard(for: nil)
        #expect(monitor.cpuCores == nil && monitor.gpuBreakdown == nil && monitor.memorySwap == nil)
    }

    @MainActor @Test("With the GPU card open, each sample reads the GPU once and refreshes its breakdown")
    func gpuCardReadsOncePerSample() async throws {
        final class Log: @unchecked Sendable {
            private let lock = NSLock()
            private var count = 0
            private var seen: [Int] = []
            func read() -> Int { lock.withLock { count += 1; return count } }
            /// The memory is read once a sample, after the GPU.
            func mark() { lock.withLock { seen.append(count) } }
            var reads: Int { lock.withLock { count } }
            var marks: [Int] { lock.withLock { seen } }
        }
        let log = Log()
        let monitor = SystemMonitor()
        monitor.interval = .second
        monitor.details = [.gpuBreakdown]
        monitor.pointedTool = .gpu
        monitor.probes.gpu = {
            _ = log.read()
            return .init(busy: 0.42)
        }
        monitor.probes.gpuWithBreakdown = {
            (.init(busy: 0.42), GPUBreakdown(renderer: Double(log.read()), tiler: 0))
        }
        monitor.probes.memory = {
            log.mark()
            return nil
        }
        var isSeen = true
        let rail = Task { await monitor.watch([.gpu, .memory]) { isSeen } }
        let card = Task { await monitor.watchCard(for: .gpu) { isSeen } }
        defer { rail.cancel(); card.cancel() }
        for _ in 0..<200 where log.marks.count < 4 { try await Task.sleep(for: .milliseconds(25)) }
        let marks = log.marks
        try #require(marks.count >= 4)
        // The first two samples may include the read made as the card opened.
        #expect(zip(marks.dropFirst(2), marks.dropFirst()).allSatisfy { $0 - $1 == 1 }, "reads by sample: \(marks)")
        #expect(monitor.gpuBreakdown?.renderer == Double(log.reads))

        // Out of sight it is cleared, and back in sight it is read again.
        isSeen = false
        for _ in 0..<120 where monitor.gpuBreakdown != nil { try await Task.sleep(for: .milliseconds(25)) }
        #expect(monitor.gpuBreakdown == nil)
        isSeen = true
        for _ in 0..<120 where monitor.gpuBreakdown == nil { try await Task.sleep(for: .milliseconds(25)) }
        #expect(monitor.gpuBreakdown != nil)
        rail.cancel()
        card.cancel()
        await rail.value
        await card.value
    }

    @MainActor @Test("The memory's list is read while its card is open, and each tool keeps its own")
    func memoryList() async throws {
        let monitor = SystemMonitor()
        let task = Task { await monitor.watchCard(for: .memory) }
        for _ in 0..<200 where monitor.apps(for: .memory) == nil { try await Task.sleep(for: .milliseconds(20)) }
        #expect(monitor.apps(for: .memory)?.isEmpty == false)
        #expect(monitor.apps(for: .cpu) == nil, "bytes are never shown as shares")
        task.cancel()
        await task.value
        monitor.show([.init(name: "A", amount: 0.5)], for: .cpu)
        #expect(monitor.apps(for: .cpu)?.count == 1 && monitor.apps(for: .memory)?.isEmpty == false)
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
        settings.systemToolFastOnHover = true
        settings.systemToolSmoothGPU = true
        settings.memoryFormula = .active
        settings.systemToolDetails = [.cpuCores, .gpuBreakdown, .memoryBreakdown]
        #expect(defaults.bool(forKey: "settings.systemToolFastOnHover") == true)
        #expect(defaults.bool(forKey: "settings.systemToolSmoothGPU") == true)
        #expect(defaults.string(forKey: "settings.memoryFormula") == "active")
        #expect(defaults.stringArray(forKey: "settings.systemToolDetails") == ["cpuCores", "gpuBreakdown", "memoryBreakdown"])
        restored.restorePanel(from: defaults)
        #expect(restored.systemToolInterval == .tenSeconds)
        #expect(restored.systemToolFastOnHover == true)
        #expect(restored.systemToolSmoothGPU == true)
        #expect(restored.memoryFormula == .active)
        #expect(restored.systemToolDetails == [.cpuCores, .gpuBreakdown, .memoryBreakdown])

        // Unknown persisted values fall back cleanly instead of failing restoration.
        defaults.set("unknownFormula", forKey: "settings.memoryFormula")
        defaults.set(["cpuCores", "legacyRemovedDetail"], forKey: "settings.systemToolDetails")
        restored.restorePanel(from: defaults)
        #expect(restored.memoryFormula == .default)
        #expect(restored.systemToolDetails == [.cpuCores])

        // Every utility setting is found by the sidebar's search, on the page it is on:
        // what the tools share on Utilities, one tool's own on that tool's.
        #expect(SettingsPane.utilities.searchTerms.contains(.localized("Faster while pointing")))
        #expect(SettingsPane.utilities.searchTerms.contains(.localized("Update every")))
        #expect(!SettingsPane.utilities.searchTerms.contains(.localized("Memory formula")))
        #expect(SettingsPane.utility(.memory).searchTerms == [.localized("Memory formula"), .localized("Memory breakdown")])
        #expect(SettingsPane.utility(.cpu).searchTerms == [.localized("CPU cores and thermal state")])
        if SystemTool.gpu.isAvailable {
            #expect(SettingsPane.utility(.gpu).searchTerms.contains(.localized("Smooth GPU reading")))
        }
        if SystemTool.hasGPUBreakdown {
            #expect(SettingsPane.utility(.gpu).searchTerms.contains(.localized("GPU breakdown")))
        }
    }

    @MainActor @Test("A card fits the room every card has, in every language")
    func cards() {
        defer { LocalizationSource.use(.system) }
        for withDetails in [false, true] {
            let monitor = Self.sample(withDetails: withDetails)
            for language in AppLanguage.allCases {
                LocalizationSource.use(language)
                for tool in SystemTool.allCases {
                    let size = NSHostingView(rootView: DetailCardShell(edge: .right, pointerCenter: 40) {
                        SystemToolCard(tool: tool, monitor: monitor)
                    }).fittingSize
                    #expect(size.height > 60 && size.height <= DetailCardLayout.maximumHeight, "\(tool) \(language) details=\(withDetails)")
                }
            }
        }
    }

    @MainActor static func sample(withDetails: Bool = false) -> SystemMonitor {
        let monitor = SystemMonitor()
        monitor.battery = .init(charge: 0.82, power: .charging, secondsLeft: 40 * 60)
        monitor.accessories = [
            .init(name: "Magic Mouse", category: "Mouse", charge: 0.16),
            .init(name: "AirPods Pro", category: "Headset", charge: 0.84,
                  parts: [.init(part: .left, charge: 0.84), .init(part: .right, charge: 0.9), .init(part: .case, charge: 0.52)]),
            .init(name: "Magic Keyboard with a long name", category: "Keyboard", charge: 0.97, isCharging: true),
        ]
        monitor.cpu = 0.34
        monitor.memory = .init(
            used: 21 << 30, total: 32 << 30, pressure: .high,
            app: 12 << 30, active: 15 << 30, wired: 5 << 30, compressed: 4 << 30, cached: 6 << 30
        )
        monitor.gpu = .init(busy: 0.27, memory: 1_130_000_000)
        if withDetails {
            monitor.details = Set(SystemToolDetail.allCases)
            monitor.cpuCores = .init(cores: [0.85, 0.42, 0.18, 0.12, 0.91, 0.33, 0.15, 0.08, 0.05, 0.04],
                                     performanceCores: 4, efficiencyCores: 6)
            monitor.thermalState = .fair
            monitor.gpuBreakdown = .init(renderer: 0.22, tiler: 0.08)
            monitor.smoothGPU = true
            monitor.gpuSmoothed = 0.31
            monitor.memorySwap = 1 << 30
        }
        monitor.speeds = (0..<20).map { step in
            let step = Double(step)
            return NetworkSample(
                taken: step * 3,
                speed: NetworkReading(down: 1.2e6 + 9e5 * sin(step / 2) + step * 3e4, up: 2.4e5 + 1.5e5 * cos(step / 1.7))
            )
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
        let gpu = sample()
        gpu.show([.init(name: "WindowServer", amount: 0.15)]
            + zip(running.prefix(3), [0.08, 0.03, 0.01]).map { .init(name: $0.0, amount: $1, app: $0.1) }, for: .gpu)
        return ZStack(alignment: .topLeading) {
            LinearGradient(colors: [Color(red: 0.16, green: 0.2, blue: 0.42), Color(red: 0.5, green: 0.32, blue: 0.6),
                                    Color(red: 0.95, green: 0.6, blue: 0.5)], startPoint: .topLeading, endPoint: .bottomTrailing)
            rail(.right, docked: true).frame(maxWidth: .infinity, alignment: .trailing).padding(.top, 30)
            rail(.top, docked: false).padding(.leading, 60).padding(.top, 50)
            HStack(alignment: .top, spacing: 24) {
                DetailCardShell(edge: .right, pointerCenter: 50, usesGlass: glass) { SystemToolCard(tool: .battery, monitor: monitor) }
                DetailCardShell(edge: .right, pointerCenter: 50, usesGlass: glass) { SystemToolCard(tool: .cpu, monitor: cpu) }
                DetailCardShell(edge: .right, pointerCenter: 50, usesGlass: glass) { SystemToolCard(tool: .gpu, monitor: gpu) }
                DetailCardShell(edge: .right, pointerCenter: 50, usesGlass: glass) { SystemToolCard(tool: .memory, monitor: monitor) }
                DetailCardShell(edge: .right, pointerCenter: 50, usesGlass: glass) { SystemToolCard(tool: .network, monitor: monitor) }
            }
            .padding(.leading, 60).padding(.top, 260)
        }
        .foregroundStyle(.white)
        .environment(\.colorScheme, .dark)
    }
}
