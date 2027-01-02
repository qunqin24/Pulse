// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import SwiftUI

/// Figures about this Mac on the floating panel, each off until switched on.
struct UtilitiesPane: View {
    let settings: AppSettings

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            SettingsGroup {
                let tools = SystemTool.allCases.filter(\.isAvailable)
                ForEach(tools) { tool in
                    if tool != tools.first { SettingsRowDivider() }
                    SettingsRow(tool.title, subtitle: Self.subtitle(tool), symbol: Self.symbol(tool)) {
                        Toggle("", isOn: Binding(
                            get: { settings.systemTools.contains(tool) },
                            set: { shows in
                                if shows { settings.systemTools.insert(tool) } else { settings.systemTools.remove(tool) }
                            }
                        ))
                        .labelsHidden()
                        .toggleStyle(.switch)
                        .disabled(!settings.isPanelVisible)
                    }
                }
            }

            Text(localized: "Shown at the end of the floating panel; point at one for details.")
                .font(.system(size: 11))
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.leading, 4)

            SettingsGroup {
                SettingsRow(String.localized("Update every"), subtitle: .localized("A shorter time follows changes sooner and uses a little more power."),
                            symbol: .rotateCw) {
                    Picker("", selection: Binding(
                        get: { settings.systemToolInterval },
                        set: { settings.systemToolInterval = $0 }
                    )) {
                        ForEach(SystemToolInterval.allCases) { Text(verbatim: $0.title).tag($0) }
                    }
                    .labelsHidden()
                    .frame(maxWidth: SettingsLayout.controlWidth, alignment: .trailing)
                    .disabled(!settings.isPanelVisible || settings.shownTools.isEmpty)
                }
                SettingsRowDivider()
                SettingsRow(String.localized("Faster while pointing"),
                            subtitle: .localized("Sample every second while a utility card is open, keeping the slower interval at rest."),
                            symbol: .gauge) {
                    Toggle("", isOn: Binding(
                        get: { settings.systemToolFastOnHover },
                        set: { settings.systemToolFastOnHover = $0 }
                    ))
                    .labelsHidden()
                    .toggleStyle(.switch)
                    .disabled(!settings.isPanelVisible || settings.shownTools.isEmpty || settings.systemToolInterval == .second)
                }
                SettingsRowDivider()
                SettingsRow(String.localized("Memory formula"),
                            subtitle: .localized("Activity Monitor excludes cached files; Active memory counts active, wired and compressed pages."),
                            symbol: .layers) {
                    Picker("", selection: Binding(
                        get: { settings.memoryFormula },
                        set: { settings.memoryFormula = $0 }
                    )) {
                        ForEach(MemoryFormula.allCases) { Text(verbatim: $0.title).tag($0) }
                    }
                    .labelsHidden()
                    .frame(maxWidth: SettingsLayout.controlWidth, alignment: .trailing)
                    .disabled(!settings.isPanelVisible || !settings.systemTools.contains(.memory))
                }
                if SystemTool.gpu.isAvailable {
                    SettingsRowDivider()
                    SettingsRow(String.localized("Smooth GPU reading"),
                                subtitle: .localized("Average the last three GPU readings to smooth brief fluctuations."),
                                symbol: .circuitBoard) {
                        Toggle("", isOn: Binding(
                            get: { settings.systemToolSmoothGPU },
                            set: { settings.systemToolSmoothGPU = $0 }
                        ))
                        .labelsHidden()
                        .toggleStyle(.switch)
                        .disabled(!settings.isPanelVisible || !settings.systemTools.contains(.gpu))
                    }
                }
            }
            .padding(.top, 14)

            let availableDetails = SystemToolDetail.allCases.filter(\.isAvailable)
            if !availableDetails.isEmpty {
                SettingsGroup {
                    ForEach(availableDetails) { detail in
                        if detail != availableDetails.first { SettingsRowDivider() }
                        SettingsRow(detail.title, subtitle: Self.detailSubtitle(detail), symbol: Self.detailSymbol(detail)) {
                            Toggle("", isOn: Binding(
                                get: { settings.systemToolDetails.contains(detail) },
                                set: { shows in
                                    if shows { settings.systemToolDetails.insert(detail) } else { settings.systemToolDetails.remove(detail) }
                                }
                            ))
                            .labelsHidden()
                            .toggleStyle(.switch)
                            .disabled(!settings.isPanelVisible || !Self.isDetailRelevant(detail, in: settings))
                        }
                    }
                }
                .padding(.top, 14)

                Text(localized: "Card details are off by default and appear only when pointing at a utility.")
                    .font(.system(size: 11))
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
                    .padding(.leading, 4)
            }
        }
    }

    private static func isDetailRelevant(_ detail: SystemToolDetail, in settings: AppSettings) -> Bool {
        switch detail {
        case .cpuCores: settings.systemTools.contains(.cpu)
        case .gpuBreakdown: settings.systemTools.contains(.gpu)
        case .memoryBreakdown: settings.systemTools.contains(.memory)
        }
    }

    private static func detailSubtitle(_ detail: SystemToolDetail) -> String {
        switch detail {
        case .cpuCores: .localized("Show per-core load bars and macOS thermal pressure on the CPU card.")
        case .gpuBreakdown: .localized("Show renderer and tiler load on the GPU card.")
        case .memoryBreakdown: .localized("Show app, wired, compressed, cached files and swap on the Memory card.")
        }
    }

    private static func detailSymbol(_ detail: SystemToolDetail) -> PulseSymbol {
        switch detail {
        case .cpuCores: .cpu
        case .gpuBreakdown: .circuitBoard
        case .memoryBreakdown: .memoryStick
        }
    }

    private static func subtitle(_ tool: SystemTool) -> String {
        switch tool {
        case .battery: .localized("The charge that is left, with that of connected Bluetooth devices on its card. Turns red at 20% while on battery.")
        case .cpu: .localized("How much of the processor is in use. Turns red at 90%.")
        case .gpu: .localized("How much of the graphics processor is in use. Turns red at 90%.")
        case .memory: .localized("How much memory is in use. macOS normally uses most of it, so the colour follows memory pressure instead.")
        case .network: .localized("The current download and upload speed over Wi-Fi and cable, the local network included.")
        }
    }

    private static func symbol(_ tool: SystemTool) -> PulseSymbol {
        switch tool {
        case .battery: .battery
        case .cpu: .cpu
        case .gpu: .circuitBoard
        case .memory: .memoryStick
        case .network: .arrowUpDown
        }
    }
}

#Preview {
    UtilitiesPane(settings: AppSettings()).padding().frame(width: 560)
}
