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
        #expect(SystemProbe.gpu(from: [
            "Device Utilization %": 50,
            "Renderer Utilization %": 42,
            "Tiler Utilization %": 18,
            "In use system memory": 8192,
        ]) == .init(busy: 0.5, memory: 8192, renderer: 0.42, tiler: 0.18))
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
            cached: 9 << 30,
            swapUsed: 2 << 30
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
        let detailedRows = SystemToolCard.memoryRows(reading, formula: .active, showsBreakdown: true)
        #expect(detailedRows.count == 7)
        var noSwap = reading
        noSwap.swapUsed = 0
        #expect(SystemToolCard.memoryRows(noSwap, formula: .activityMonitor, showsBreakdown: true).count == 6)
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

    @Test("SMC value decoding and thermal/fan summarization filter invalid readings")
    func smcDecoding() throws {
        #expect(SystemSMC.decodeValue(dataType: "ui8 ", bytes: [2]) == 2)
        #expect(SystemSMC.decodeValue(dataType: "ui16", bytes: [0x01, 0x00]) == 256)
        #expect(SystemSMC.decodeValue(dataType: "fpe2", bytes: [0x27, 0x10]) == 2500)
        #expect(try #require(SystemSMC.decodeValue(dataType: "sp78", bytes: [0x44, 0x80])) == 68.5)
        let floatBytes = withUnsafeBytes(of: Float(72.25).bitPattern.littleEndian) { Array($0) }
        #expect(try #require(SystemSMC.decodeValue(dataType: "flt ", bytes: floatBytes)) == 72.25)
        #expect(SystemSMC.decodeValue(dataType: "xxxx", bytes: [1, 2]) == nil)

        let summary = SystemSMC.summarize(
            cpuTemps: [0, 55.2, 78.6, 200, .nan],
            gpuTemps: [-10, 61.4],
            fans: [FanReading(rpm: 2450, maxRPM: 6500), FanReading(rpm: -1)]
        )
        #expect(summary.cpuHotspot == 78.6)
        #expect(summary.gpuHotspot == 61.4)
        #expect(summary.fans == [FanReading(rpm: 2450, maxRPM: 6500)])
        #expect(SystemSMC.summarize(cpuTemps: [0, 150], gpuTemps: [], fans: []).isEmpty)
    }

    @MainActor @Test("Hover acceleration and GPU smoothing behave as configured")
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
        #expect(monitor.displayedGPUBusy == 0.0)
        monitor.details = [.gpuDetails]
        #expect(monitor.displayedGPUBusy == 0.4)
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

        // Verify extended breakdown, per-core ticks, and read-only SMC on this Mac.
        #expect(memory.hasBreakdown && memory.used(for: .activityMonitor) > 0 && memory.used(for: .active) > 0)
        let coresBefore = try #require(SystemProbe.cpuCoreTicks())
        try await Task.sleep(for: .milliseconds(100))
        let coresAfter = try #require(SystemProbe.cpuCoreTicks())
        let perCore = try #require(CPUTicks.perCoreBusyShares(now: coresAfter, since: coresBefore))
        #expect(perCore.count == ProcessInfo.processInfo.activeProcessorCount)
        if SystemSMC.isAvailable {
            let thermal = try #require(SystemSMC.read())
            #expect(!thermal.isEmpty)
        }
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

    @MainActor @Test("A panel nobody can see is not read for")
    func unseen() async throws {
        let monitor = SystemMonitor()
        let task = Task { await monitor.watch([.cpu], isSeen: { false }) }
        try await Task.sleep(for: .seconds(1.5))
        #expect(monitor.cpu == nil && monitor.apps(for: .cpu) == nil)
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

    @MainActor @Test("The memory's list is read while its card is open, and each tool keeps its own")
    func memoryList() async throws {
        let monitor = SystemMonitor()
        let task = Task { await monitor.watchApps(for: .memory) }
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
        settings.memoryFormula = .active
        settings.systemToolDetails = [.cpuCores, .memoryBreakdown]
        restored.restorePanel(from: defaults)
        #expect(restored.systemToolInterval == .tenSeconds)
        #expect(restored.systemToolFastOnHover == true)
        #expect(restored.memoryFormula == .active)
        #expect(restored.systemToolDetails == [.cpuCores, .memoryBreakdown])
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
            app: 12 << 30, active: 15 << 30, wired: 5 << 30, compressed: 4 << 30, cached: 6 << 30, swapUsed: 1 << 30
        )
        monitor.gpu = .init(busy: 0.27, memory: 1_130_000_000, renderer: 0.22, tiler: 0.08)
        if withDetails {
            monitor.details = Set(SystemToolDetail.allCases)
            monitor.cpuCores = .init(cores: [0.85, 0.42, 0.18, 0.12, 0.91, 0.33, 0.15, 0.08, 0.05, 0.04],
                                     performanceCores: 4, efficiencyCores: 6)
            monitor.thermalState = .fair
            monitor.thermal = .init(cpuHotspot: 68.4, gpuHotspot: 61.2, fans: [.init(rpm: 2450, maxRPM: 6500)])
            monitor.gpuSmoothed = 0.31
        }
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
