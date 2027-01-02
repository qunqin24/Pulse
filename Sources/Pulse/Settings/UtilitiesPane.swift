// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import SwiftUI

/// Figures about this Mac on the floating panel, each off until switched on.
///
/// The list of them, and what they all share. A setting of one tool alone is on
/// that tool's page (`UtilityPane`).
struct UtilitiesPane: View {
    let settings: AppSettings
    /// Opens a tool's page.
    var open: (SettingsPane) -> Void = { _ in }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            SettingsGroup {
                let tools = SystemTool.allCases.filter(\.isAvailable)
                ForEach(tools) { tool in
                    if tool != tools.first { SettingsRowDivider() }
                    UtilityRow(tool: tool, settings: settings) { open(.utility(tool)) }
                }
            }

            SettingsFootnote(.localized("Shown at the end of the floating panel; point at one for details."))

            SettingsGroup {
                SettingsRow(String.localized("Update every"), subtitle: .localized("A shorter time follows changes sooner and uses a little more power."),
                            symbol: .rotateCw) {
                    Picker(String.localized("Update every"), selection: Binding(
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
                    Toggle(String.localized("Faster while pointing"), isOn: Binding(
                        get: { settings.systemToolFastOnHover },
                        set: { settings.systemToolFastOnHover = $0 }
                    ))
                    .labelsHidden()
                    .toggleStyle(.switch)
                    .disabled(!settings.isPanelVisible || settings.shownTools.isEmpty || settings.systemToolInterval == .second)
                }
            }
            .padding(.top, 14)
        }
    }
}

/// A tool's switch, on the overview and at the top of its page.
struct SystemToolSwitch: View {
    let tool: SystemTool
    let settings: AppSettings

    var body: some View {
        Toggle(tool.title, isOn: Binding(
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

/// One tool on the overview. Where it has a page, the whole row but the switch
/// is a button that opens it.
private struct UtilityRow: View {
    let tool: SystemTool
    let settings: AppSettings
    let open: () -> Void

    @State private var hovering = false

    var body: some View {
        if tool.hasSettingsPage {
            // The switch lies over the button rather than inside it, as Retry
            // does on Connection diagnostics' row: a control in a button's
            // label is not reliably its own to click.
            Button(action: open) {
                row { trailing(switchShown: false, chevronShown: true) }
                    .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .accessibilityHint(String.localized("Opens the settings for this tool"))
            .background(Color.primary.opacity(hovering ? 0.05 : 0))
            .onHover { hovering = $0 }
            .overlay(alignment: .trailing) {
                trailing(switchShown: true, chevronShown: false)
                    .padding(.horizontal, 14)
            }
        } else {
            // The chevron's room is kept, so that every switch is in one column.
            row { trailing(switchShown: true, chevronShown: false) }
        }
    }

    private func row(@ViewBuilder control: () -> some View) -> some View {
        SettingsRow(tool.title, subtitle: tool.explanation, symbol: tool.symbol, control: control)
    }

    /// The switch and the chevron, either of them only holding its place.
    private func trailing(switchShown: Bool, chevronShown: Bool) -> some View {
        HStack(spacing: 10) {
            SystemToolSwitch(tool: tool, settings: settings)
                .opacity(switchShown ? 1 : 0)
                .allowsHitTesting(switchShown)
                .disabled(!switchShown || !settings.isPanelVisible)
                .accessibilityHidden(!switchShown)
            PulseIcon(symbol: .chevronRight, size: 13, color: .secondary.opacity(0.55))
                .opacity(chevronShown ? 1 : 0)
                .allowsHitTesting(chevronShown)
                .accessibilityHidden(true)
        }
    }
}

#Preview {
    UtilitiesPane(settings: AppSettings()).padding().frame(width: 560)
}
