// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import AppKit
import Darwin
import Foundation
import IOKit
import IOKit.ps
import Observation

/// A figure about this Mac, drawn at the end of the rail. Off until switched on
/// in Settings → Utilities. See `Docs/ui/utilities.md`.
enum SystemTool: String, CaseIterable, Identifiable, Sendable {
    case battery, cpu, gpu, memory, network

    var id: String { rawValue }
    /// Its place among the rail's rings. No account's id has a colon first.
    var slotID: String { ":tool.\(rawValue)" }

    var title: String {
        switch self {
        case .battery: .localized("Battery")
        case .cpu: .localized("CPU")
        case .gpu: .localized("GPU")
        case .memory: .localized("Memory")
        case .network: .localized("Network speed")
        }
    }

    /// Whether its card lists the apps behind the figure. For the network only a
    /// tool that would have to run all the while says, and for the graphics
    /// processor not every driver.
    var listsApps: Bool {
        switch self {
        case .cpu, .memory: true
        case .gpu: Self.hasGPUApps
        case .battery, .network: false
        }
    }

    /// A Mac without a battery is offered no battery ring, and one whose graphics
    /// driver gives no figure no GPU ring.
    var isAvailable: Bool {
        switch self {
        case .battery: Self.hasBattery
        case .gpu: Self.hasGPU
        case .cpu, .memory, .network: true
        }
    }

    private static let hasBattery = SystemProbe.battery() != nil
    private static let hasGPU = SystemProbe.gpu() != nil
    /// WindowServer is always among them where the driver tells.
    private static let hasGPUApps = SystemProbe.gpuTimes()?.clients.isEmpty == false
}

struct BatteryReading: Equatable, Sendable {
    enum Power: Equatable, Sendable { case onBattery, charging, full, pluggedIn }

    let charge: Double
    let power: Power
    /// Until full while charging, until empty on battery. Nil while macOS is
    /// still working it out.
    var secondsLeft: TimeInterval?

    static let low = 0.2
    var isLow: Bool { power == .onBattery && charge <= Self.low }
}

/// A connected mouse, keyboard or pair of earphones with a battery of its own.
struct AccessoryBattery: Equatable, Sendable {
    enum Part: String, Sendable { case left = "Left", right = "Right", `case` = "Case" }
    struct PartCharge: Equatable, Sendable {
        let part: Part
        let charge: Double
        /// Its own: one earphone can charge in the case while the other is worn.
        var isCharging = false
        var low = BatteryReading.low
        var isLow: Bool { !isCharging && charge <= low }
    }

    let name: String
    /// macOS's word for what it is, "Mouse" or "Headset".
    var category = ""
    let charge: Double
    var isCharging = false
    /// Where the device itself says it is low, or 20%.
    var low = BatteryReading.low
    /// Each earphone and the case, as far as macOS knows them.
    var parts: [PartCharge] = []

    var isLow: Bool { !isCharging && charge <= low }
    /// The earphones macOS gives a figure of their own.
    var sides: [PartCharge] { parts.filter { $0.part != .case } }
    var caseCharge: PartCharge? { parts.first { $0.part == .case } }
    /// The earphones are away, and the figure is the case's.
    var isCaseAlone: Bool { sides.isEmpty && caseCharge?.charge == charge }
    /// The device's own figure, where it is shown: not beside its two sides', nor when
    /// it is the case's.
    var ownCharge: Double? { sides.isEmpty && !isCaseAlone ? charge : nil }
}

/// Which formula the Memory ring and card use for "In use" (Settings → Utilities).
enum MemoryFormula: String, CaseIterable, Identifiable, Sendable {
    /// Matches macOS Activity Monitor: (internal - purgeable) + wired + compressed.
    case activityMonitor
    /// Matches tools such as Tencent Lemon: active + wired + compressed.
    case active

    static let `default` = MemoryFormula.activityMonitor

    var id: String { rawValue }

    var title: String {
        switch self {
        case .activityMonitor: .localized("Activity Monitor")
        case .active: .localized("Active memory")
        }
    }
}

/// Optional extra telemetry shown inside utility hover cards (Settings → Utilities).
/// All off by default so the rail and cards stay minimal unless opted in.
enum SystemToolDetail: String, CaseIterable, Identifiable, Sendable {
    case cpuCores
    case gpuDetails
    case memoryBreakdown
    case thermalAndFans

    var id: String { rawValue }

    var isAvailable: Bool {
        switch self {
        case .cpuCores, .memoryBreakdown: true
        case .gpuDetails: SystemTool.gpu.isAvailable
        case .thermalAndFans: SystemSMC.isAvailable
        }
    }

    var title: String {
        switch self {
        case .cpuCores: .localized("CPU cores and thermal state")
        case .gpuDetails: .localized("GPU breakdown and smoothing")
        case .memoryBreakdown: .localized("Memory breakdown")
        case .thermalAndFans: .localized("Temperature and fans")
        }
    }
}

/// Per-core CPU usage shares (0...1) from `host_processor_info`, plus Apple Silicon
/// performance/efficiency core counts when reported by sysctl.
struct CPUCoreLoad: Equatable, Sendable {
    let cores: [Double]
    var performanceCores: Int?
    var efficiencyCores: Int?

    var peak: Double { cores.max() ?? 0 }
}

struct MemoryReading: Equatable, Sendable {
    /// The kernel's own verdict, which is what the ring is coloured by: macOS
    /// keeps most of the memory in use on purpose, so a high share is not a fault.
    enum Pressure: Equatable, Sendable { case normal, high, critical }

    let used: UInt64
    let total: UInt64
    let pressure: Pressure
    /// Breakdown from the same `HOST_VM_INFO64` and `vm.swapusage` calls.
    var app: UInt64 = 0
    var active: UInt64 = 0
    var wired: UInt64 = 0
    var compressed: UInt64 = 0
    var cached: UInt64 = 0
    var swapUsed: UInt64 = 0

    var hasBreakdown: Bool { app > 0 || active > 0 || wired > 0 || compressed > 0 || cached > 0 }

    func used(for formula: MemoryFormula) -> UInt64 {
        guard hasBreakdown else { return used }
        return switch formula {
        case .activityMonitor: app + wired + compressed
        case .active: active + wired + compressed
        }
    }

    func fraction(for formula: MemoryFormula) -> Double {
        total > 0 ? min(Double(used(for: formula)) / Double(total), 1) : 0
    }

    var fraction: Double { total > 0 ? min(Double(used) / Double(total), 1) : 0 }
}

struct GPUReading: Equatable, Sendable {
    let busy: Double
    /// Left out where the driver does not say, as on most Intel Macs.
    var memory: UInt64?
    /// Renderer and tiler utilization shares (0...1) from `PerformanceStatistics` when present.
    var renderer: Double? = nil
    var tiler: Double? = nil
}

/// Bytes a second, in and out of this Mac.
struct NetworkReading: Equatable, Sendable {
    let down: Double
    let up: Double
}

/// How often the figures are read (Settings → Utilities).
enum SystemToolInterval: Int, CaseIterable, Identifiable, Sendable {
    case second = 1, twoSeconds = 2, threeSeconds = 3, fiveSeconds = 5, tenSeconds = 10

    static let `default` = SystemToolInterval.threeSeconds

    var id: Int { rawValue }
    var duration: Duration { .seconds(rawValue) }

    var title: String {
        self == .second ? .localized("1 second") : .localized("\("\(rawValue)") seconds")
    }
}

/// What one app takes: a share of the whole processor, or bytes of memory.
struct AppLoad: Equatable, Sendable, Identifiable {
    let name: String
    let amount: Double
    /// Where the app is, for its icon. Nil for a command.
    var app: String?
    var id: String { name }

    /// The largest by app: a browser's many helpers are one.
    static func top(_ limit: Int, atLeast least: Double, of parts: some Sequence<AppLoad>) -> [AppLoad] {
        var sums: [String: AppLoad] = [:]
        for part in parts {
            let sum = sums[part.name]
            sums[part.name] = AppLoad(name: part.name, amount: (sum?.amount ?? 0) + part.amount, app: sum?.app ?? part.app)
        }
        return Array(sums.values.filter { $0.amount >= least }
            .sorted { ($0.amount, $1.name) > ($1.amount, $0.name) }
            .prefix(limit))
    }
}

/// Reads the figures while the rail is drawn out, and with them the apps behind the
/// processors' shares; the ones behind the memory only while its card is open.
/// Nothing is kept and nothing is sent anywhere.
@MainActor
@Observable
final class SystemMonitor {
    var interval = SystemToolInterval.default
    /// Sample every second while pointing at a utility card.
    var fastOnHover = false
    /// Currently open utility card, driven by panel pointer tracking (never SwiftUI `.onHover`).
    var pointedTool: SystemTool?
    var memoryFormula = MemoryFormula.default
    var details: Set<SystemToolDetail> = []
    /// The first processor figure needs two samples; this far apart, it is
    /// there about when the rail has finished opening.
    static let firstInterval: Duration = .milliseconds(500)
    nonisolated static let shownApps = 4
    static let shownAccessories = 5
    /// A minute's worth, for the card's curve.
    var shownSpeeds: Int { 60 / interval.rawValue }
    static let busy = 0.9

    /// Effective delay between samples: 1 s when hover acceleration is enabled
    /// and a utility card is open, otherwise the configured interval.
    var effectiveInterval: Duration {
        (fastOnHover && pointedTool != nil && interval.rawValue > 1) ? .seconds(1) : interval.duration
    }

    var battery: BatteryReading?
    /// The emptiest first.
    var accessories: [AccessoryBattery] = []
    var cpu: Double?
    var cpuCores: CPUCoreLoad?
    var thermalState: ProcessInfo.ThermalState = .nominal
    var thermal: ThermalReading?
    var gpu: GPUReading?
    /// Short rolling average of `gpu?.busy` used when `.gpuDetails` smoothing is enabled.
    var gpuSmoothed: Double?
    var memory: MemoryReading?
    /// The last minute, newest last. It starts over when the panel has been out
    /// of sight, or the curve would close the gap.
    var speeds: [NetworkReading] = []
    var network: NetworkReading? { speeds.last }
    /// Each tool's own list: some are shares and one is bytes, and the pointer goes
    /// from one card straight to the next.
    private var loads: [SystemTool: [AppLoad]] = [:]

    /// Effective GPU busy share for the ring and card header.
    var displayedGPUBusy: Double? {
        if details.contains(.gpuDetails), let gpuSmoothed { return gpuSmoothed }
        return gpu?.busy
    }

    /// Nil until the first list for this tool is in.
    func apps(for tool: SystemTool) -> [AppLoad]? { loads[tool] }

    func show(_ apps: [AppLoad], for tool: SystemTool) {
        if loads[tool] != apps { loads[tool] = apps }
    }

    /// Rolling window smoothing for brief GPU bursts (up to 3 recent samples).
    static func smoothed(_ value: Double, history: inout [Double], window: Int = 3) -> Double {
        history.append(value)
        if history.count > window { history.removeFirst(history.count - window) }
        return history.reduce(0, +) / Double(history.count)
    }

    /// Sleeps up to the current effective interval, waking early if hover
    /// acceleration turns active mid-wait so the open card refreshes within 1 s.
    private func sleepUntilNextSample(_ initial: Duration? = nil) async throws {
        if let initial {
            try await Task.sleep(for: initial)
            return
        }
        let clock = ContinuousClock()
        let start = clock.now
        while !Task.isCancelled {
            let target = effectiveInterval
            let elapsed = start.duration(to: clock.now)
            if elapsed >= target { return }
            let remaining = target - elapsed
            let step: Duration = remaining > .milliseconds(250) ? .milliseconds(250) : remaining
            try await Task.sleep(for: step)
        }
    }

    /// What the processors' lists are measured from. A share takes two readings: made
    /// only once a card was open, its list came a third of a second after it.
    private struct AppSample: Sendable {
        var processes: ProcessSample?
        var gpu: GPUTimes?

        static func read(_ tools: [SystemTool]) async -> AppSample {
            await Task.detached {
                AppSample(processes: tools.contains(.cpu) ? SystemProbe.processes() : nil,
                          gpu: tools.contains(.gpu) && SystemTool.gpu.listsApps ? SystemProbe.gpuTimes() : nil)
            }.value
        }

        func lists(since old: AppSample) async -> [SystemTool: [AppLoad]] {
            await Task.detached {
                var lists: [SystemTool: [AppLoad]] = [:]
                if let processes, let before = old.processes {
                    lists[.cpu] = processes.processor(since: before, limit: SystemMonitor.shownApps)
                }
                if let gpu, let before = old.gpu {
                    lists[.gpu] = SystemProbe.apps(behind: gpu.shares(since: before), limit: SystemMonitor.shownApps)
                }
                return lists
            }.value
        }
    }

    /// Runs until its task is cancelled. `isSeen` is false while the panel is
    /// open but covered, on another Space or on a sleeping display.
    func watch(_ tools: [SystemTool], isSeen: () -> Bool = { true }) async {
        guard !tools.isEmpty else { return }
        var ticks = tools.contains(.cpu) ? SystemProbe.cpuTicks() : nil
        var coreTicks = (tools.contains(.cpu) && details.contains(.cpuCores)) ? SystemProbe.cpuCoreTicks() : nil
        var traffic = tools.contains(.network) ? SystemProbe.traffic() : nil
        var gpuHistory: [Double] = []
        set(\.speeds, [])
        // Of when the rail was last out.
        set(\.loads, [:])
        set(\.gpuSmoothed, nil)
        let listed = tools.filter { $0 == .cpu || $0 == .gpu }
        var sample = listed.isEmpty ? nil : await AppSample.read(listed)
        var firstStep = true
        while !Task.isCancelled {
            if tools.contains(.battery) {
                set(\.battery, SystemProbe.battery())
                set(\.accessories, Array(SystemProbe.accessories().prefix(Self.shownAccessories)))
            }
            if tools.contains(.gpu) {
                let reading = SystemProbe.gpu()
                set(\.gpu, reading)
                if let reading {
                    set(\.gpuSmoothed, Self.smoothed(reading.busy, history: &gpuHistory))
                } else {
                    gpuHistory.removeAll()
                    set(\.gpuSmoothed, nil)
                }
            }
            if tools.contains(.memory) { set(\.memory, SystemProbe.memory()) }
            if tools.contains(.cpu) && details.contains(.cpuCores) {
                set(\.thermalState, ProcessInfo.processInfo.thermalState)
            }
            if (tools.contains(.cpu) || tools.contains(.gpu)) && details.contains(.thermalAndFans) {
                let thermal = await Task.detached { SystemSMC.read() }.value
                guard !Task.isCancelled else { return }
                set(\.thermal, thermal)
            } else {
                set(\.thermal, nil)
            }
            do {
                try await sleepUntilNextSample(firstStep ? Self.firstInterval : nil)
            } catch { return }
            firstStep = false
            // Nothing is read for nobody, and the processor's share starts
            // over rather than be an average of the time away.
            while !isSeen() {
                ticks = nil
                coreTicks = nil
                traffic = nil
                sample = nil
                gpuHistory.removeAll()
                set(\.speeds, [])
                set(\.loads, [:])
                set(\.cpuCores, nil)
                set(\.gpuSmoothed, nil)
                do { try await Task.sleep(for: interval.duration) } catch { return }
            }
            if tools.contains(.cpu) {
                let next = SystemProbe.cpuTicks()
                if let ticks, let next { set(\.cpu, next.busyShare(since: ticks)) }
                ticks = next
                if details.contains(.cpuCores) {
                    let nextCores = SystemProbe.cpuCoreTicks()
                    if let coreTicks, let nextCores, let shares = CPUTicks.perCoreBusyShares(now: nextCores, since: coreTicks) {
                        let levels = SystemProbe.perfLevelCores()
                        set(\.cpuCores, CPUCoreLoad(cores: shares, performanceCores: levels.performance, efficiencyCores: levels.efficiency))
                    }
                    coreTicks = nextCores
                } else {
                    coreTicks = nil
                    set(\.cpuCores, nil)
                }
            }
            if tools.contains(.network) {
                let next = SystemProbe.traffic()
                if let speed = traffic.flatMap({ next?.speed(since: $0) }) {
                    speeds = (speeds + [speed]).suffix(shownSpeeds)
                }
                traffic = next
            }
            if !listed.isEmpty {
                let next = await AppSample.read(listed)
                let lists = if let sample { await next.lists(since: sample) } else { [SystemTool: [AppLoad]]() }
                guard !Task.isCancelled else { return }
                for (tool, apps) in lists { show(apps, for: tool) }
                sample = next
            }
        }
    }

    /// The apps behind the memory's figure, which one reading tells: read while its
    /// card is open.
    func watchApps(for tool: SystemTool?) async {
        guard tool == .memory else { return }
        while !Task.isCancelled {
            let now = await Task.detached { SystemProbe.processes() }.value
            guard !Task.isCancelled else { return }
            show(now.memory(limit: Self.shownApps), for: .memory)
            do { try await sleepUntilNextSample() } catch { return }
        }
    }

    /// Announces only what moved, so a still figure redraws nothing.
    private func set<Value: Equatable>(_ path: ReferenceWritableKeyPath<SystemMonitor, Value>, _ value: Value) {
        if self[keyPath: path] != value { self[keyPath: path] = value }
    }
}

/// The processor's time so far, in the kernel's ticks, which wrap.
struct CPUTicks: Equatable, Sendable {
    var user: UInt32
    var system: UInt32
    var idle: UInt32
    var nice: UInt32

    func busyShare(since old: CPUTicks) -> Double? {
        let busy = UInt64(user &- old.user) + UInt64(system &- old.system) + UInt64(nice &- old.nice)
        let all = busy + UInt64(idle &- old.idle)
        return all > 0 ? Double(busy) / Double(all) : nil
    }

    /// Per-core busy shares between two `host_processor_info` snapshots.
    static func perCoreBusyShares(now: [CPUTicks], since old: [CPUTicks]) -> [Double]? {
        guard !now.isEmpty, now.count == old.count else { return nil }
        return zip(now, old).map { current, before in
            current.busyShare(since: before) ?? 0
        }
    }
}

/// Every process this user may ask about, at one moment.
struct ProcessSample: Sendable {
    struct Entry: Sendable {
        /// The app it belongs to, or its own name for a command.
        let name: String
        let seconds: Double
        let bytes: UInt64
        var app: String?
    }

    let taken: TimeInterval
    let cores: Int
    let entries: [Int32: Entry]

    /// Shares of the whole processor, as the ring's figure is, not of one core.
    func processor(since old: ProcessSample, limit: Int) -> [AppLoad] {
        let room = (taken - old.taken) * Double(max(cores, 1))
        guard room > 0 else { return [] }
        return top(limit, atLeast: 0.005) { pid, entry in
            // A process that has just started has no earlier figure, and a
            // number reused by another process would give a wrong one.
            guard let before = old.entries[pid], before.name == entry.name, entry.seconds >= before.seconds else { return 0 }
            return (entry.seconds - before.seconds) / room
        }
    }

    func memory(limit: Int) -> [AppLoad] {
        top(limit, atLeast: 1) { _, entry in Double(entry.bytes) }
    }

    private func top(_ limit: Int, atLeast least: Double, _ amount: (Int32, Entry) -> Double) -> [AppLoad] {
        AppLoad.top(limit, atLeast: least, of: entries.map {
            AppLoad(name: $0.value.name, amount: amount($0.key, $0.value), app: $0.value.app)
        })
    }
}

/// How long the graphics processor has worked for each of its clients so far.
struct GPUTimes: Sendable {
    struct Client: Sendable {
        let pid: Int32
        let seconds: Double
    }

    let taken: TimeInterval
    /// By the driver's number for the client, which is not used again. A process
    /// has several and closes some, so a sum by process would go backwards.
    let clients: [UInt64: Client]

    /// Shares of the graphics processor's time, by process.
    func shares(since old: GPUTimes) -> [Int32: Double] {
        let elapsed = taken - old.taken
        guard elapsed > 0 else { return [:] }
        var shares: [Int32: Double] = [:]
        for (id, client) in clients {
            // One that was not there before has done all its work since.
            let worked = client.seconds - (old.clients[id]?.seconds ?? 0)
            // Backwards when it closed a queue; more than there was time for when
            // it was only missed the last time.
            guard worked > 0, worked <= elapsed * 1.5 else { continue }
            shares[client.pid, default: 0] += min(worked / elapsed, 1)
        }
        return shares
    }
}

/// What each interface has carried so far.
struct NetworkTraffic: Sendable {
    /// **32 bits, and they wrap.** The kernel's fields are 64 wide, but macOS cuts
    /// them for everybody except its own tools, so a big download goes back to
    /// zero every 4 GB.
    struct Count: Sendable {
        var down: UInt32
        var up: UInt32
    }

    let taken: TimeInterval
    let interfaces: [String: Count]

    /// An interface that has just come has no earlier figure to go by.
    func speed(since old: NetworkTraffic) -> NetworkReading? {
        let time = taken - old.taken
        guard time > 0 else { return nil }
        var down = 0.0, up = 0.0
        for (name, now) in interfaces {
            guard let before = old.interfaces[name] else { continue }
            // Wrapped, or set back as on reconnecting: the two cannot be told
            // apart, so this step says nothing rather than something made up.
            guard now.down >= before.down, now.up >= before.up else { return nil }
            down += Double(now.down - before.down)
            up += Double(now.up - before.up)
        }
        return NetworkReading(down: down / time, up: up / time)
    }
}

enum SystemProbe {
    /// Asked for once: every call hands out another reference to the port.
    private static let host = mach_host_self()

    static func battery() -> BatteryReading? {
        guard let info = IOPSCopyPowerSourcesInfo()?.takeRetainedValue(),
              let sources = IOPSCopyPowerSourcesList(info)?.takeRetainedValue() as? [CFTypeRef] else { return nil }
        for source in sources {
            if let values = IOPSGetPowerSourceDescription(info, source)?.takeUnretainedValue() as? [String: Any],
               let reading = battery(from: values) { return reading }
        }
        return nil
    }

    static func battery(from values: [String: Any]) -> BatteryReading? {
        // A UPS or a mouse is a power source too.
        guard values[kIOPSTypeKey] as? String == kIOPSInternalBatteryType,
              let current = number(values[kIOPSCurrentCapacityKey]),
              let maximum = number(values[kIOPSMaxCapacityKey]), maximum > 0 else { return nil }
        let power: BatteryReading.Power = if values[kIOPSPowerSourceStateKey] as? String != kIOPSACPowerValue {
            .onBattery
        } else if values[kIOPSIsChargingKey] as? Bool == true {
            .charging
        } else if values[kIOPSIsChargedKey] as? Bool == true {
            .full
        } else {
            .pluggedIn
        }
        let minutes: Double? = switch power {
        case .onBattery: number(values[kIOPSTimeToEmptyKey])
        case .charging: number(values[kIOPSTimeToFullChargeKey])
        case .full, .pluggedIn: nil
        }
        return BatteryReading(charge: min(max(current / maximum, 0), 1), power: power,
                              secondsLeft: minutes.flatMap { $0 > 0 ? $0 * 60 : nil })
    }

    /// The devices the Batteries widget lists and `pmset -g accps` prints. The
    /// public call leaves them out, and this one, exported by the same framework,
    /// is in no public header: without it there is simply no list.
    static func accessories() -> [AccessoryBattery] {
        guard let copyByType, let info = copyByType(accessorySources)?.takeRetainedValue(),
              let sources = IOPSCopyPowerSourcesList(info)?.takeRetainedValue() as? [CFTypeRef] else { return [] }
        return accessories(from: sources.compactMap {
            IOPSGetPowerSourceDescription(info, $0)?.takeUnretainedValue() as? [String: Any]
        })
    }

    private typealias CopyByType = @convention(c) (Int32) -> Unmanaged<CFTypeRef>?
    private static let accessorySources: Int32 = 4
    private static let copyByType: CopyByType? = dlsym(
        UnsafeMutableRawPointer(bitPattern: -2), "IOPSCopyPowerSourcesByType"
    ).map { unsafeBitCast($0, to: CopyByType.self) }

    /// Earphones come as one source with their halves inside it, as a source each,
    /// or with the case beside them; one group is one device.
    static func accessories(from sources: [[String: Any]]) -> [AccessoryBattery] {
        func charge(_ values: [String: Any]) -> Double? {
            guard values["Is Present"] as? Bool != false, let current = number(values[kIOPSCurrentCapacityKey]),
                  let maximum = number(values[kIOPSMaxCapacityKey]), maximum > 0 else { return nil }
            return min(max(current / maximum, 0), 1)
        }
        var groups: [(id: String?, members: [[String: Any]])] = []
        for source in sources where source[kIOPSTypeKey] as? String == "Accessory Source" {
            let id = source["Group Identifier"] as? String
            if let id, let known = groups.firstIndex(where: { $0.id == id }) {
                groups[known].members.append(source)
            } else {
                groups.append((id, [source]))
            }
        }
        return groups.compactMap { group -> AccessoryBattery? in
            func part(_ values: [String: Any]) -> AccessoryBattery.Part? {
                (values["Part Identifier"] as? String).flatMap(AccessoryBattery.Part.init(rawValue:))
            }
            let whole = group.members.first { part($0) == nil }
            func isCharging(_ values: [String: Any]?) -> Bool? { values?[kIOPSIsChargingKey] as? Bool }
            func low(_ values: [String: Any]?) -> Double? { number(values?["Low Warn Level"]).map { $0 / 100 } }
            var parts: [AccessoryBattery.PartCharge] = []
            for values in group.members.flatMap({ [$0] + ($0["Combined Parts"] as? [[String: Any]] ?? []) }) {
                if let part = part(values), let charge = charge(values), !parts.contains(where: { $0.part == part }) {
                    // What it does not say itself, the device says for it.
                    parts.append(.init(part: part, charge: charge, isCharging: isCharging(values) ?? isCharging(whole) ?? false,
                                       low: low(values) ?? low(whole) ?? BatteryReading.low))
                }
            }
            let order: [AccessoryBattery.Part] = [.left, .right, .case]
            parts.sort { (order.firstIndex(of: $0.part) ?? 0) < (order.firstIndex(of: $1.part) ?? 0) }
            let worn = parts.filter { $0.part != .case }.map(\.charge).min() ?? parts.first?.charge
            // Not the case's, which charges on its own.
            guard let shown = whole ?? group.members.first(where: { part($0) != .case }) ?? group.members.first,
                  let charge = whole.flatMap(charge) ?? worn,
                  let name = shown[kIOPSNameKey] as? String, !name.isEmpty else { return nil }
            return AccessoryBattery(
                name: name, category: shown["Accessory Category"] as? String ?? "", charge: charge,
                // With no word for the whole, either side's, whichever macOS lists first.
                isCharging: isCharging(whole) ?? (parts.contains { $0.part != .case }
                    ? parts.contains { $0.part != .case && $0.isCharging } : isCharging(shown) == true),
                low: low(shown) ?? BatteryReading.low, parts: parts
            )
        }
        .sorted { ($0.charge, $0.name) < ($1.charge, $1.name) }
    }

    private static func number(_ value: Any?) -> Double? { (value as? NSNumber)?.doubleValue }

    static func cpuTicks() -> CPUTicks? {
        var load = host_cpu_load_info()
        var count = mach_msg_type_number_t(MemoryLayout<host_cpu_load_info>.size / MemoryLayout<integer_t>.size)
        let result = withUnsafeMutablePointer(to: &load) {
            $0.withMemoryRebound(to: integer_t.self, capacity: Int(count)) {
                host_statistics(host, HOST_CPU_LOAD_INFO, $0, &count)
            }
        }
        guard result == KERN_SUCCESS else { return nil }
        // In the order of CPU_STATE_USER, _SYSTEM, _IDLE and _NICE.
        return CPUTicks(user: load.cpu_ticks.0, system: load.cpu_ticks.1, idle: load.cpu_ticks.2, nice: load.cpu_ticks.3)
    }

    /// Per-logical-core ticks from the public `host_processor_info` API.
    static func cpuCoreTicks() -> [CPUTicks]? {
        var cpuCount: natural_t = 0
        var info: processor_info_array_t?
        var infoCount: mach_msg_type_number_t = 0
        let result = host_processor_info(host, PROCESSOR_CPU_LOAD_INFO, &cpuCount, &info, &infoCount)
        guard result == KERN_SUCCESS, let info else { return nil }
        defer {
            let byteCount = vm_size_t(Int(infoCount) * MemoryLayout<integer_t>.stride)
            vm_deallocate(mach_task_self_, vm_address_t(bitPattern: info), byteCount)
        }
        let stride = Int(CPU_STATE_MAX)
        let count = Int(cpuCount)
        guard count > 0, Int(infoCount) >= count * stride else { return nil }
        return (0..<count).map { core in
            let base = core * stride
            return CPUTicks(
                user: UInt32(bitPattern: info[base + Int(CPU_STATE_USER)]),
                system: UInt32(bitPattern: info[base + Int(CPU_STATE_SYSTEM)]),
                idle: UInt32(bitPattern: info[base + Int(CPU_STATE_IDLE)]),
                nice: UInt32(bitPattern: info[base + Int(CPU_STATE_NICE)])
            )
        }
    }

    /// Performance and efficiency core counts on Apple Silicon (nil on uniform CPUs).
    static func perfLevelCores() -> (performance: Int?, efficiency: Int?) {
        func readInt(_ name: String) -> Int? {
            var value: Int32 = 0
            var size = MemoryLayout<Int32>.size
            guard sysctlbyname(name, &value, &size, nil, 0) == 0, value > 0 else { return nil }
            return Int(value)
        }
        guard (readInt("hw.nperflevels") ?? 0) >= 2 else { return (nil, nil) }
        return (readInt("hw.perflevel0.logicalcpu"), readInt("hw.perflevel1.logicalcpu"))
    }

    /// Reads both Activity Monitor and Active memory components from one
    /// `HOST_VM_INFO64` call plus `vm.swapusage`.
    static func memory() -> MemoryReading? {
        var pages = vm_statistics64()
        var count = mach_msg_type_number_t(MemoryLayout<vm_statistics64>.size / MemoryLayout<integer_t>.size)
        let result = withUnsafeMutablePointer(to: &pages) {
            $0.withMemoryRebound(to: integer_t.self, capacity: Int(count)) {
                host_statistics64(host, HOST_VM_INFO64, $0, &count)
            }
        }
        guard result == KERN_SUCCESS else { return nil }
        let pageSize = UInt64(getpagesize())
        let internalPages = UInt64(pages.internal_page_count)
        let purgeablePages = UInt64(pages.purgeable_count)
        let app = (internalPages - min(purgeablePages, internalPages)) * pageSize
        let active = UInt64(pages.active_count) * pageSize
        let wired = UInt64(pages.wire_count) * pageSize
        let compressed = UInt64(pages.compressor_page_count) * pageSize
        let cached = (UInt64(pages.external_page_count) + purgeablePages) * pageSize
        let used = app + wired + compressed
        return MemoryReading(
            used: used,
            total: ProcessInfo.processInfo.physicalMemory,
            pressure: pressure(),
            app: app,
            active: active,
            wired: wired,
            compressed: compressed,
            cached: cached,
            swapUsed: swapUsed()
        )
    }

    private static func swapUsed() -> UInt64 {
        var swap = xsw_usage()
        var size = MemoryLayout<xsw_usage>.size
        guard sysctlbyname("vm.swapusage", &swap, &size, nil, 0) == 0 else { return 0 }
        return swap.xsu_used
    }

    /// The driver's own figure, which Activity Monitor's GPU history follows. Its
    /// names are not in Apple's documentation, so a Mac without them is offered
    /// no GPU ring instead of a zero. With two processors, the busier one.
    static func gpu() -> GPUReading? {
        var services: io_iterator_t = 0
        guard IOServiceGetMatchingServices(kIOMainPortDefault, IOServiceMatching("IOAccelerator"), &services) == KERN_SUCCESS
        else { return nil }
        defer { IOObjectRelease(services) }
        var readings: [GPUReading] = []
        while case let service = IOIteratorNext(services), service != 0 {
            defer { IOObjectRelease(service) }
            if let values = IORegistryEntryCreateCFProperty(service, "PerformanceStatistics" as CFString, kCFAllocatorDefault, 0)?
                .takeRetainedValue() as? [String: Any], let reading = gpu(from: values) { readings.append(reading) }
        }
        return readings.max { $0.busy < $1.busy }
    }

    static func gpu(from values: [String: Any]) -> GPUReading? {
        // The second is what some AMD drivers call it.
        guard let share = number(values["Device Utilization %"]) ?? number(values["GPU Activity(%)"]) else { return nil }
        return GPUReading(
            busy: min(max(share / 100, 0), 1),
            memory: number(values["In use system memory"]).flatMap { $0 > 0 ? UInt64($0) : nil },
            renderer: number(values["Renderer Utilization %"]).map { min(max($0 / 100, 0), 1) },
            tiler: number(values["Tiler Utilization %"]).map { min(max($0 / 100, 0), 1) }
        )
    }

    /// The time each client of the driver has had, which Apple's drivers keep in the
    /// registry; nil where they do not say. Every user's processes, unlike
    /// `processes`: WindowServer, which draws the screen, is often the largest.
    static func gpuTimes() -> GPUTimes? {
        var services: io_iterator_t = 0
        guard IOServiceGetMatchingServices(kIOMainPortDefault, IOServiceMatching("IOAccelerator"), &services) == KERN_SUCCESS
        else { return nil }
        defer { IOObjectRelease(services) }
        var clients: [UInt64: GPUTimes.Client] = [:]
        while case let service = IOIteratorNext(services), service != 0 {
            defer { IOObjectRelease(service) }
            var children: io_iterator_t = 0
            guard IORegistryEntryGetChildIterator(service, kIOServicePlane, &children) == KERN_SUCCESS else { continue }
            defer { IOObjectRelease(children) }
            for _ in 0..<3 {
                while case let child = IOIteratorNext(children), child != 0 {
                    defer { IOObjectRelease(child) }
                    var id: UInt64 = 0
                    if IORegistryEntryGetRegistryEntryID(child, &id) == KERN_SUCCESS,
                       let client = gpuClient(creator: property("IOUserClientCreator", of: child),
                                              usage: property("AppUsage", of: child)) { clients[id] = client }
                }
                // A client that came or went stops the walk short of the rest.
                if IOIteratorIsValid(children) != 0 { break }
                IOIteratorReset(children)
            }
        }
        return GPUTimes(taken: ProcessInfo.processInfo.systemUptime, clients: clients)
    }

    private static func property(_ name: String, of entry: io_registry_entry_t) -> Any? {
        IORegistryEntryCreateCFProperty(entry, name as CFString, kCFAllocatorDefault, 0)?.takeRetainedValue()
    }

    /// From `pid 606, WindowServer` and a time in nanoseconds for each queue.
    static func gpuClient(creator: Any?, usage: Any?) -> GPUTimes.Client? {
        guard let creator = creator as? String, creator.hasPrefix("pid "),
              let pid = Int32(creator.dropFirst(4).prefix { $0.isNumber }),
              let queues = usage as? [[String: Any]] else { return nil }
        let times = queues.compactMap { number($0["accumulatedGPUTime"]) }
        return times.isEmpty ? nil : GPUTimes.Client(pid: pid, seconds: times.reduce(0, +) / 1e9)
    }

    static func apps(behind shares: [Int32: Double], limit: Int) -> [AppLoad] {
        let names = runningNames()
        return AppLoad.top(limit, atLeast: 0.005, of: shares.compactMap { pid, share in
            name(of: pid, known: names).map { AppLoad(name: $0.0, amount: share, app: $0.app) }
        })
    }

    /// Wi-Fi and cable (`en…`) only. A VPN's traffic goes out through one of them
    /// too and would count twice, and what stays inside this Mac is not network.
    static func traffic() -> NetworkTraffic? {
        var query: [Int32] = [CTL_NET, PF_ROUTE, 0, 0, NET_RT_IFLIST2, 0]
        var size = 0
        guard sysctl(&query, 6, nil, &size, nil, 0) == 0 else { return nil }
        // An interface may come between the two calls.
        size += 4096
        var buffer = [UInt8](repeating: 0, count: size)
        guard sysctl(&query, 6, &buffer, &size, nil, 0) == 0 else { return nil }
        var interfaces: [String: NetworkTraffic.Count] = [:]
        buffer.withUnsafeBytes { bytes in
            var at = 0
            while at + MemoryLayout<if_msghdr>.size <= size {
                let head = bytes.loadUnaligned(fromByteOffset: at, as: if_msghdr.self)
                guard head.ifm_msglen > 0 else { break }
                if Int32(head.ifm_type) == RTM_IFINFO2, at + MemoryLayout<if_msghdr2>.size <= size {
                    let message = bytes.loadUnaligned(fromByteOffset: at, as: if_msghdr2.self)
                    var name = [CChar](repeating: 0, count: Int(IF_NAMESIZE))
                    if if_indextoname(UInt32(message.ifm_index), &name) != nil {
                        let name = String(decoding: name.prefix { $0 != 0 }.map(UInt8.init(bitPattern:)), as: UTF8.self)
                        if name.hasPrefix("en") {
                            interfaces[name] = .init(down: UInt32(truncatingIfNeeded: message.ifm_data.ifi_ibytes),
                                                     up: UInt32(truncatingIfNeeded: message.ifm_data.ifi_obytes))
                        }
                    }
                }
                at += Int(head.ifm_msglen)
            }
        }
        return NetworkTraffic(taken: ProcessInfo.processInfo.systemUptime, interfaces: interfaces)
    }

    private static func pressure() -> MemoryReading.Pressure {
        var level: Int32 = 0
        var size = MemoryLayout<Int32>.size
        guard sysctlbyname("kern.memorystatus_vm_pressure_level", &level, &size, nil, 0) == 0 else { return .normal }
        return switch level {
        case 4: .critical
        case 2: .high
        default: .normal
        }
    }

    /// Only the names, processor time and memory of this user's processes: the
    /// system refuses the others.
    static func processes() -> ProcessSample {
        var pids = [pid_t](repeating: 0, count: Int(max(proc_listallpids(nil, 0), 0)) + 64)
        let found = proc_listallpids(&pids, Int32(pids.count * MemoryLayout<pid_t>.size))
        var clock = mach_timebase_info_data_t()
        mach_timebase_info(&clock)
        let second = 1e9 * Double(max(clock.denom, 1)) / Double(max(clock.numer, 1))
        var entries: [Int32: ProcessSample.Entry] = [:]
        let names = runningNames()
        for pid in pids.prefix(Int(max(found, 0))) where pid > 0 {
            var usage = rusage_info_v4()
            let result = withUnsafeMutablePointer(to: &usage) {
                $0.withMemoryRebound(to: rusage_info_t?.self, capacity: 1) { proc_pid_rusage(pid, RUSAGE_INFO_V4, $0) }
            }
            guard result == 0, let (name, app) = name(of: pid, known: names) else { continue }
            entries[pid] = .init(name: name, seconds: Double(usage.ri_user_time + usage.ri_system_time) / second,
                                 bytes: usage.ri_phys_footprint, app: app)
        }
        return ProcessSample(taken: ProcessInfo.processInfo.systemUptime,
                             cores: ProcessInfo.processInfo.activeProcessorCount, entries: entries)
    }

    /// As the Finder names them, by path. Asked of the running apps and not of the
    /// files: an app run from Documents would have macOS ask for access.
    private static func runningNames() -> [String: String] {
        var names: [String: String] = [:]
        for app in NSWorkspace.shared.runningApplications {
            if let path = app.bundleURL?.path, let name = app.localizedName { names[path] = name }
        }
        return names
    }

    private static func name(of pid: pid_t, known: [String: String]) -> (String, app: String?)? {
        func text(_ bytes: [CChar]) -> String {
            String(decoding: bytes.prefix { $0 != 0 }.map(UInt8.init(bitPattern:)), as: UTF8.self)
        }
        var buffer = [CChar](repeating: 0, count: 4 * Int(MAXPATHLEN))
        let path = proc_pidpath(pid, &buffer, UInt32(buffer.count)) > 0 ? text(buffer) : nil
        if let app = path.flatMap(app(in:)) {
            return (known[app] ?? String((app as NSString).lastPathComponent.dropLast(4)), app)
        }
        var short = [CChar](repeating: 0, count: 2 * Int(MAXCOMLEN) + 1)
        if proc_name(pid, &short, UInt32(short.count)) > 0 { return (text(short), nil) }
        // Of another user's process, WindowServer's say, macOS gives only the path.
        return path.map { (($0 as NSString).lastPathComponent, nil) }
    }

    /// The outermost app a program lies in, so a browser's many helpers count
    /// as the browser.
    static func app(in path: String) -> String? {
        guard let end = path.range(of: ".app/") else { return nil }
        return String(path[..<end.lowerBound]) + ".app"
    }
}
