// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// JetBrains Junie's event stream.
///
/// `~/.junie/sessions/<session-id>/events.jsonl` carries one event per line.
/// A usage event is one whose `event.agentEvent.kind` is
/// `LlmResponseMetadataEvent` and which holds a `modelUsage[]`; every entry in
/// that array is one provider call. `UserPromptEvent` and the lifecycle events
/// (`AgentStateUpdatedEvent`, `AgentCurrentStatusUpdatedEvent`,
/// `AgentPatchCreatedEvent`) carry no usage and are skipped.
///
/// **The timestamp is anchored to the response's start.** `timestampMs` is the
/// response's end, and `usage.time` is its latency, so a row with a positive
/// latency is dated at `timestampMs − time`; the ledger's quarter-hour then
/// belongs to when the call began. A row with no latency keeps the end time.
///
/// **Reasoning is left out** (and marks the record partial). Junie lists it
/// beside output with no total or statement of containment, so adding it, or
/// carrying it unclassified, could count it twice. `cost` is the product's own
/// dollars and is used only in the deduplication identity.
enum JunieUsageReader {
    static let inputAliases = ["inputTokens", "input"]
    static let outputAliases = ["outputTokens", "output"]
    static let cacheReadAliases = ["cacheInputTokens", "cacheReadInputTokens", "cacheRead"]
    static let cacheWriteAliases = ["cacheCreateTokens", "cacheCreationInputTokens", "cacheWrite"]
    static let reasoningAliases = ["reasoningTokens", "reasoningOutputTokens", "thinkingTokens"]

    static func records(roots: [URL]) -> [AgentUsageRecord] {
        var records: [AgentUsageRecord] = []

        for file in AgentLogIO.files(in: roots, names: ["events.jsonl"]) {
            let sessionID = file.deletingLastPathComponent().lastPathComponent

            // A zero `timestampMs` is unset, not 1970; the session id encodes
            // its own start, which is the fallback. The file's date is not used.
            let sessionStart = Self.sessionIDTime(sessionID)

            for row in AgentLogIO.jsonLines(at: file) {
                guard let event = AgentLogIO.object(row["event"]) else { continue }
                guard let agentEvent = AgentLogIO.object(event["agentEvent"]) else { continue }
                guard AgentLogIO.text(agentEvent["kind"]) == "LlmResponseMetadataEvent" else { continue }
                guard let usages = agentEvent["modelUsage"] as? [[String: Any]] else { continue }

                let end = StructuredLogSupport.eventTime(row["timestampMs"], milliseconds: true)
                let agent = AgentLogIO.object(agentEvent["agent"])
                let agentName = AgentLogIO.text(agent?["name"]) ?? AgentLogIO.text(agent?["id"])

                for (index, entry) in usages.enumerated() {
                    guard let model = AgentLogIO.text(entry["model"]) else { continue }

                    let latency = AgentLogIO.count(entry["time"]) ?? 0
                    let timestamp = Self.eventTime(end: end, latency: latency, fallback: sessionStart)
                    guard let timestamp else { continue }

                    let reasoning = StructuredLogSupport.merged([entry], reasoningAliases)
                    let tally = TokenTally(
                        input: StructuredLogSupport.merged([entry], inputAliases),
                        cacheWrite: StructuredLogSupport.merged([entry], cacheWriteAliases),
                        cacheRead: StructuredLogSupport.merged([entry], cacheReadAliases),
                        output: StructuredLogSupport.output(
                            reported: StructuredLogSupport.merged([entry], outputAliases),
                            reasoning: reasoning,
                            relationship: .unknown
                        )
                    )

                    let identity = "\(sessionID):\(timestamp.timeIntervalSince1970):\(model):"
                        + "\(tally.input):\(tally.cacheWrite):\(tally.cacheRead):\(tally.output):"
                        + "\(AgentLogIO.count(entry["cost"]) ?? 0):\(index)"

                    guard
                        let record = StructuredLogSupport.record(
                            timestamp: timestamp,
                            model: model,
                            tally: tally,
                            isPartial: reasoning > 0,
                            sessionID: sessionID,
                            sessionName: agentName,
                            deduplicationID: "junie:\(identity)"
                        )
                    else { continue }
                    records.append(record)
                }
            }
        }

        return records
    }

    /// The call's start when the response end is known, else the session's own
    /// start. The result is always a real, positive time: a latency that would
    /// place the start at or before the epoch is not used.
    static func eventTime(end: Date?, latency: Int, fallback: Date?) -> Date? {
        guard let end else { return fallback }
        guard latency > 0 else { return end }
        let start = end.addingTimeInterval(-Double(latency) / 1000)
        return start.timeIntervalSince1970 > 0 ? start : end
    }

    /// `session-YYMMDD-HHMMSS` in local time → its start, or nil.
    static func sessionIDTime(_ id: String) -> Date? {
        guard let marker = id.range(of: "session-") else { return nil }
        let stamp = String(id[marker.upperBound...].prefix(13))
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.timeZone = SessionLogPaths.replayZone ?? .current
        formatter.dateFormat = "yyMMdd-HHmmss"
        return formatter.date(from: stamp)
    }
}
