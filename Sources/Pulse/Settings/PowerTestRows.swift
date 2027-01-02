// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import AppKit
import SwiftUI

/// The power test on About, the last rows of its first group: one button, then
/// the result, to copy or to send.
struct PowerTestRows: View {
    let model: PowerTestModel
    @State private var copied = false

    var body: some View {
        VStack(spacing: 0) {
            SettingsRow(String.localized("Power test"), subtitle: Self.subtitle(model.state), symbol: .cpu) {
                if model.isRunning {
                    HStack(spacing: 8) {
                        ProgressView().controlSize(.small)
                        Button(String.localized("Cancel")) { model.cancel() }
                    }
                } else {
                    Button(String.localized("Run test")) {
                        copied = false
                        model.start()
                    }
                }
            }

            if case .done(let report) = model.state {
                SettingsRowDivider()

                SettingsRow(Self.headline(report), subtitle: Self.note(report), controlBelow: true) {
                    HStack(spacing: 8) {
                        Button(copied ? String.localized("Copied") : String.localized("Copy result")) {
                            NSPasteboard.general.clearContents()
                            NSPasteboard.general.setString(report.text, forType: .string)
                            copied = true
                        }
                        if report.usable {
                            Button(String.localized("Report on GitHub")) {
                                NSWorkspace.shared.open(report.issueURL)
                            }
                        }
                    }
                }
                .padding(.leading, 36)
            }
        }
        .onPageLeft { copied = false }
    }

    static func subtitle(_ state: PowerTestModel.State) -> String {
        switch state {
        case .idle, .done: .localized("Takes about 40 seconds. Measures this chip's energy use.")
        case .running: .localized("Testing. Leave the Mac alone until it finishes.")
        case .cancelled: .localized("The test was cancelled.")
        case .failed: .localized("The test could not be completed.")
        }
    }

    static func headline(_ report: PowerTest.Report) -> String {
        guard let factor = report.factor else { return .localized("No figure for this Mac") }
        let figure = factor.formatted(.number.precision(.fractionLength(2)).locale(LocalizationSource.locale))
        return .localized("\(figure) times the energy of an M4")
    }

    /// What is wrong with the figure, or what it is for.
    static func note(_ report: PowerTest.Report) -> String {
        guard !report.problems.isEmpty else {
            return .localized("For the same work. Send it to help Pulse's power figures cover this chip.")
        }
        return report.problems.map(reason).joined(separator: "\n")
    }

    static func reason(_ problem: PowerTest.Problem) -> String {
        switch problem {
        case .intel: .localized("Energy cannot be measured on an Intel Mac.")
        case .rosetta: .localized("Pulse is running under Rosetta. Install the Apple silicon version to test.")
        case .virtualMachine: .localized("Energy cannot be measured in a virtual machine.")
        case .noCounter: .localized("macOS reported no energy figures.")
        case .noEfficiencyRounds: .localized("The test did not get enough time on efficiency cores. Try again.")
        case .noPerformanceRounds: .localized("The test did not get enough time on performance cores. Try again.")
        case .battery: .localized("On battery. Connect the power adapter and test again.")
        case .lowPowerMode: .localized("Low Power Mode is on. Turn it off and test again.")
        case .highPowerMode: .localized("High Power Mode is on. Turn it off and test again.")
        case .busy: .localized("The Mac was busy. Close what is running and test again.")
        case .thermalPressure: .localized("The Mac was too warm. Let it cool and test again.")
        case .unsteady: .localized("The rounds differed too much. Test again.")
        }
    }
}

#Preview {
    SettingsGroup { PowerTestRows(model: PowerTestModel()) }.padding().frame(width: 460)
}
