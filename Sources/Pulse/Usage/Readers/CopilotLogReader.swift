// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// Copilot's three independent stores, read as one client id:
///
/// - a file-exported OpenTelemetry JSONL stream under `~/.copilot/otel/`
///   (CLI and monitoring builds, per-span token counts);
/// - the desktop app's SQLite database at `~/.copilot/data.db`, with a
///   `session-state/<id>/events.jsonl` sidecar carrying the cumulative
///   per-model run totals the database does not;
/// - VS Code's chat session logs under
///   `Code/User/workspaceStorage/<hash>/chatSessions/<uuid>.jsonl`.
///
/// **A session logged in more than one place is counted once.** Lanes are
/// collected in a fixed order (OTEL, desktop, VS Code) and each later lane is
/// filtered against the earlier ones: a desktop session already seen in OTEL
/// is dropped whole; a VS Code request is dropped when its dedup key or its
/// `(session, timestamp)` pair is already present.
///
/// Pricing and windowing belong to `AgentUsageLedger.build`; nothing here
/// turns a cost, a duration, a text length or a missing field into tokens.
enum CopilotLogReader {
    static let supportedClients: Set<String> = ["copilot"]

    /// Every root Copilot's records are read from. A root that does not exist
    /// is still named, so the spend cache's fingerprint sees a store that
    /// appears later. `environment` only supplies `%APPDATA%`.
    static func inputs(
        client: String,
        home: URL,
        environment: [String: String] = [:]
    ) -> [URL] {
        guard supportedClients.contains(client) else { return [] }

        var roots: [URL] = [
            home.appending(path: ".copilot/otel", directoryHint: .isDirectory),
            home.appending(path: ".copilot/data.db"),
            home.appending(path: ".copilot/session-state", directoryHint: .isDirectory),
            // VS Code's chatSessions trees: macOS, Linux, and the default
            // Windows layout below the home directory.
            DatabaseReaderSupport.applicationSupport(home: home)
                .appending(path: "Code/User/workspaceStorage", directoryHint: .isDirectory),
            home.appending(path: ".config/Code/User/workspaceStorage", directoryHint: .isDirectory),
            home.appending(path: "AppData/Roaming/Code/User/workspaceStorage", directoryHint: .isDirectory),
        ]

        // `%APPDATA%` covers a relocated Windows profile.
        if let appData = DatabaseReaderSupport.appData(environment: environment) {
            roots.append(
                appData.appending(path: "Code/User/workspaceStorage", directoryHint: .isDirectory)
            )
        }
        return roots
    }

    static func records(client: String, roots: [URL]) -> [AgentUsageRecord] {
        guard supportedClients.contains(client) else { return [] }

        // OTEL is the authority for every session it names.
        var otel = CopilotOTELReader.records(roots: roots.filter(Self.isOTELRoot))

        // Desktop rows are read before filtering: they are a session's lifetime
        // total and say whether OTEL covered all of it.
        let desktopRecords = roots
            .filter(Self.isDesktopDatabase)
            .flatMap { CopilotDesktopReader.records(database: $0) }

        // When the desktop lifetime total exceeds what OTEL recorded, OTEL is a
        // known subset and its records for that session are marked partial.
        // No remainder is subtracted: how the desktop row's input relates to
        // OTEL's cache-inclusive input is not established.
        let desktopTotals = Self.totals(desktopRecords)
        let otelTotals = Self.totals(otel)
        // A dropped desktop record that was itself partial (unplaceable
        // reasoning, in no bucket) passes its doubt to the OTEL records.
        let desktopPartial = Set(
            desktopRecords.compactMap { $0.isPartial ? $0.sessionID : nil }
        )
        let partlyCovered = Set(otelTotals.compactMap { entry -> String? in
            guard let lifetime = desktopTotals[entry.key], lifetime > entry.value else { return nil }
            return entry.key
        }).union(desktopPartial)
        if !partlyCovered.isEmpty {
            otel = otel.map { record in
                guard let session = record.sessionID, partlyCovered.contains(session) else {
                    return record
                }
                var copy = record
                copy.isPartial = true
                return copy
            }
        }

        let otelSessions = Set(otel.compactMap(\.sessionID))
        let desktop = desktopRecords.filter { record in
            guard let session = record.sessionID else { return true }
            return !otelSessions.contains(session)
        }

        let accumulated = otel + desktop
        let identities = Set(accumulated.compactMap(\.deduplicationID))
        var instants: Set<CopilotSessionInstant> = []
        for record in accumulated {
            guard let session = record.sessionID else { continue }
            instants.insert(CopilotSessionInstant(session: session, instant: record.timestamp))
        }

        let vscode = CopilotVSCodeReader.records(roots: roots.filter(Self.isVSCodeRoot))
            .filter { record in
                if let id = record.deduplicationID, identities.contains(id) { return false }
                if let session = record.sessionID,
                   instants.contains(CopilotSessionInstant(session: session, instant: record.timestamp)) {
                    return false
                }
                return true
            }

        return (accumulated + vscode).sorted(by: Self.ordered)
    }

    /// Per-session sum of the four kinds plus unclassified tokens, saturating
    /// at `Int.max` so a hostile count cannot trap.
    private static func totals(_ records: [AgentUsageRecord]) -> [String: Int] {
        var totals: [String: Int] = [:]
        for record in records {
            guard let session = record.sessionID else { continue }
            let tally = record.tally
            totals[session] = Self.summed([
                totals[session, default: 0],
                tally.input, tally.cacheWrite, tally.cacheRead, tally.output,
                record.unclassifiedTokens,
            ])
        }
        return totals
    }

    private static func summed(_ values: [Int]) -> Int {
        var total = 0
        for value in values {
            let (sum, overflow) = total.addingReportingOverflow(max(value, 0))
            total = overflow ? Int.max : sum
        }
        return total
    }

    /// The coarse pair VS Code records are filtered on.
    struct CopilotSessionInstant: Hashable {
        let session: String
        let instant: Date
    }

    private static func ordered(_ lhs: AgentUsageRecord, _ rhs: AgentUsageRecord) -> Bool {
        if lhs.timestamp != rhs.timestamp { return lhs.timestamp < rhs.timestamp }
        return (lhs.deduplicationID ?? "") < (rhs.deduplicationID ?? "")
    }

    private static func isOTELRoot(_ url: URL) -> Bool {
        url.lastPathComponent == "otel"
    }

    private static func isDesktopDatabase(_ url: URL) -> Bool {
        url.lastPathComponent == "data.db"
    }

    private static func isVSCodeRoot(_ url: URL) -> Bool {
        url.lastPathComponent == "workspaceStorage"
            && url.deletingLastPathComponent().lastPathComponent == "User"
    }

    /// Copilot's own name for the agent that ran a span, normalized; records
    /// carry it as the session's name (there is no agent field).
    /// `github.copilot.default` is the plain agent, `github.copilot.<rest>` a
    /// preset, and a `Plugin:team:slug` handle is titlecased with its colons
    /// spaced out.
    static func agentLabel(_ raw: String?) -> String? {
        guard let label = AgentLogIO.text(raw) else { return nil }
        if label == "github.copilot.default" { return "GitHub Copilot" }

        if label.hasPrefix("github.copilot.") {
            let rest = String(label.dropFirst("github.copilot.".count))
            guard !rest.isEmpty else { return "GitHub Copilot" }
            return rest
                .split(separator: ".", omittingEmptySubsequences: true)
                .map(Self.titlecased)
                .joined(separator: "-")
        }

        if label.contains(":") {
            return label
                .split(separator: ":", omittingEmptySubsequences: false)
                .map(Self.titlecased)
                .joined(separator: ": ")
        }
        return label
    }

    private static func titlecased(_ part: Substring) -> String {
        guard let first = part.first else { return "" }
        return String(first).uppercased() + part.dropFirst()
    }

    static func milliseconds(_ date: Date) -> Int {
        let value = date.timeIntervalSince1970 * 1000
        guard value.isFinite, value >= Double(Int.min), value <= Double(Int.max) else { return 0 }
        return Int(value.rounded())
    }

    /// 64-bit FNV-1a, hex. `Hasher` is seeded per process and cannot key a
    /// record across launches. Fallback identity for a sidecar event with no id.
    static func stableHash(_ text: String) -> String {
        var hash: UInt64 = 0xcbf2_9ce4_8422_2325
        for byte in text.utf8 {
            hash ^= UInt64(byte)
            hash = hash &* 0x0000_0100_0000_01b3
        }
        return String(hash, radix: 16)
    }
}
