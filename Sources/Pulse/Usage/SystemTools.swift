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

    /// Whether its card lists the apps behind the figure. For the graphics
    /// processor macOS does not say, and for the network only a tool that would
    /// have to run all the while.
    var listsApps: Bool { self == .cpu || self == .memory }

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

struct MemoryReading: Equatable, Sendable {
    /// The kernel's own verdict, which is what the ring is coloured by: macOS
    /// keeps most of the memory in use on purpose, so a high share is not a fault.
    enum Pressure: Equatable, Sendable { case normal, high, critical }

    let used: UInt64
    let total: UInt64
    let pressure: Pressure

    var fraction: Double { total > 0 ? min(Double(used) / Double(total), 1) : 0 }
}

struct GPUReading: Equatable, Sendable {
    let busy: Double
    /// Left out where the driver does not say, as on most Intel Macs.
    var memory: UInt64?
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
}

/// Reads the figures while the rail is drawn out, and the apps behind them only
/// while their card is open. Nothing is kept and nothing is sent anywhere.
@MainActor
@Observable
final class SystemMonitor {
    var interval = SystemToolInterval.default
    /// The first processor figure needs two samples; this far apart, it is
    /// there about when the rail has finished opening.
    static let firstInterval: Duration = .milliseconds(500)
    static let firstAppsInterval: Duration = .milliseconds(350)
    static let shownApps = 4
    /// A minute's worth, for the card's curve.
    var shownSpeeds: Int { 60 / interval.rawValue }
    static let busy = 0.9

    var battery: BatteryReading?
    var cpu: Double?
    var gpu: GPUReading?
    var memory: MemoryReading?
    /// The last minute, newest last. It starts over when the panel has been out
    /// of sight, or the curve would close the gap.
    var speeds: [NetworkReading] = []
    var network: NetworkReading? { speeds.last }
    /// The open card's list. Kept with the tool it is for: one is shares and the
    /// other bytes, and the pointer goes from one card straight to the next.
    private var loads: (tool: SystemTool, apps: [AppLoad])?

    /// Nil until the first list for this tool is in.
    func apps(for tool: SystemTool) -> [AppLoad]? {
        loads.flatMap { $0.tool == tool ? $0.apps : nil }
    }

    func show(_ apps: [AppLoad], for tool: SystemTool) {
        if self.apps(for: tool) != apps { loads = (tool, apps) }
    }

    /// Runs until its task is cancelled. `isSeen` is false while the panel is
    /// open but covered, on another Space or on a sleeping display.
    func watch(_ tools: [SystemTool], isSeen: () -> Bool = { true }) async {
        guard !tools.isEmpty else { return }
        var ticks = tools.contains(.cpu) ? SystemProbe.cpuTicks() : nil
        var traffic = tools.contains(.network) ? SystemProbe.traffic() : nil
        set(\.speeds, [])
        var wait = Self.firstInterval
        while !Task.isCancelled {
            if tools.contains(.battery) { set(\.battery, SystemProbe.battery()) }
            if tools.contains(.gpu) { set(\.gpu, SystemProbe.gpu()) }
            if tools.contains(.memory) { set(\.memory, SystemProbe.memory()) }
            do { try await Task.sleep(for: wait) } catch { return }
            wait = interval.duration
            // Nothing is read for nobody, and the processor's share starts
            // over rather than be an average of the time away.
            while !isSeen() {
                ticks = nil
                traffic = nil
                set(\.speeds, [])
                do { try await Task.sleep(for: interval.duration) } catch { return }
            }
            if tools.contains(.cpu) {
                let next = SystemProbe.cpuTicks()
                if let ticks, let next { set(\.cpu, next.busyShare(since: ticks)) }
                ticks = next
            }
            if tools.contains(.network) {
                let next = SystemProbe.traffic()
                if let speed = traffic.flatMap({ next?.speed(since: $0) }) {
                    speeds = (speeds + [speed]).suffix(shownSpeeds)
                }
                traffic = next
            }
        }
    }

    /// The apps behind the open card's figure.
    func watchApps(for tool: SystemTool?) async {
        loads = nil
        guard let tool, tool.listsApps else { return }
        var before = await Task.detached { SystemProbe.processes() }.value
        guard !Task.isCancelled else { return }
        if tool == .memory { show(before.memory(limit: Self.shownApps), for: tool) }
        while !Task.isCancelled {
            do { try await Task.sleep(for: tool == .cpu && loads == nil ? Self.firstAppsInterval : interval.duration) } catch { return }
            let now = await Task.detached { SystemProbe.processes() }.value
            guard !Task.isCancelled else { return }
            show(tool == .cpu ? now.processor(since: before, limit: Self.shownApps)
                              : now.memory(limit: Self.shownApps), for: tool)
            before = now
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
        var sums: [String: Double] = [:]
        var places: [String: String] = [:]
        for (pid, entry) in entries {
            sums[entry.name, default: 0] += amount(pid, entry)
            if let app = entry.app { places[entry.name] = app }
        }
        return sums.filter { $0.value >= least }
            .sorted { ($0.value, $1.key) > ($1.value, $0.key) }
            .prefix(limit)
            .map { AppLoad(name: $0.key, amount: $0.value, app: places[$0.key]) }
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
            down += Self.moved(now.down, before.down, in: time)
            up += Self.moved(now.up, before.up, in: time)
        }
        return NetworkReading(down: down / time, up: up / time)
    }

    /// A counter that went back has wrapped, unless that would be faster than
    /// 10 Gbit/s: then the interface was set back, as on reconnecting, and
    /// nothing is known about this step.
    private static func moved(_ now: UInt32, _ before: UInt32, in time: TimeInterval) -> Double {
        let moved = Double(now &- before)
        return now < before && moved > 1.25e9 * time ? 0 : moved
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

    /// Used as Activity Monitor counts it: what apps hold, what the system has
    /// wired down and what is compressed. Cached files can go at once and are
    /// not counted.
    static func memory() -> MemoryReading? {
        var pages = vm_statistics64()
        var count = mach_msg_type_number_t(MemoryLayout<vm_statistics64>.size / MemoryLayout<integer_t>.size)
        let result = withUnsafeMutablePointer(to: &pages) {
            $0.withMemoryRebound(to: integer_t.self, capacity: Int(count)) {
                host_statistics64(host, HOST_VM_INFO64, $0, &count)
            }
        }
        guard result == KERN_SUCCESS else { return nil }
        let apps = UInt64(pages.internal_page_count) - min(UInt64(pages.purgeable_count), UInt64(pages.internal_page_count))
        let used = (apps + UInt64(pages.wire_count) + UInt64(pages.compressor_page_count)) * UInt64(getpagesize())
        return MemoryReading(used: used, total: ProcessInfo.processInfo.physicalMemory, pressure: pressure())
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
        return GPUReading(busy: min(max(share / 100, 0), 1),
                          memory: number(values["In use system memory"]).flatMap { $0 > 0 ? UInt64($0) : nil })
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
        // As the Finder names them. Asked of the running apps and not of the
        // files: an app run from Documents would have macOS ask for access.
        var names: [String: String] = [:]
        for app in NSWorkspace.shared.runningApplications {
            if let path = app.bundleURL?.path, let name = app.localizedName { names[path] = name }
        }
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

    private static func name(of pid: pid_t, known: [String: String]) -> (String, app: String?)? {
        var path = [CChar](repeating: 0, count: 4 * Int(MAXPATHLEN))
        if proc_pidpath(pid, &path, UInt32(path.count)) > 0,
           let app = app(in: String(decoding: path.prefix { $0 != 0 }.map(UInt8.init(bitPattern:)), as: UTF8.self)) {
            return (known[app] ?? String((app as NSString).lastPathComponent.dropLast(4)), app)
        }
        var short = [CChar](repeating: 0, count: 2 * Int(MAXCOMLEN) + 1)
        guard proc_name(pid, &short, UInt32(short.count)) > 0 else { return nil }
        return (String(decoding: short.prefix { $0 != 0 }.map(UInt8.init(bitPattern:)), as: UTF8.self), nil)
    }

    /// The outermost app a program lies in, so a browser's many helpers count
    /// as the browser.
    static func app(in path: String) -> String? {
        guard let end = path.range(of: ".app/") else { return nil }
        return String(path[..<end.lowerBound]) + ".app"
    }
}
