// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import SwiftUI

/// How often Pulse asks, and through what.
struct NetworkPane: View {
    let store: UsageStore
    let settings: AppSettings

    /// The mode, type, host and port being edited. They commit together only
    /// once the draft is complete and valid; an incomplete draft leaves the
    /// policy already in use alone.
    @State private var proxy = NetworkProxyDraft(.default)
    private enum ProxyField: Hashable { case host, port }
    /// macOS's proxy switch, read again every few seconds while the pane is
    /// open: it changes in another app, which tells Pulse nothing.
    @State private var systemProxyOn = SystemProxy.isOn
    @FocusState private var proxyField: ProxyField?

    var body: some View {
        VStack(alignment: .leading, spacing: 22) {
            SettingsGroup(String.localized("Refresh")) {
                SettingsRow(
                    String.localized("Check every"),
                    subtitle: refreshSubtitle,
                    symbol: .rotateCw
                ) {
                    Picker("", selection: Binding(
                        get: { settings.refreshInterval },
                        set: { settings.refreshInterval = $0 }
                    )) {
                        ForEach(RefreshInterval.allCases) { interval in
                            Text(interval.title).tag(interval)
                        }
                    }
                    .labelsHidden()
                    .frame(maxWidth: SettingsLayout.controlWidth, alignment: .trailing)
                }
            }

            SettingsGroup(String.localized("Network")) {
                SettingsRow(
                    String.localized("Proxy"),
                    subtitle: proxySubtitle,
                    symbol: .network
                ) {
                    Picker("", selection: Binding(
                        get: { proxy.mode },
                        set: { mode in
                            if let updated = proxy.selectMode(mode, over: settings.networkProxy) {
                                settings.networkProxy = updated
                            }
                        }
                    )) {
                        ForEach(NetworkProxyMode.allCases) { mode in
                            Text(mode.title).tag(mode)
                        }
                    }
                    .labelsHidden()
                    .frame(maxWidth: SettingsLayout.controlWidth, alignment: .trailing)
                }

                if proxy.mode == .manual {
                    SettingsRowDivider()

                    SettingsRow(String.localized("Type"), symbol: .tag) {
                        Picker("", selection: Binding(
                            get: { proxy.kind },
                            set: { kind in
                                if let updated = proxy.selectKind(kind, over: settings.networkProxy) {
                                    settings.networkProxy = updated
                                }
                            }
                        )) {
                            ForEach(NetworkProxyKind.allCases) { kind in
                                Text(kind.title).tag(kind)
                            }
                        }
                        .labelsHidden()
                        .pickerStyle(.menu)
                        .frame(width: SettingsLayout.controlWidth, alignment: .trailing)
                    }

                    SettingsRowDivider()

                    SettingsRow(
                        String.localized("Host"),
                        subtitle: proxy.hostInvalid
                            ? String.localized("Enter a host.")
                            : String.localized("The proxy server's name or address."),
                        symbol: .serverRack
                    ) {
                        TextField("", text: $proxy.host, prompt: Text(verbatim: "127.0.0.1"))
                            .textFieldStyle(.roundedBorder)
                            .frame(width: SettingsLayout.controlWidth)
                            .focused($proxyField, equals: .host)
                            .onSubmit { commitManualProxy() }
                    }

                    SettingsRowDivider()

                    SettingsRow(
                        String.localized("Port"),
                        subtitle: proxy.portInvalid
                            ? String.localized("Enter a whole number from 1 to 65535.")
                            : String.localized("A number from 1 to 65535."),
                        symbol: .hash
                    ) {
                        TextField("", text: $proxy.port, prompt: Text(verbatim: "7897"))
                            .textFieldStyle(.roundedBorder)
                            .frame(width: SettingsLayout.controlWidth)
                            .focused($proxyField, equals: .port)
                            .onSubmit { commitManualProxy() }
                    }
                }
            }
        }
        .onPageShown {
            proxy = NetworkProxyDraft(settings.networkProxy)
        }
        .onPageLeft {
            commitManualProxy()
        }
        .pageTask {
            while !Task.isCancelled {
                let on = SystemProxy.isOn
                if systemProxyOn != on { systemProxyOn = on }
                try? await Task.sleep(for: .seconds(3))
            }
        }
        .onChange(of: proxyField) { previous, current in
            // Moving from the new host to the port still being edited must
            // not send requests through the new host and the old port.
            guard previous != nil, current == nil else { return }
            commitManualProxy()
        }
    }

    /// What the chosen mode does — or, for "System Proxy Only" with nothing
    /// switched on in macOS, that Pulse is not connecting at all, which is
    /// otherwise only visible as every ring going stale.
    private var proxySubtitle: String {
        let mode = settings.networkProxy.mode
        if mode == .systemRequired, !systemProxyOn {
            return .localized("macOS has no proxy switched on, so Pulse isn't connecting.")
        }
        return mode.explanation
    }

    /// The whole manual draft becomes one setting only after both fields are
    /// valid. The text remains as typed on refusal so the row can explain what
    /// to fix, and the policy already in use stays unchanged.
    private func commitManualProxy() {
        if let updated = proxy.commitManual(over: settings.networkProxy) {
            settings.networkProxy = updated
        }
    }

    /// On automatic the cadence is decided at each tick, so the setting says
    /// what it has settled on — otherwise the choice is a black box that seems
    /// to do nothing.
    private var refreshSubtitle: String {
        guard settings.refreshInterval == .automatic else {
            return .localized("How often to fetch new figures.")
        }

        let minutes = Int((store.currentInterval / 60).rounded())
        return .localized("2 to 30 minutes as needed. Now: \("\(minutes)") minutes.")
    }
}
