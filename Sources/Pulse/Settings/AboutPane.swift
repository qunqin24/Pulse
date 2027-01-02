// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import AppKit
import SwiftUI

struct AboutPane: View {
    let update: AppUpdate
    let powerTest: PowerTestModel

    var body: some View {
        VStack(alignment: .leading, spacing: 22) {
            SettingsGroup {
                SettingsRow(String.localized("Version"), subtitle: updateSubtitle, symbol: .info) {
                    if update.canCheck {
                        // Sparkle puts up its own window with whatever it
                        // finds, so this is the same button either way — there
                        // is nothing for Pulse to draw on top of it.
                        Button(
                            update.newer.map { String.localized("Update to \($0.version)") }
                                ?? String.localized("Check now")
                        ) {
                            update.check()
                        }
                        .disabled(update.isChecking)
                    } else {
                        Text(Self.version)
                            .font(.system(size: 13))
                            .foregroundStyle(.secondary)
                    }
                }

                if update.canCheck {
                    SettingsRowDivider()

                    SettingsRow(
                        String.localized("Check automatically"),
                        symbol: .sync
                    ) {
                        Toggle("", isOn: Binding(
                            get: { update.checksAutomatically },
                            set: { update.checksAutomatically = $0 }
                        ))
                        .labelsHidden()
                        .toggleStyle(.switch)
                    }

                    if update.checksAutomatically {
                        SettingsRowDivider()

                        SettingsRow(String.localized("Check for updates every"), symbol: .rotateCw) {
                            Picker("", selection: Binding(
                                get: { update.checkInterval },
                                set: { update.checkInterval = $0 }
                            )) {
                                ForEach(AppUpdate.CheckInterval.allCases) { interval in
                                    Text(interval.title).tag(interval)
                                }
                            }
                            .labelsHidden()
                            .frame(maxWidth: SettingsLayout.controlWidth, alignment: .trailing)
                        }

                        SettingsRowDivider()

                        SettingsRow(
                            String.localized("Install automatically"),
                            subtitle: String.localized("Pulse restarts to finish, once its windows are closed. macOS may then ask for keychain access again."),
                            symbol: .download
                        ) {
                            Toggle("", isOn: Binding(
                                get: { update.installsAutomatically },
                                set: { update.installsAutomatically = $0 }
                            ))
                            .labelsHidden()
                            .toggleStyle(.switch)
                        }
                    }
                }

                SettingsRowDivider()

                SettingsRow(
                    String.localized("Usage data"),
                    subtitle: String.localized("Read from each provider's own account. Pulse shows the figures they report; where it has to infer one, the figure itself says so."),
                    symbol: .gauge
                ) {
                    EmptyView()
                }

                SettingsRowDivider()

                // The address itself as the subtitle, not a sentence about it:
                // somebody reading this pane wants to know where the source is,
                // and half of them will want to type it rather than click.
                SettingsRow(
                    String.localized("Source code"),
                    subtitle: "github.com/qunqin24/Pulse",
                    icon: "github"
                ) {
                    Button(String.localized("Open")) {
                        NSWorkspace.shared.open(StarRequest.repository)
                    }
                }

                SettingsRowDivider()

                // Always here, whether or not the one-time banner was shown
                // (`StarRequest`).
                SettingsRow(
                    String.localized("Star on GitHub"),
                    subtitle: String.localized("Stars help other people find Pulse."),
                    symbol: .star
                ) {
                    Button(String.localized("Open")) {
                        NSWorkspace.shared.open(StarRequest.repository)
                    }
                }

                SettingsRowDivider()

                // The address as the subtitle, like the source code's: it is
                // where the button goes, and some will rather type it.
                SettingsRow(
                    String.localized("Support Pulse on Afdian"),
                    subtitle: "afdian.com/a/qunqin",
                    symbol: .heart
                ) {
                    Button(String.localized("Open")) {
                        NSWorkspace.shared.open(Self.afdian)
                    }
                }

                SettingsRowDivider()

                PowerTestRows(model: powerTest)
            }

            SettingsGroup(String.localized("Credits")) {
                SettingsRow(
                    "Vinz (@hivinz_)",
                    subtitle: String.localized("Panel design inspired by Vinz's work shared on X."),
                    symbol: .paintbrush
                ) {
                    Button(String.localized("Open")) {
                        NSWorkspace.shared.open(
                            URL(string: "https://x.com/hivinz_/status/2092996055248126353")!
                        )
                    }
                }

                SettingsRowDivider()

                SettingsRow(
                    "Kubai Icons",
                    subtitle: String.localized("Line icons and hover animations by Kubai, available under the MIT License."),
                    symbol: .penTool
                ) {
                    Button(String.localized("Open")) {
                        let chinese = LocalizationSource.locale.language.languageCode == .chinese
                        NSWorkspace.shared.open(URL(string: chinese ? "https://icons.kubai.design/zh/" : "https://icons.kubai.design/")!)
                    }
                }

                SettingsRowDivider()

                SettingsRow(
                    "Lobe Icons",
                    subtitle: String.localized("Provider marks from github.com/lobehub/lobe-icons."),
                    symbol: .layoutDashboard
                ) {
                    EmptyView()
                }

                SettingsRowDivider()

                // The original's own renderer runs here, and said so: the
                // figures and their motion are Dominik Scholz's design, not
                // Pulse's.
                SettingsRow(
                    "Open Bot Avatar",
                    subtitle: String.localized("The robot figures in the rings and their motion are Open Bot Avatar by Dominik Scholz, under the MIT License. Its code runs as it is; the fur is drawn by a Metal port of its renderer."),
                    symbol: .bot
                ) {
                    Button(String.localized("Open")) {
                        NSWorkspace.shared.open(URL(string: "https://github.com/DominikScholz/open-bot-avatar")!)
                    }
                }
            }
        }
        // Without this the row says "up to date" on nothing but the last
        // answer, however old. Quiet: the subtitle is where the result goes.
        .onPageShown { update.probe() }
    }

    /// The version, and what is known about a newer one. All four states are
    /// distinguishable on purpose: "no update" and "couldn't ask" look
    /// identical otherwise, and a check that silently failed is worse than one
    /// that says so.
    private var updateSubtitle: String {
        if let ready = update.ready {
            guard update.installsWhenIdle else {
                return .localized("\(ready.version) is downloaded and will be installed when Pulse quits, or now with the button.")
            }
            return .localized("\(ready.version) is downloaded and will be installed once Pulse's windows are closed.")
        }
        if let newer = update.newer {
            return .localized("\(Self.version) installed · \(newer.version) available")
        }
        if update.isChecking { return .localized("Checking…") }
        if update.didFail { return .localized("Couldn't reach the update feed.") }
        if !update.canCheck { return .localized("Built from source — no update check.") }
        return .localized("\(Self.version) · up to date")
    }

    /// The author's Afdian page, the same one the README links to.
    static let afdian = URL(string: "https://afdian.com/a/qunqin")!

    private static var version: String {
        Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "0.1 (prototype)"
    }
}
