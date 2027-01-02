// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import SwiftUI

/// One utility's page, opened from its row on Settings → Utilities: its switch,
/// then everything that belongs to that tool alone (`SystemTool.options`).
struct UtilityPane: View {
    let tool: SystemTool
    let settings: AppSettings

    var body: some View {
        SettingsGroup {
            SettingsRow(tool.title, subtitle: tool.explanation, symbol: tool.symbol) {
                SystemToolSwitch(tool: tool, settings: settings)
            }

            ForEach(tool.options, id: \.self) { option in
                SettingsRowDivider()
                SystemToolOptionRow(tool: tool, option: option, settings: settings)
            }
        }
    }
}

#Preview {
    UtilityPane(tool: .memory, settings: AppSettings()).padding().frame(width: 560)
}
