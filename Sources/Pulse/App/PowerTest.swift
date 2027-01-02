// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import CoreGraphics
import Darwin
import Foundation
import IOKit.ps

/// `Pulse --power-test`: what an instruction costs in energy on this Mac's chip,
/// measured over a fixed, made-up workload in a process of its own, and printed
/// as JSON. Settings → About starts it (`PowerTestModel`). It reads no setting,
/// credential or usage record and opens no connection. Method: `Docs/power.md`.
enum PowerTest {
    static let modeArgument = "--power-test"

    /// Change this with any change to the work or the timing: figures compare
    /// only within one number.
    static let workload = 1

    /// mJ per million instructions, efficiency and performance cores, read by
    /// workload 1 on the Mac mini M4 (`Docs/power.md`). Every factor is against these.
    static let m4 = (efficiency: 0.0430, performance: 0.2240)

    /// The two costs Pulse's own work has on an M4 (`Docs/power.md`, "The formula").
    /// About half of its instructions run on performance cores, so a chip's factor
    /// is the two ratios weighted by these.
    static let weight = (efficiency: 0.06, performance: 0.19)

    /// Rounds of each kind, and how many more may replace rounds that did not run
    /// where they were meant to.
    static let rounds = 5
    static let retries = 4

    // MARK: - The report

    struct CoreLevel: Codable, Equatable, Sendable {
        var name: String
        var count: Int
    }

    enum PowerSource: String, Codable, Equatable, Sendable {
        case ac, battery, unknown
    }

    /// What of this Mac changes the figure. Nothing that says whose it is.
    struct Machine: Codable, Equatable, Sendable {
        var chip: String
        var macOS: String
        var cores: [CoreLevel]
        var logicalCores: Int
        var appleSilicon: Bool
        var translated: Bool
        var virtualMachine: Bool
        var power: PowerSource
        var lowPowerMode: Bool
        var highPowerMode: Bool
    }

    /// Why there is no figure, or why the figure should not be used.
    enum Problem: String, Codable, Equatable, Sendable, CaseIterable {
        case intel, rosetta, virtualMachine, noCounter, noEfficiencyRounds, noPerformanceRounds
        case battery, lowPowerMode, highPowerMode, busy, thermalPressure, unsteady
    }

    struct Cost: Codable, Equatable, Sendable {
        var median: Double
        var low: Double
        var high: Double
    }

    struct Report: Codable, Equatable, Sendable {
        var workload: Int
        var pulse: String
        var machine: Machine
        /// Percent of all processors in use before and after.
        var busyBefore: Double?
        var busyAfter: Double?
        var thermalPressure: Bool
        var efficiency: Cost?
        var performance: Cost?
        var discarded: Int
        /// Energy for the same work, an M4's being 1.
        var factor: Double?
        var problems: [Problem]

        var usable: Bool { factor != nil && problems.isEmpty }
    }

    // MARK: - Working it out

    /// One round's counters: millions of instructions and millijoules, in all and
    /// on performance cores.
    struct Round: Equatable, Sendable {
        var instructions: Double
        var performanceInstructions: Double
        var energy: Double
        var performanceEnergy: Double

        var performanceShare: Double { instructions > 0 ? performanceInstructions / instructions : 0 }
        var counted: Bool { instructions > 0 && energy > 0 }

        /// mJ per million instructions, or nil where the round did not run on
        /// those cores or a counter stayed at zero.
        var performanceCost: Double? {
            guard counted, performanceShare >= 0.8, performanceEnergy > 0 else { return nil }
            return performanceEnergy / performanceInstructions
        }

        var efficiencyCost: Double? {
            let slow = instructions - performanceInstructions
            guard counted, performanceShare <= 0.1, energy > performanceEnergy else { return nil }
            return (energy - performanceEnergy) / slow
        }
    }

    enum Kind: Sendable { case efficiency, performance }

    struct Measured: Equatable, Sendable {
        var efficiency: [Double] = []
        var performance: [Double] = []
        var discarded = 0
        var noCounter = false
    }

    /// Alternates the two kinds until each has its rounds or its retries are spent.
    static func collect(_ measure: (Kind) -> Round) -> Measured {
        var found = Measured()
        var tries: [Kind: Int] = [:]
        while true {
            var ran = false
            for kind in [Kind.performance, .efficiency] {
                let have = kind == .performance ? found.performance.count : found.efficiency.count
                guard have < rounds, tries[kind, default: 0] < rounds + retries else { continue }
                tries[kind, default: 0] += 1
                ran = true
                let round = measure(kind)
                guard round.counted else {
                    found.noCounter = true
                    return found
                }
                if let cost = kind == .performance ? round.performanceCost : round.efficiencyCost {
                    if kind == .performance { found.performance.append(cost) } else { found.efficiency.append(cost) }
                } else {
                    found.discarded += 1
                }
            }
            if !ran { return found }
        }
    }

    static func cost(_ values: [Double]) -> Cost? {
        guard values.count >= rounds else { return nil }
        let sorted = values.sorted()
        return Cost(median: sorted[sorted.count / 2], low: sorted[0], high: sorted[sorted.count - 1])
    }

    /// Whether the rounds agree, the highest and the lowest left out.
    static func steady(_ values: [Double]) -> Bool {
        guard values.count >= rounds else { return true }
        let middle = values.sorted().dropFirst().dropLast()
        guard let low = middle.first, let high = middle.last, low > 0 else { return true }
        return (high - low) / low <= 0.15
    }

    static func factor(efficiency: Double, performance: Double) -> Double {
        (weight.efficiency * efficiency / m4.efficiency + weight.performance * performance / m4.performance)
            / (weight.efficiency + weight.performance)
    }

    /// Why nothing can be measured here, found before any work is done.
    static func refusal(_ machine: Machine) -> Problem? {
        if machine.translated { return .rosetta }
        if !machine.appleSilicon { return .intel }
        if machine.virtualMachine { return .virtualMachine }
        return nil
    }

    static func report(
        pulse: String, machine: Machine, measured: Measured?,
        busyBefore: Double?, busyAfter: Double?, thermalPressure: Bool
    ) -> Report {
        var report = Report(
            workload: workload, pulse: pulse, machine: machine, busyBefore: busyBefore, busyAfter: busyAfter,
            thermalPressure: thermalPressure, discarded: measured?.discarded ?? 0, problems: []
        )
        if let refusal = refusal(machine) {
            report.problems = [refusal]
            return report
        }
        guard let measured, !measured.noCounter else {
            report.problems = [.noCounter]
            return report
        }
        report.efficiency = cost(measured.efficiency)
        report.performance = cost(measured.performance)
        if report.efficiency == nil { report.problems.append(.noEfficiencyRounds) }
        if report.performance == nil { report.problems.append(.noPerformanceRounds) }
        if let slow = report.efficiency?.median, let fast = report.performance?.median {
            report.factor = factor(efficiency: slow, performance: fast)
        }
        if machine.power == .battery { report.problems.append(.battery) }
        if machine.lowPowerMode { report.problems.append(.lowPowerMode) }
        if machine.highPowerMode { report.problems.append(.highPowerMode) }
        if [busyBefore, busyAfter].contains(where: { ($0 ?? 0) > 25 }) { report.problems.append(.busy) }
        if thermalPressure { report.problems.append(.thermalPressure) }
        if !steady(measured.efficiency) || !steady(measured.performance) { report.problems.append(.unsteady) }
        return report
    }

    // MARK: - The mode

    /// Never returns.
    static func run() -> Never {
        let parent = watchParent()
        defer { parent?.cancel() }
        // A helper that hangs must not stay behind.
        DispatchQueue.global().asyncAfter(deadline: .now() + 180) { exit(1) }
        // No App Nap, and no sleep, while it measures.
        let activity = ProcessInfo.processInfo.beginActivity(
            options: [.userInitiated, .idleSystemSleepDisabled], reason: "Measuring power use")
        defer { ProcessInfo.processInfo.endActivity(activity) }

        let machine = thisMachine()
        var measured: Measured?
        var before: Double?
        var after: Double?
        var thermal = ProcessInfo.processInfo.thermalState != .nominal
        if refusal(machine) == nil {
            before = busy()
            measured = collect { kind in
                thermal = thermal || ProcessInfo.processInfo.thermalState != .nominal
                return measureRound(kind, performanceCores: machine.cores.first?.count ?? 1)
            }
            after = busy()
        }
        let version = Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "unbundled"
        let result = report(
            pulse: version, machine: machine, measured: measured,
            busyBefore: before, busyAfter: after, thermalPressure: thermal)
        guard let data = try? JSONEncoder().encode(result) else { exit(1) }
        FileHandle.standardOutput.write(data + Data("\n".utf8))
        exit(0)
    }

    /// The Settings window's helper ends with the Pulse that started it, however
    /// that one ends.
    private static func watchParent() -> (any DispatchSourceProcess)? {
        let parent = getppid()
        guard parent > 1 else { return nil }
        let source = DispatchSource.makeProcessSource(identifier: parent, eventMask: .exit, queue: .global())
        source.setEventHandler { exit(1) }
        source.resume()
        return source
    }

    // MARK: - The workload

    /// A background thread runs on efficiency cores alone. User-interactive
    /// threads, one for each performance core, stay on those and hold them at the
    /// clock they have with all of them busy: one thread alone runs at a clock that
    /// depends on what else the Mac is doing, and the cost of an instruction with it.
    private static func measureRound(_ kind: Kind, performanceCores: Int) -> Round {
        let seconds = kind == .performance ? 2.0 : 4.0
        // Not counted: the time macOS takes to move the threads and set the clock.
        let lead = 0.3
        let input = sample()
        let running = DispatchGroup()
        let end = now() + UInt64((lead + seconds) * 1e9)
        for _ in 0..<(kind == .performance ? max(performanceCores, 1) : 1) {
            running.enter()
            let thread = Thread {
                // A little past the second reading, so every thread is at work for it.
                while now() < end + 50_000_000 {
                    autoreleasepool { unit(input) }
                }
                running.leave()
            }
            thread.qualityOfService = kind == .performance ? .userInteractive : .background
            thread.start()
        }
        Thread.sleep(forTimeInterval: lead)
        let before = counters()
        Thread.sleep(forTimeInterval: seconds)
        let after = counters()
        running.wait()
        guard let before, let after else {
            return Round(instructions: 0, performanceInstructions: 0, energy: 0, performanceEnergy: 0)
        }
        return Round(
            instructions: after.instructions - before.instructions,
            performanceInstructions: after.performanceInstructions - before.performanceInstructions,
            energy: after.energy - before.energy,
            performanceEnergy: after.performanceEnergy - before.performanceEnergy)
    }

    private static func now() -> UInt64 { clock_gettime_nsec_np(CLOCK_UPTIME_RAW) }

    private static func sample() -> Data {
        let rows: [[String: Any]] = (0..<400).map {
            ["id": "m\($0)", "used": $0 * 37, "share": Double($0) / 7, "at": "2026-12-20T08:00:00Z"]
        }
        return (try? JSONSerialization.data(withJSONObject: ["rows": rows])) ?? Data()
    }

    /// Reads a made-up reply and draws thirty circles: the two things Pulse's own
    /// work is made of.
    private static func unit(_ input: Data) {
        let object = try? JSONSerialization.jsonObject(with: input) as? [String: Any]
        var totals: [String: Int] = [:]
        for row in object?["rows"] as? [[String: Any]] ?? [] {
            totals[row["id"] as? String ?? "", default: 0] += row["used"] as? Int ?? 0
        }
        guard let context = CGContext(
            data: nil, width: 400, height: 400, bitsPerComponent: 8, bytesPerRow: 0,
            space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
        else { return }
        for index in 0..<30 {
            context.setFillColor(red: Double(index) / 30, green: Double(totals.count % 2) / 2, blue: 0.2, alpha: 0.5)
            context.fillEllipse(in: CGRect(x: index * 8, y: index * 8, width: 120, height: 120))
        }
    }

    /// This process's own counters, which macOS lets it read without a password.
    private static func counters() -> Round? {
        var info = rusage_info_v6()
        let failed = withUnsafeMutablePointer(to: &info) {
            $0.withMemoryRebound(to: rusage_info_t?.self, capacity: 1) {
                proc_pid_rusage(getpid(), RUSAGE_INFO_V6, $0)
            }
        }
        guard failed == 0 else { return nil }
        return Round(
            instructions: Double(info.ri_instructions) / 1e6,
            performanceInstructions: Double(info.ri_pinstructions) / 1e6,
            energy: Double(info.ri_energy_nj) / 1e6,
            performanceEnergy: Double(info.ri_penergy_nj) / 1e6)
    }

    // MARK: - This Mac

    private static func text(_ name: String) -> String {
        var size = 0
        guard sysctlbyname(name, nil, &size, nil, 0) == 0, size > 0 else { return "" }
        var buffer = [UInt8](repeating: 0, count: size)
        guard sysctlbyname(name, &buffer, &size, nil, 0) == 0 else { return "" }
        return String(decoding: buffer.prefix { $0 != 0 }, as: UTF8.self)
    }

    private static func number(_ name: String) -> Int {
        var value: Int32 = 0
        var size = MemoryLayout<Int32>.size
        return sysctlbyname(name, &value, &size, nil, 0) == 0 ? Int(value) : 0
    }

    private static func thisMachine() -> Machine {
        #if arch(arm64)
        let appleSilicon = true
        #else
        let appleSilicon = false
        #endif
        let version = ProcessInfo.processInfo.operatingSystemVersion
        let levels = (0..<number("hw.nperflevels")).map {
            CoreLevel(name: text("hw.perflevel\($0).name"), count: number("hw.perflevel\($0).physicalcpu"))
        }
        let translated = number("sysctl.proc_translated") == 1
        return Machine(
            chip: text("machdep.cpu.brand_string"),
            macOS: "\(version.majorVersion).\(version.minorVersion).\(version.patchVersion)",
            cores: levels, logicalCores: number("hw.logicalcpu"),
            appleSilicon: appleSilicon || translated, translated: translated,
            virtualMachine: number("kern.hv_vmm_present") == 1,
            power: powerSource(), lowPowerMode: ProcessInfo.processInfo.isLowPowerModeEnabled,
            highPowerMode: highPowerMode())
    }

    private static func powerSource() -> PowerSource {
        guard let info = IOPSCopyPowerSourcesInfo()?.takeRetainedValue(),
              let type = IOPSGetProvidingPowerSourceType(info)?.takeUnretainedValue() as String?
        else { return .unknown }
        return type == kIOPSACPowerValue ? .ac : .battery
    }

    /// High Power Mode has no public call; `pmset` says it.
    private static func highPowerMode() -> Bool {
        let process = Process()
        let pipe = Pipe()
        process.executableURL = URL(fileURLWithPath: "/usr/bin/pmset")
        process.arguments = ["-g"]
        process.standardOutput = pipe
        guard (try? process.run()) != nil else { return false }
        let output = String(decoding: pipe.fileHandleForReading.readDataToEndOfFile(), as: UTF8.self)
        process.waitUntilExit()
        return output.range(of: #"(?m)^\s*powermode\s+2"#, options: .regularExpression) != nil
    }

    /// Percent of all processors in use over two seconds.
    private static func busy() -> Double? {
        func ticks() -> (idle: Double, all: Double)? {
            var load = host_cpu_load_info()
            var count = mach_msg_type_number_t(MemoryLayout<host_cpu_load_info>.size / MemoryLayout<integer_t>.size)
            let result = withUnsafeMutablePointer(to: &load) {
                $0.withMemoryRebound(to: integer_t.self, capacity: Int(count)) {
                    host_statistics(mach_host_self(), HOST_CPU_LOAD_INFO, $0, &count)
                }
            }
            guard result == KERN_SUCCESS else { return nil }
            let values = load.cpu_ticks
            let idle = Double(values.2)
            return (idle, Double(values.0) + Double(values.1) + idle + Double(values.3))
        }
        guard let first = ticks() else { return nil }
        Thread.sleep(forTimeInterval: 2)
        guard let second = ticks(), second.all > first.all else { return nil }
        return 100 * (1 - (second.idle - first.idle) / (second.all - first.all))
    }
}
