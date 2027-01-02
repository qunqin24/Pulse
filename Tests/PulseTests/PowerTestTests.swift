// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import AppKit
import SwiftUI
import Testing
@testable import Pulse

/// The power test in Settings: what is worked out from the rounds, what is said
/// and sent, and how the helper process is followed. Nothing here measures: the
/// helper is a shell standing in for `Pulse --power-test`.
@MainActor
@Suite("Power test", .serialized)
struct PowerTestTests {
    private static let m4 = PowerTest.Machine(
        chip: "Apple M4", macOS: "27.3.1",
        cores: [.init(name: "Performance", count: 4), .init(name: "Efficiency", count: 6)], logicalCores: 10,
        appleSilicon: true, translated: false, virtualMachine: false, power: .ac,
        lowPowerMode: false, highPowerMode: false)

    private static func round(_ kind: PowerTest.Kind, times: Double = 1) -> PowerTest.Round {
        switch kind {
        case .performance:
            PowerTest.Round(instructions: 1_000, performanceInstructions: 1_000,
                            energy: PowerTest.m4.performance * 1_000 * times,
                            performanceEnergy: PowerTest.m4.performance * 1_000 * times)
        case .efficiency:
            PowerTest.Round(instructions: 1_000, performanceInstructions: 0,
                            energy: PowerTest.m4.efficiency * 1_000 * times, performanceEnergy: 0)
        }
    }

    private static func report(
        machine: PowerTest.Machine = m4, measured: PowerTest.Measured? = nil,
        busy: Double? = 5, thermal: Bool = false
    ) -> PowerTest.Report {
        PowerTest.report(
            pulse: "9.9.9", machine: machine, measured: measured ?? PowerTest.collect { round($0) },
            busyBefore: busy, busyAfter: 5, thermalPressure: thermal)
    }

    @Test("The factor weighs each kind of core by Pulse's own costs")
    func factor() throws {
        #expect(abs(try #require(Self.report().factor) - 1) < 1e-9)
        #expect(Self.report().usable)
        let doubled = PowerTest.factor(
            efficiency: PowerTest.m4.efficiency * 2, performance: PowerTest.m4.performance)
        #expect(abs(doubled - (0.06 * 2 + 0.19) / 0.25) < 1e-9)
    }

    @Test("A round that ran on the wrong cores is repeated, a bounded number of times")
    func retries() {
        var calls = 0
        let recovered = PowerTest.collect { kind in
            calls += 1
            // The first performance round lands on efficiency cores.
            return calls == 1 ? Self.round(.efficiency) : Self.round(kind)
        }
        #expect(recovered.performance.count == PowerTest.rounds)
        #expect(recovered.discarded == 1)

        var tries = 0
        let never = PowerTest.collect { _ in
            tries += 1
            return Self.round(.efficiency)
        }
        #expect(never.performance.isEmpty)
        #expect(never.discarded == PowerTest.rounds + PowerTest.retries)
        #expect(tries == PowerTest.rounds * 2 + PowerTest.retries)
        let report = Self.report(measured: never)
        #expect(report.factor == nil)
        #expect(report.problems == [.noPerformanceRounds])
    }

    @Test("Where energy cannot be measured, there is no figure rather than a zero")
    func refusals() {
        var intel = Self.m4
        intel.appleSilicon = false
        var rosetta = Self.m4
        rosetta.translated = true
        var virtual = Self.m4
        virtual.virtualMachine = true
        for (machine, problem) in [(intel, PowerTest.Problem.intel), (rosetta, .rosetta), (virtual, .virtualMachine)] {
            let report = Self.report(machine: machine)
            #expect(report.factor == nil)
            #expect(report.problems == [problem])
            #expect(!report.usable)
        }
        let zero = PowerTest.collect { _ in
            PowerTest.Round(instructions: 1_000, performanceInstructions: 0, energy: 0, performanceEnergy: 0)
        }
        #expect(Self.report(measured: zero).problems == [.noCounter])
        #expect(Self.report(measured: zero).factor == nil)
    }

    @Test("Conditions that change the clock mark the figure as not usable")
    func conditions() {
        var machine = Self.m4
        machine.power = .battery
        machine.lowPowerMode = true
        machine.highPowerMode = true
        let report = Self.report(machine: machine, busy: 60, thermal: true)
        #expect(report.factor != nil)
        #expect(report.problems == [.battery, .lowPowerMode, .highPowerMode, .busy, .thermalPressure])
        #expect(!report.usable)
    }

    @Test("Rounds that disagree are said, and one stray round is not")
    func steadiness() {
        #expect(PowerTest.steady([1, 1, 1, 1, 3]))
        #expect(!PowerTest.steady([1, 1, 1.3, 1.3, 1.3]))
        var values = PowerTest.collect { Self.round($0) }
        values.performance = [1, 1, 1.5, 1.5, 1.5].map { $0 * PowerTest.m4.performance }
        #expect(Self.report(measured: values).problems == [.unsteady])
    }

    @Test("The copied text carries these lines and no others")
    func text() {
        let allowed: Set<String> = [
            "workload", "Pulse", "chip", "macOS", "cores", "virtual machine", "power",
            "processors busy before / after", "thermal pressure", "mJ per million instructions", "M4 reads",
            "factor (M4 = 1)", "rounds discarded", "usable", "note",
        ]
        let lines = Self.report().text.split(separator: "\n").map(String.init)
        #expect(lines.first == "Pulse power test")
        for line in lines.dropFirst() {
            #expect(allowed.contains(String(line.prefix { $0 != ":" })), "\(line)")
        }
        let text = Self.report().text
        #expect(!text.contains(NSUserName()))
        #expect(!text.contains(NSHomeDirectory()))
        #expect(text.contains("factor (M4 = 1): 1.00"))
    }

    @Test("The issue opens on the power form with the text filled in")
    func issueURL() throws {
        var machine = Self.m4
        machine.chip = "Apple M4 & friends + 1 # 2"
        let report = Self.report(machine: machine)
        let url = report.issueURL
        #expect(url.absoluteString.hasPrefix("https://github.com/qunqin24/Pulse/issues/new?"))
        #expect(!url.absoluteString.contains("+"))
        let items = try #require(URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems)
        #expect(items.map(\.name) == ["template", "title", "result"])
        #expect(items[0].value == "5-power.yml")
        #expect(items[1].value == "[Power] Apple M4 & friends + 1 # 2: 1.00 (workload 1)")
        #expect(items[2].value == report.text)

        let form = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().appendingPathComponent(".github/ISSUE_TEMPLATE/5-power.yml")
        #expect(try String(contentsOf: form, encoding: .utf8).contains("id: result"))
    }

    @Test("The helper's reply is decoded, and anything else is a failure")
    func decoding() throws {
        let report = Self.report()
        let data = try JSONEncoder().encode(report)
        #expect(PowerTestModel.result(status: 0, data: data) == .done(report))
        #expect(PowerTestModel.result(status: 1, data: data) == .failed)
        #expect(PowerTestModel.result(status: 0, data: Data("nonsense".utf8)) == .failed)
    }

    // MARK: - The helper process

    private func model(_ script: String) -> PowerTestModel {
        PowerTestModel(executable: URL(fileURLWithPath: "/bin/sh"), arguments: ["-c", script])
    }

    private func finished(_ model: PowerTestModel) async throws {
        for _ in 0..<500 where model.isRunning {
            try await Task.sleep(for: .milliseconds(10))
        }
    }

    @Test("A run ends with the helper's report, or failed")
    func runs() async throws {
        let report = Self.report()
        let json = String(decoding: try JSONEncoder().encode(report), as: UTF8.self)
        let good = model("cat <<'END'\n\(json)\nEND")
        good.start()
        #expect(good.isRunning)
        try await finished(good)
        #expect(good.state == .done(report))

        let bad = model("exit 3")
        bad.start()
        try await finished(bad)
        #expect(bad.state == .failed)

        let missing = PowerTestModel(executable: URL(fileURLWithPath: "/nonexistent/pulse"))
        missing.start()
        #expect(missing.state == .failed)
    }

    @Test("Cancel ends the helper, and its late end changes nothing")
    func cancel() async throws {
        let slow = model("exec sleep 30")
        slow.start()
        slow.cancel()
        #expect(slow.state == .cancelled)
        try await Task.sleep(for: .milliseconds(200))
        #expect(slow.state == .cancelled)
    }

    // MARK: - Rendered for review

    /// `PULSE_POWER_TEST_PREVIEW=<folder> swift test --filter PowerTestTests`
    @Test(.enabled(if: ProcessInfo.processInfo.environment["PULSE_POWER_TEST_PREVIEW"] != nil))
    func render() throws {
        let folder = URL(fileURLWithPath: try #require(ProcessInfo.processInfo.environment["PULSE_POWER_TEST_PREVIEW"]))
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { LocalizationSource.use(.system) }
        var battery = Self.m4
        battery.power = .battery
        var intel = Self.m4
        intel.appleSilicon = false
        let states: [(String, PowerTestModel.State)] = [
            ("1-idle", .idle), ("2-running", .running), ("3-done", .done(Self.report())),
            ("4-not-usable", .done(Self.report(machine: battery, busy: 60))),
            ("5-no-figure", .done(Self.report(machine: intel))), ("6-cancelled", .cancelled), ("7-failed", .failed),
        ]
        for (name, language) in [("en", AppLanguage.english), ("zh-Hans", .chineseSimplified), ("ru", .russian)] {
            LocalizationSource.use(language)
            // The narrowest the pane gets, and its usual width.
            for width in [430.0, 630.0] {
                let view = VStack(alignment: .leading, spacing: 14) {
                    ForEach(states, id: \.0) { state in
                        SettingsGroup { PowerTestRows(model: PowerTestModel(state: state.1)) }
                    }
                }
                .frame(width: width)
                .padding(20)
                .background(Color(nsColor: .windowBackgroundColor))
                let host = NSHostingView(rootView: view)
                let window = NSWindow(contentRect: CGRect(origin: .zero, size: host.fittingSize),
                                      styleMask: .borderless, backing: .buffered, defer: false)
                window.appearance = NSAppearance(named: .aqua)
                window.contentView = host
                host.layoutSubtreeIfNeeded()
                RunLoop.current.run(until: Date().addingTimeInterval(0.3))
                window.setContentSize(host.fittingSize)
                host.layoutSubtreeIfNeeded()
                let rep = try #require(host.bitmapImageRepForCachingDisplay(in: host.bounds))
                host.cacheDisplay(in: host.bounds, to: rep)
                try #require(rep.representation(using: .png, properties: [:]))
                    .write(to: folder.appendingPathComponent("\(name)-\(Int(width)).png"))
                window.contentView = nil
            }
        }
    }
}
