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
            }
            .padding(.top, 14)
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
