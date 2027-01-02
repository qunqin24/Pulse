// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import SwiftUI

/// Features still being tuned: off until switched on here, except the Rust
/// core, which is on and can be switched back here.
struct ExperimentalPane: View {
    let settings: AppSettings

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            SettingsGroup {
                SettingsRow(
                    String.localized("Liquid docking"),
                    subtitle: String.localized("Parts from and snaps to edges like a drop, and lags a little while dragged."),
                    symbol: .flask
                ) {
                    Toggle("", isOn: Binding(
                        get: { settings.liquidDocking },
                        set: { settings.liquidDocking = $0 }
                    ))
                    .labelsHidden()
                    .toggleStyle(.switch)
                    .disabled(!settings.isPanelVisible)
                }

                SettingsRowDivider()

                SettingsRow(
                    String.localized("Use the Rust core"),
                    subtitle: String.localized("Reads usage and works out the figures with a new core. If a figure looks wrong, turn this off to go back."),
                    symbol: .cpu
                ) {
                    Toggle("", isOn: Binding(
                        get: { settings.usesRustCore },
                        set: { settings.usesRustCore = $0 }
                    ))
                    .labelsHidden()
                    .toggleStyle(.switch)
                }
            }

            Text(localized: "These features are still being tuned and may change or be removed.")
                .font(.system(size: 11))
                .foregroundStyle(.secondary)
                .padding(.leading, 4)
        }
    }
}
