// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// What leaves the Mac, and only when the person copies it or submits the issue:
/// the block of text, and the address of a filled-in issue. In English, for the
/// table in `Docs/power.md`.
extension PowerTest.Report {
    var text: String {
        let cores = machine.cores.map { "\($0.count) \($0.name)" }.joined(separator: ", ")
        var lines = [
            "Pulse power test",
            "workload: \(workload)",
            "Pulse: \(pulse)",
            "chip: \(machine.chip.isEmpty ? "unknown" : machine.chip)",
            "macOS: \(machine.macOS)",
            "cores: \(cores.isEmpty ? "\(machine.logicalCores) logical" : cores)",
            "virtual machine: \(machine.virtualMachine ? "yes" : "no")",
            "power: \(machine.power.rawValue), Low Power Mode \(machine.lowPowerMode ? "on" : "off"), "
                + "High Power Mode \(machine.highPowerMode ? "on" : "off")",
        ]
        if busyBefore != nil || busyAfter != nil {
            let percent = { (value: Double?) in value.map { String(format: "%.0f%%", $0) } ?? "?" }
            lines.append("processors busy before / after: \(percent(busyBefore)) / \(percent(busyAfter))")
        }
        lines.append("thermal pressure: \(thermalPressure ? "yes" : "no")")
        if let efficiency, let performance {
            let range = { (cost: PowerTest.Cost) in String(format: "%.4f (%.4f–%.4f)", cost.median, cost.low, cost.high) }
            lines.append("mJ per million instructions: E \(range(efficiency)), P \(range(performance))")
            lines.append(String(format: "M4 reads: E %.4f, P %.4f", PowerTest.m4.efficiency, PowerTest.m4.performance))
        }
        if let factor, let efficiency, let performance {
            lines.append(String(
                format: "factor (M4 = 1): %.2f (E %.2f, P %.2f)", factor,
                efficiency.median / PowerTest.m4.efficiency, performance.median / PowerTest.m4.performance))
        }
        let names = Set(machine.cores.map(\.name))
        if !names.isEmpty, names != ["Performance", "Efficiency"] {
            lines.append("note: these core levels are not the M4's; which of them macOS counts as P is not checked")
        }
        lines.append("rounds discarded: \(discarded)")
        lines.append("usable: " + (usable ? "yes" : "no (\(problems.map(\.rawValue).joined(separator: ", ")))"))
        return lines.joined(separator: "\n")
    }

    /// A new issue on the power form (`.github/ISSUE_TEMPLATE/5-power.yml`) with the
    /// title and the result filled in. Blank issues are off, so it has to be a form.
    var issueURL: URL {
        let chip = machine.chip.isEmpty ? "unknown chip" : machine.chip
        let figure = factor.map { String(format: "%.2f", $0) } ?? "no figure"
        var components = URLComponents(string: "https://github.com/qunqin24/Pulse/issues/new")!
        components.queryItems = [
            URLQueryItem(name: "template", value: "5-power.yml"),
            URLQueryItem(name: "title", value: "[Power] \(chip): \(figure) (workload \(workload))"),
            URLQueryItem(name: "result", value: text),
        ]
        // GitHub reads a bare plus as a space.
        components.percentEncodedQuery = components.percentEncodedQuery?.replacingOccurrences(of: "+", with: "%2B")
        return components.url!
    }
}
