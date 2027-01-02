// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import SwiftUI

/// The row of one utility's own setting. It stays on the page, greyed, while
/// the tool is off, so that what there is to set can be seen.
struct SystemToolOptionRow: View {
    let tool: SystemTool
    let option: SystemToolOption
    let settings: AppSettings

    var body: some View {
        switch option {
        case .memoryFormula:
            SettingsRow(option.title,
                        subtitle: .localized("Activity Monitor excludes cached files; Active memory counts active, wired and compressed pages."),
                        symbol: .layers) {
                Picker(option.title, selection: Binding(
                    get: { settings.memoryFormula },
                    set: { settings.memoryFormula = $0 }
                )) {
                    ForEach(MemoryFormula.allCases) { Text(verbatim: $0.title).tag($0) }
                }
                .labelsHidden()
                .frame(maxWidth: SettingsLayout.controlWidth, alignment: .trailing)
                .disabled(isDisabled)
            }
        case .smoothGPU:
            toggle(.localized("Average the last three GPU readings to smooth brief fluctuations."),
                   symbol: .circuitBoard, isOn: Binding(
                    get: { settings.systemToolSmoothGPU },
                    set: { settings.systemToolSmoothGPU = $0 }
                   ))
        case .detail(let detail):
            toggle(Self.subtitle(detail), symbol: tool.symbol, isOn: Binding(
                get: { settings.systemToolDetails.contains(detail) },
                set: { shows in
                    if shows { settings.systemToolDetails.insert(detail) } else { settings.systemToolDetails.remove(detail) }
                }
            ))
        }
    }

    private var isDisabled: Bool { !settings.isPanelVisible || !settings.systemTools.contains(tool) }

    private func toggle(_ subtitle: String, symbol: PulseSymbol, isOn: Binding<Bool>) -> some View {
        SettingsRow(option.title, subtitle: subtitle, symbol: symbol) {
            Toggle(option.title, isOn: isOn)
                .labelsHidden()
                .toggleStyle(.switch)
                .disabled(isDisabled)
        }
    }

    private static func subtitle(_ detail: SystemToolDetail) -> String {
        switch detail {
        case .cpuCores: .localized("Show per-core load bars and macOS thermal pressure on the CPU card.")
        case .gpuBreakdown: .localized("Show renderer and tiler load on the GPU card.")
        case .memoryBreakdown: .localized("Show app, wired, compressed, cached files and swap on the Memory card.")
        }
    }
}
