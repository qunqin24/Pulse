// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import AppKit
import SwiftUI
import Testing
@testable import Pulse

/// What the parts of Pulse that keep running cost, each on its own: the panel, this
/// Mac's figures, an open card, a robot. Opt-in and run by `Scripts/power.py`, which
/// prints the table and compares two of them (`Docs/power.md`).
///
/// **A new feature that repeats something adds itself to `scenes`.** Everything is made
/// up here: no account, no network, no setting of the person running it.
extension PanelGlobalsSuite {
    @Suite("Power", .enabled(if: ProcessInfo.processInfo.environment["PULSE_POWER"] != nil)) @MainActor
    struct PowerTests {
        private struct Scene {
            let name: String
            /// Puts it on screen; what comes back takes it off again.
            let show: @MainActor () async throws -> @MainActor () -> Void
        }

        private static let scenes: [Scene] = [
            Scene(name: "nothing") { {} },
            Scene(name: "panel") { try panel([]) },
            Scene(name: "panel, every utility") { try panel(SystemTool.allCases) },
            Scene(name: "panel, every utility at 1 s") { try panel(SystemTool.allCases, every: .second) },
            Scene(name: "CPU card open") { card(.cpu) },
            Scene(name: "network card open") { card(.network) },
            Scene(name: "robot at rest") { robot(.idle) },
            Scene(name: "robot working") { robot(.working) },
        ]

        @Test("Measures every scene in turn")
        func measure() async throws {
            let environment = ProcessInfo.processInfo.environment
            let output = try #require(environment["PULSE_POWER"])
            // Two readings of the figures read every 3 s, and the same number in each round.
            let seconds = environment["PULSE_POWER_SECONDS"].flatMap(Double.init) ?? 6
            let rounds = environment["PULSE_POWER_ROUNDS"].flatMap(Int.init) ?? 3
            let only = environment["PULSE_POWER_ONLY"]?.split(separator: ",").map { $0.trimmingCharacters(in: .whitespaces) }
            let scenes = Self.scenes.filter { scene in only?.contains { scene.name.contains($0) } ?? true }
            try #require(!scenes.isEmpty, "no scene has that name")

            runAsApp()
            var found: [String: [[String: Double]]] = [:]
            // By rounds, not scene by scene: what else the Mac does drifts, and falls on all alike.
            for _ in 0..<rounds {
                for scene in scenes {
                    let remove = try await scene.show()
                    // Opening is not what goes on costing.
                    try await Task.sleep(for: .seconds(2))
                    let before = try #require(Spent.now())
                    try await Task.sleep(for: .seconds(seconds))
                    let after = try #require(Spent.now())
                    remove()
                    found[scene.name, default: []].append(after.rate(since: before))
                    try await Task.sleep(for: .milliseconds(300))
                }
            }
            let report: [String: Any] = ["order": scenes.map(\.name), "scenes": found]
            try JSONSerialization.data(withJSONObject: report, options: [.prettyPrinted, .sortedKeys])
                .write(to: URL(fileURLWithPath: output))
        }

        /// The app's own loop, as in Pulse. A test has only a bare one: there a window never
        /// hears that it can be seen, so the panel reads nothing, and every frame of an
        /// animation is drawn on the main thread, at many times what it costs in the app. Started from
        /// a timer, since inside a task it would hold up every other one, and never stopped:
        /// the process ends with the test.
        private func runAsApp() {
            NSApplication.shared.setActivationPolicy(.accessory)
            RunLoop.main.add(Timer(timeInterval: 0, repeats: false) { _ in
                MainActor.assumeIsolated { NSApp.run() }
            }, forMode: .common)
        }

        // MARK: - What is measured

        /// The real panel, drawn out, with two services that have no reading. Clear, and
        /// blind to the pointer, but on screen: out of sight it reads nothing.
        private static func panel(_ tools: [SystemTool], every interval: SystemToolInterval = .default) throws -> @MainActor () -> Void {
            let name = "power-\(UUID().uuidString)"
            let defaults = try #require(UserDefaults(suiteName: name))
            let settings = AppSettings(enabledAccounts: ["claudeCode", "codex"], defaults: defaults)
            settings.autoCollapse = false
            settings.systemTools = Set(tools)
            settings.systemToolInterval = interval
            let scratch = FileManager.default.temporaryDirectory.appendingPathComponent("\(name).json")
            let store = UsageStore(settings: settings, cache: UsageCache(file: scratch))
            let placement = PanelPlacement(dock: .edge(.right), horizontalRatio: 0.5, verticalRatio: 0.5)
            let before = Set(NSApplication.shared.windows.map(ObjectIdentifier.init))
            let controller = FloatingPanelController(store: store, settings: settings, placement: placement)
            let window = try #require(NSApplication.shared.windows.first {
                !before.contains(ObjectIdentifier($0)) && $0 is NSPanel
            })
            window.alphaValue = 0.01
            window.ignoresMouseEvents = true
            controller.show()
            return {
                controller.toggle()
                defaults.removePersistentDomain(forName: name)
                try? FileManager.default.removeItem(at: scratch)
            }
        }

        /// One utility's card with its figures read as the panel reads them. The pointer is
        /// what opens a card, and a test has none.
        private static func card(_ tool: SystemTool) -> @MainActor () -> Void {
            let monitor = SystemMonitor()
            monitor.pointedTool = tool
            return window(DetailCardShell(edge: .right, pointerCenter: 40) {
                SystemToolCard(tool: tool, monitor: monitor)
            }
            .task { await monitor.watch([tool]) }
            .task { await monitor.watchCard(for: tool) })
        }

        private static func robot(_ mood: RobotMood) -> @MainActor () -> Void {
            window(RobotMarkView(mood: mood, gesture: nil, size: 27, room: 32, isLive: true, figure: "cat").padding(20))
        }

        private static func window(_ view: some View) -> @MainActor () -> Void {
            let host = NSHostingView(rootView: view)
            let corner = NSScreen.main?.visibleFrame.origin ?? .zero
            let window = NSWindow(contentRect: CGRect(origin: corner, size: host.fittingSize), styleMask: .borderless,
                                  backing: .buffered, defer: false)
            window.isReleasedWhenClosed = false
            window.isOpaque = false
            window.backgroundColor = .clear
            window.alphaValue = 0.01
            window.ignoresMouseEvents = true
            window.contentView = host
            window.orderFrontRegardless()
            return {
                window.orderOut(nil)
                window.contentView = nil
            }
        }

        // MARK: - What it cost

        /// This process's totals, as macOS keeps them.
        private struct Spent {
            let at: ContinuousClock.Instant
            let cpu: Double, energy: Double, wakeups: Double, instructions: Double

            static func now() -> Spent? {
                var info = rusage_info_v6()
                let result = withUnsafeMutablePointer(to: &info) {
                    $0.withMemoryRebound(to: rusage_info_t?.self, capacity: 1) {
                        proc_pid_rusage(getpid(), RUSAGE_INFO_V6, $0)
                    }
                }
                guard result == 0 else { return nil }
                var base = mach_timebase_info_data_t()
                mach_timebase_info(&base)
                let tick = Double(base.numer) / Double(base.denom) / 1e6
                return Spent(at: .now, cpu: Double(info.ri_user_time + info.ri_system_time) * tick,
                             energy: Double(info.ri_energy_nj) / 1e6,
                             wakeups: Double(info.ri_pkg_idle_wkups + info.ri_interrupt_wkups),
                             instructions: Double(info.ri_instructions) / 1e6)
            }

            /// Each a second: milliseconds of processor, millijoules (so milliwatts), wakeups, and
            /// millions of instructions.
            func rate(since old: Spent) -> [String: Double] {
                let seconds = (at - old.at) / .seconds(1)
                return ["cpu": (cpu - old.cpu) / seconds, "energy": (energy - old.energy) / seconds,
                        "wakeups": (wakeups - old.wakeups) / seconds,
                        "instructions": (instructions - old.instructions) / seconds]
            }
        }
    }
}
