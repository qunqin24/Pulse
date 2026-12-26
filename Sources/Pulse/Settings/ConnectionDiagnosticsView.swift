// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import AppKit
import SwiftUI

struct ConnectionDiagnosticsView: View {
    let account: AccountKey
    let store: UsageStore
    let settings: AppSettings
    let isSigningIn: Bool
    let repairMessage: String?
    let repair: (ConnectionRemedy) -> Void

    @State private var copied = false
    /// Closed until somebody opens it: most visits to an account's settings
    /// are not about a failing read. A step that would fix one stays shown.
    @State private var expanded = false
    @State private var showsRouteChecks = false
    @State private var showsReplies = false
    @State private var copiedReplies = false

    /// `expanded` opens it from the start, for the README's picture.
    init(
        account: AccountKey, store: UsageStore, settings: AppSettings, isSigningIn: Bool,
        repairMessage: String?, repair: @escaping (ConnectionRemedy) -> Void, expanded: Bool = false
    ) {
        self.account = account
        self.store = store
        self.settings = settings
        self.isSigningIn = isSigningIn
        self.repairMessage = repairMessage
        self.repair = repair
        _expanded = State(initialValue: expanded)
    }

    private var reading: ProviderUsage { store.usage(for: account) }
    private var diagnostic: ConnectionDiagnostic? { store.diagnostics[account.id] }
    private var reason: ProviderUsage.Unavailability? {
        if case .unavailable(let reason) = diagnostic?.state ?? reading.state { return reason }
        return diagnostic?.attempts.compactMap { attempt in
            if case .unavailable(let reason) = attempt.state { return reason }
            return nil
        }.first
    }

    var body: some View {
        SettingsGroup(String.localized("Connection diagnostics")) {
            // **The row is a button, as Card contents' is.** It used to open
            // from a tap gesture, which no key reaches: with Retry the row's
            // only button, the replies, Copy diagnostics and Setup help were
            // out of reach of the keyboard and VoiceOver. Retry stays a
            // button of its own, laid over the row rather than inside its
            // label, so it is a separate stop that never toggles; the row
            // keeps an invisible copy of it, so the chevron sits where it did.
            Button {
                withAnimation(.easeInOut(duration: 0.2)) { expanded.toggle() }
            } label: {
                SettingsRow(
                    String.localized("Latest check"),
                    subtitle: diagnostic.map { ConnectionDiagnostic.message($0.state) }
                        ?? String.localized("No completed check since launch.")
                ) {
                    HStack(spacing: 10) {
                        retry.focusable(false).hidden().accessibilityHidden(true)
                        chevron
                    }
                }
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .accessibilityValue(expanded ? String.localized("Expanded") : String.localized("Collapsed"))
            .overlay(alignment: .trailing) {
                HStack(spacing: 10) {
                    retry
                    chevron.hidden().accessibilityHidden(true)
                }
                .padding(.horizontal, 14)
            }

            if expanded { details }
            nextStep
        }
        .onPageLeft {
            copied = false
            copiedReplies = false
        }
    }

    private var retry: some View {
        Button(String.localized("Retry")) { store.refresh(account) }
            .disabled(store.isRefreshing || !settings.isEnabled(account))
    }

    private var chevron: some View {
        PulseIcon(symbol: .chevronRight, size: 13, color: .secondary.opacity(0.55))
            .rotationEffect(.degrees(expanded ? 90 : 0))
    }

    @ViewBuilder private var details: some View {
        SettingsRowDivider()
        SettingsRow(String.localized("Checked at")) {
            timestamp(diagnostic?.checkedAt)
        }

        SettingsRowDivider()
        SettingsRow(String.localized("Last successful reading")) {
            timestamp(diagnostic?.lastSuccessfulReadingAt ?? reading.observedAt)
        }

        SettingsRowDivider()
        SettingsRow(
            String.localized("Displayed figures"),
            subtitle: reading.isCached
                ? String.localized("Showing a saved reading; its original source is retained.")
                : nil
        ) {
            Text(reading.origin?.title ?? String.localized("Source not recorded"))
                .font(.system(size: 12))
                .foregroundStyle(.secondary)
        }

        if let diagnostic, !diagnostic.attempts.isEmpty {
            SettingsRowDivider()
            DisclosureGroup(isExpanded: $showsRouteChecks) {
                VStack(alignment: .leading, spacing: 10) {
                    ForEach(Array(diagnostic.attempts.enumerated()), id: \.offset) { _, attempt in
                        VStack(alignment: .leading, spacing: 3) {
                            Text(attempt.route.title).font(.system(size: 12, weight: .medium))
                            Text(attempt.message)
                                .font(.system(size: 11)).foregroundStyle(.secondary)
                        }
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.top, 8)
            } label: {
                // On macOS only the chevron toggles a disclosure group;
                // the whole row has to, or clicking the title does nothing.
                Text(localized: "Route checks")
                    .font(.system(size: 13))
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .contentShape(Rectangle())
                    .onTapGesture {
                        withAnimation(.easeInOut(duration: 0.2)) { showsRouteChecks.toggle() }
                    }
            }
            .padding(14)
        }

        if let diagnostic, !diagnostic.responses.isEmpty {
            SettingsRowDivider()
            DisclosureGroup(isExpanded: $showsReplies) {
                VStack(alignment: .leading, spacing: 12) {
                    Text(localized: "Credentials are hidden. A reply can show an email or balance, so it stays out of shared diagnostics.")
                        .font(.system(size: 11))
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                    ForEach(Array(diagnostic.responses.enumerated()), id: \.offset) { _, entry in
                        ServerReplyView(entry: entry)
                    }
                    Button(copiedReplies ? String.localized("Copied") : String.localized("Copy replies")) {
                        NSPasteboard.general.clearContents()
                        copiedReplies = NSPasteboard.general.setString(Self.repliesText(diagnostic.responses), forType: .string)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.top, 8)
            } label: {
                Text(localized: "Server replies")
                    .font(.system(size: 13))
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .contentShape(Rectangle())
                    .onTapGesture {
                        withAnimation(.easeInOut(duration: 0.2)) { showsReplies.toggle() }
                    }
            }
            .padding(14)
            .onChange(of: diagnostic.checkedAt) { copiedReplies = false }
        }

        SettingsRowDivider()
        SettingsRow(
            String.localized("Share diagnostics"),
            subtitle: String.localized("Only source, status and timestamps; no account details or secrets.")
        ) {
            Button(copied ? String.localized("Copied") : String.localized("Copy diagnostics"), action: copyReport)
        }

        SettingsRowDivider()
        SettingsRow(String.localized("Setup help")) {
            Link(destination: ConnectionRemedy.helpURL(for: account.provider)) {
                Text(localized: "Open")
            }
        }
    }

    /// What would fix a failing read, shown open or closed.
    @ViewBuilder private var nextStep: some View {
        if let reason, let remedy = ConnectionRemedy.forReason(reason, account: account), remedy != .retry {
            SettingsRowDivider()
            SettingsRow(String.localized("Next step"), subtitle: repairMessage ?? reason.message) {
                Button(remedy.title) { repair(remedy) }
                    .disabled(isSigningIn)
            }
        } else if let repairMessage {
            SettingsRowDivider()
            SettingsRow(repairMessage) { EmptyView() }
        }
    }

    private func timestamp(_ date: Date?) -> some View {
        Text(date.map {
            $0.formatted(.dateTime.year().month().day().hour().minute().second().locale(LocalizationSource.locale))
        } ?? String.localized("Not recorded"))
        .font(.system(size: 12))
        .foregroundStyle(.secondary)
        .textSelection(.enabled)
    }

    /// The replies as plain text, for pasting into an issue by someone who
    /// has read them first.
    static func repliesText(_ entries: [ResponseLog.Entry]) -> String {
        let stamp = ISO8601DateFormatter()
        return entries.map { entry in
            let status = entry.status.map { "HTTP \($0)" } ?? "no reply"
            let type = entry.contentType.map { " · \($0)" } ?? ""
            return "\(stamp.string(from: entry.at)) \(entry.method) \(entry.address)\n\(status)\(type)\n\(entry.body)"
        }.joined(separator: "\n\n")
    }

    private func copyReport() {
        let report = ConnectionDiagnostic.report(
            account: account, preference: settings.source(for: account), displayed: reading,
            diagnostic: diagnostic,
            version: Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "development",
            now: Date()
        )
        NSPasteboard.general.clearContents()
        copied = NSPasteboard.general.setString(report, forType: .string)
    }
}

/// One request and what came back: the status, the address, and the body as
/// the server sent it (redacted, `ResponseLog`), selectable.
private struct ServerReplyView: View {
    let entry: ResponseLog.Entry

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Text(verbatim: entry.status.map { "HTTP \($0)" } ?? String.localized("No reply"))
                    .font(.system(size: 12, weight: .semibold).monospacedDigit())
                    .foregroundStyle(statusColour)
                Text(verbatim: "\(entry.method) \(entry.address)")
                    .font(.system(size: 11, design: .monospaced))
                    .lineLimit(1)
                    .truncationMode(.middle)
                    .textSelection(.enabled)
            }
            Text(verbatim: details)
                .font(.system(size: 11))
                .foregroundStyle(.secondary)
            if !entry.body.isEmpty {
                ScrollView {
                    Text(verbatim: entry.body)
                        .font(.system(size: 11, design: .monospaced))
                        .textSelection(.enabled)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(8)
                }
                .frame(maxHeight: 160)
                .background(RoundedRectangle(cornerRadius: 6, style: .continuous).fill(.quaternary.opacity(0.5)))
            }
        }
    }

    private var statusColour: Color {
        guard let status = entry.status else { return .red }
        return (200..<300).contains(status) ? .green : (300..<400).contains(status) ? .secondary : .orange
    }

    private var details: String {
        let time = entry.at.formatted(.dateTime.hour().minute().second().locale(LocalizationSource.locale))
        let size = Int64(entry.byteCount).formatted(.byteCount(style: .file).locale(LocalizationSource.locale))
        return [time, entry.contentType, entry.status == nil ? nil : size].compactMap { $0 }.joined(separator: " · ")
    }
}
