// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import SwiftUI

struct ProviderSetupView: View {
    let settings: AppSettings
    let providers: [Provider]
    let isInitial: Bool
    let placement: PanelPlacement
    let finish: (Set<Provider>) -> Void
    let dismiss: () -> Void
    @State private var selected: Set<Provider> = []
    /// The first choice has been made, and the window says where to look for it.
    @State private var isPlaced = false

    var body: some View {
        if isPlaced {
            ProviderSetupPlaceView(edge: placement.edge, isDocked: placement.isDocked, dismiss: dismiss).id(settings.language)
        } else {
            chooser
        }
    }

    /// Detected here and readable without anything more to enter.
    private var ready: Set<Provider> {
        Set(providers).intersection(settings.detectedProviders).filter { !$0.needsSetupInSettings }
    }

    private var chooser: some View {
        VStack(alignment: .leading, spacing: 16) {
            VStack(alignment: .leading, spacing: 8) {
                Text(title)
                    .font(.title2.weight(.semibold))
                Text(explanation)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            .padding(.horizontal, 24)
            .padding(.top, 24)

            ScrollView {
                VStack(alignment: .leading, spacing: 0) {
                    // Grouped the way Settings lists them. Each group keeps the
                    // order it was handed: detected first, then by name.
                    ForEach(Provider.Billing.allCases, id: \.self) { billing in
                        let group = providers.filter { $0.billing == billing }
                        if !group.isEmpty {
                            Text(billing.sectionTitle)
                                .font(.headline)
                                .padding(.top, billing == Provider.Billing.allCases.first ? 4 : 20)
                                .padding(.bottom, 4)
                            ForEach(group) { provider in
                                ProviderSetupRow(
                                    provider: provider,
                                    detected: settings.detectedProviders.contains(provider),
                                    isSelected: Binding(
                                        get: { selected.contains(provider) },
                                        set: { enabled in
                                            if enabled { selected.insert(provider) }
                                            else { selected.remove(provider) }
                                        }
                                    )
                                )
                                Divider()
                            }
                        }
                    }
                }
                .padding(.horizontal, 24)
            }

            HStack {
                Button(String.localized("Select services ready to use")) { selected.formUnion(ready) }
                    .disabled(ready.isEmpty)
                Spacer()
                Button(String.localized("Not now"), action: dismiss)
                    .keyboardShortcut(.cancelAction)
                Button(String.localized("Done")) {
                    finish(selected)
                    isPlaced = isInitial && settings.isPanelVisible
                }
                    .keyboardShortcut(.defaultAction)
                    .disabled(isInitial && selected.isEmpty)
            }
            .padding(.horizontal, 24)
            .padding(.bottom, 20)
        }
        .frame(minWidth: 620, minHeight: 480)
        .id(settings.language)
    }

    private var title: String {
        isInitial ? .localized("Choose services to monitor") : .localized("New services detected")
    }

    private var explanation: String {
        isInitial
            ? .localized("Choose at least one service. Pulse reads logins and usage only after you finish; you can change this later in Settings.")
            : .localized("This version supports more services found on your Mac. Choose any to add; your current choices stay.")
    }
}

private struct ProviderSetupRow: View {
    let provider: Provider
    let detected: Bool
    @Binding var isSelected: Bool

    var body: some View {
        Toggle(isOn: $isSelected) {
            HStack(alignment: .top, spacing: 12) {
                LobeIconView(provider: provider, size: 20)
                    .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 5) {
                    HStack {
                        Text(provider.displayName).fontWeight(.medium)
                        if detected {
                            Text(provider.needsSetupInSettings
                                 ? String.localized("Detected on this Mac; needs a key or sign-in in Settings")
                                 : String.localized("Detected on this Mac"))
                                .font(.caption)
                                .foregroundStyle(.secondary)
                        }
                    }
                    Text(provider.monitoringAccessDescription)
                        .font(.callout)
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
        }
        .toggleStyle(.checkbox)
        .padding(.vertical, 14)
    }
}

/// Where the panel went. It is a black sliver at the edge of the screen until it is pointed at, and nothing else says so.
struct ProviderSetupPlaceView: View {
    let edge: PanelEdge
    let isDocked: Bool
    let dismiss: () -> Void

    var body: some View {
        VStack(spacing: 24) {
            Spacer(minLength: 0)
            screen
            VStack(spacing: 10) {
                Text(localized: "The panel is at the edge of your screen")
                    .font(.title2.weight(.semibold))
                Text(localized: "It folds into a black strip when not in use. Point at the strip to unfold it, point at a ring to see its limits, and drag the panel to move it.")
                    .foregroundStyle(.secondary)
                    .multilineTextAlignment(.center)
                    .fixedSize(horizontal: false, vertical: true)
                Text(localized: "Settings are in the menu of the Pulse icon in the menu bar.")
                    .foregroundStyle(.secondary)
                    .multilineTextAlignment(.center)
                    .fixedSize(horizontal: false, vertical: true)
            }
            .frame(maxWidth: 440)
            Spacer(minLength: 0)
            Button(String.localized("Done"), action: dismiss)
                .keyboardShortcut(.defaultAction)
        }
        .padding(24)
        .frame(minWidth: 620, maxWidth: .infinity, minHeight: 480, maxHeight: .infinity)
    }

    /// A small screen with the strip where the panel's is.
    private var screen: some View {
        RoundedRectangle(cornerRadius: 12, style: .continuous)
            .fill(Color.accentColor.opacity(0.18))
            .overlay(alignment: .top) { Rectangle().fill(.primary.opacity(0.12)).frame(height: 10) }
            .overlay(alignment: edge.stackAlignment) {
                Capsule()
                    .fill(.black)
                    .overlay { Capsule().strokeBorder(.white.opacity(0.35), lineWidth: 0.5) }
                    .frame(width: edge.isVertical ? 7 : 66, height: edge.isVertical ? 66 : 7)
                    .padding(isDocked ? 0 : 14)
            }
            .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
            .overlay { RoundedRectangle(cornerRadius: 12, style: .continuous).strokeBorder(.primary.opacity(0.35), lineWidth: 2) }
            .frame(width: 288, height: 180)
            .accessibilityHidden(true)
    }
}

#Preview("Where the panel is") {
    ProviderSetupPlaceView(edge: .right, isDocked: true, dismiss: {})
}

#Preview {
    ProviderSetupView(
        settings: AppSettings(enabledAccounts: []),
        providers: Provider.builtIn, isInitial: true, placement: PanelPlacement(),
        finish: { _ in }, dismiss: {}
    )
}
