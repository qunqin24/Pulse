// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// Copilot's desktop SQLite database and its session-state sidecar.
///
/// ```sql
/// sessions(id, title, model, total_input_tokens, total_output_tokens,
///          total_cached_tokens, total_reasoning_tokens, total_nano_aiu,
///          created_at)
/// ```
///
/// **The database row is lifetime, the sidecar is a running total.** A row's
/// token columns are cumulative against its immutable `created_at`; the sidecar
/// (`session-state/<id>/events.jsonl`) writes a `session.shutdown` snapshot of
/// the same rising tracker total each time a run ends. Snapshots are
/// differenced per model, capped by a per-row budget, and whatever they leave
/// unexplained is emitted once at `created_at`.
///
/// **A missing head is not an increment.** When the log does not open with
/// `session.start`, the earliest snapshot is an unknown baseline: it only
/// differences the later ones, and its tokens fall to the remainder.
///
/// **cache_write lives only in the sidecar.** The database has no such column,
/// so that bucket is never part of the budget or the remainder.
///
/// **Reasoning is not added to output.** Both stores report `outputTokens` and
/// `reasoningTokens` side by side; the Copilot SDK schema for the shutdown
/// metric does not say whether reasoning is inside output. Output is kept
/// whole, reasoning goes in no bucket (nor `unclassifiedTokens`, which would
/// add it to the total just the same), and a run or row that stated reasoning
/// is marked `isPartial`.
///
/// Every record is aggregate: a shutdown snapshot is session-level timing.
enum CopilotDesktopReader {
    static func records(database: URL) -> [AgentUsageRecord] {
        let sidecar = database.deletingLastPathComponent()
            .appending(path: "session-state", directoryHint: .isDirectory)

        return AgentSQLite.read(at: database) { connection -> [AgentUsageRecord] in
            guard !DatabaseReaderSupport.columns(connection, of: "sessions").isEmpty else { return [] }

            var output: [AgentUsageRecord] = []
            AgentSQLite.each(connection, sql: select(connection)) { statement in
                guard let row = self.row(statement) else { return }
                output.append(contentsOf: read(row, sidecarRoot: sidecar))
            }
            return output
        } ?? []
    }

    private struct Row {
        let id: String
        let title: String?
        let model: String?
        let input: Int
        let output: Int
        let cached: Int
        let reasoning: Int
        let createdAt: Date?
    }

    private struct Counts {
        var input = 0
        var output = 0
        var cacheRead = 0
        var cacheWrite = 0
        var reasoning = 0

        var counted: Int { input + output + cacheRead + cacheWrite }
        var omittedReasoning: Bool { reasoning > 0 }

        mutating func add(_ other: Counts) {
            input += other.input
            output += other.output
            cacheRead += other.cacheRead
            cacheWrite += other.cacheWrite
            reasoning += other.reasoning
        }
    }

    private static func read(_ row: Row, sidecarRoot: URL) -> [AgentUsageRecord] {
        let events = AgentLogIO.jsonLines(at: sidecarRoot.appending(path: row.id).appending(path: "events.jsonl"))

        var running: [String: Counts] = [:]
        var applied = Counts()
        var trackedModel = row.model
        var workspace: String?
        var openedWithStart = false
        var sawFirst = false
        var records: [AgentUsageRecord] = []

        for (index, event) in events.enumerated() {
            let type = AgentLogIO.text(event["type"])
            if !sawFirst {
                sawFirst = true
                openedWithStart = (type == "session.start")
            }

            switch type ?? "" {
            case "session.start":
                if let cwd = self.workspace(event) { workspace = cwd }

            case "session.model_change":
                if let next = AgentLogIO.text((event["data"] as? [String: Any])?["newModel"]),
                   next != "auto" {
                    trackedModel = next
                }

            case "session.shutdown":
                // An untimed snapshot falls to the `created_at` remainder.
                guard let timestamp = eventTimestamp(event) else { continue }
                let data = event["data"] as? [String: Any]
                let metrics = data?["modelMetrics"] as? [String: Any] ?? [:]
                let identity = eventIdentity(event, index: index)

                for (tracker, entry) in metrics.sorted(by: { $0.key < $1.key }) {
                    guard let current = usage(entry) else { continue }
                    let model = resolvedModel(
                        tracker: tracker, data: data, tracked: trackedModel, row: row.model
                    )
                    let previous = running[model]
                    let delta = subtract(current, previous)
                    running[model] = current

                    if previous == nil, !openedWithStart { continue }

                    let budgeted = budget(delta, applied: applied, row: row)
                    applied.add(budgeted)
                    guard budgeted.counted > 0 else { continue }

                    guard
                        let record = StructuredLogSupport.record(
                            timestamp: timestamp,
                            model: model,
                            tally: tally(budgeted),
                            isAggregate: true,
                            // Reads the run's delta, not the budgeted copy: an
                            // older row with no reasoning column must not hide
                            // the reasoning the sidecar wrote.
                            isPartial: delta.omittedReasoning,
                            sessionID: row.id,
                            title: row.title,
                            project: workspace,
                            deduplicationID: "copilot-desktop:\(row.id):shutdown:\(identity):\(model)"
                        )
                    else { continue }
                    records.append(record)
                }

            default:
                break
            }
        }

        // A run that died before shutdown, a session the CLI wrote, or a
        // missing head.
        let remainder = residual(applied, row: row)
        if remainder.counted > 0, let createdAt = row.createdAt {
            if let record = StructuredLogSupport.record(
                timestamp: createdAt,
                model: row.model ?? trackedModel ?? "auto",
                tally: tally(remainder),
                isAggregate: true,
                isPartial: remainder.omittedReasoning,
                sessionID: row.id,
                title: row.title,
                project: workspace,
                deduplicationID: "copilot-desktop:\(row.id):row"
            ) {
                records.append(record)
            }
        }

        return records
    }

    /// **Input is gross until here.** The row's `total_input_tokens` and the
    /// sidecar's `inputTokens` both include the cached prefix, like the Copilot
    /// API's `prompt_tokens` (ccusage and tokscale read it so). The budget
    /// compares gross with gross; only the record takes the cache out. A
    /// remainder has no write figure, so what was written stays in its input.
    private static func tally(_ counts: Counts) -> TokenTally {
        TokenTally(
            input: max(counts.input - counts.cacheRead - counts.cacheWrite, 0),
            cacheWrite: counts.cacheWrite,
            cacheRead: counts.cacheRead,
            output: StructuredLogSupport.output(
                reported: counts.output,
                reasoning: counts.reasoning,
                relationship: .unknown
            )
        )
    }

    /// Caps a sidecar increment at what is left of the row's lifetime total.
    private static func budget(_ delta: Counts, applied: Counts, row: Row) -> Counts {
        Counts(
            input: min(delta.input, max(row.input - applied.input, 0)),
            output: min(delta.output, max(row.output - applied.output, 0)),
            cacheRead: min(delta.cacheRead, max(row.cached - applied.cacheRead, 0)),
            cacheWrite: delta.cacheWrite,
            reasoning: min(delta.reasoning, max(row.reasoning - applied.reasoning, 0))
        )
    }

    private static func residual(_ applied: Counts, row: Row) -> Counts {
        Counts(
            input: max(row.input - applied.input, 0),
            output: max(row.output - applied.output, 0),
            cacheRead: max(row.cached - applied.cacheRead, 0),
            cacheWrite: 0,
            reasoning: max(row.reasoning - applied.reasoning, 0)
        )
    }

    private static func subtract(_ current: Counts, _ previous: Counts?) -> Counts {
        guard let previous else { return current }
        return Counts(
            input: max(current.input - previous.input, 0),
            output: max(current.output - previous.output, 0),
            cacheRead: max(current.cacheRead - previous.cacheRead, 0),
            cacheWrite: max(current.cacheWrite - previous.cacheWrite, 0),
            reasoning: max(current.reasoning - previous.reasoning, 0)
        )
    }

    private static func workspace(_ event: [String: Any]) -> String? {
        let data = event["data"] as? [String: Any]
        let context = data?["context"] as? [String: Any]
        return AgentLogIO.text(context?["cwd"])
    }

    private static func usage(_ entry: Any) -> Counts? {
        guard
            let entry = entry as? [String: Any],
            let usage = entry["usage"] as? [String: Any]
        else { return nil }
        return Counts(
            input: DatabaseReaderSupport.clampedCount(usage["inputTokens"]),
            output: DatabaseReaderSupport.clampedCount(usage["outputTokens"]),
            cacheRead: DatabaseReaderSupport.clampedCount(usage["cacheReadTokens"]),
            cacheWrite: DatabaseReaderSupport.clampedCount(usage["cacheWriteTokens"]),
            reasoning: DatabaseReaderSupport.clampedCount(usage["reasoningTokens"])
        )
    }

    /// A tracker key of `""` or `"auto"` defers to the run's current model,
    /// then to the last change, then to the row.
    private static func resolvedModel(
        tracker: String,
        data: [String: Any]?,
        tracked: String?,
        row: String?
    ) -> String {
        if !tracker.isEmpty, tracker != "auto" { return tracker }
        if let current = AgentLogIO.text(data?["currentModel"]) { return current }
        if let tracked { return tracked }
        if let row { return row }
        return "auto"
    }

    private static func eventTimestamp(_ event: [String: Any]) -> Date? {
        if let date = DatabaseReaderSupport.flexible(event["timestamp"]) { return date }
        if let data = event["data"] as? [String: Any],
           let date = DatabaseReaderSupport.flexible(data["timestamp"]) {
            return date
        }
        return nil
    }

    /// Keeps two runs' snapshots apart: the envelope id, else a stable hash of
    /// the event JSON, else its position.
    private static func eventIdentity(_ event: [String: Any], index: Int) -> String {
        if let id = AgentLogIO.text(event["id"]) { return id }
        if
            let data = try? JSONSerialization.data(withJSONObject: event, options: [.sortedKeys]),
            let text = String(data: data, encoding: .utf8)
        {
            return CopilotLogReader.stableHash(text)
        }
        return "idx-\(index)"
    }

    private static func row(_ statement: OpaquePointer) -> Row? {
        guard let id = AgentSQLite.text(statement, column: 0) else { return nil }
        let input = DatabaseReaderSupport.intColumn(statement, 3) ?? 0
        let output = DatabaseReaderSupport.intColumn(statement, 4) ?? 0
        let cached = DatabaseReaderSupport.intColumn(statement, 5) ?? 0
        let reasoning = DatabaseReaderSupport.intColumn(statement, 6) ?? 0

        guard input > 0 || output > 0 || cached > 0 || reasoning > 0 else { return nil }

        return Row(
            id: id,
            title: AgentSQLite.text(statement, column: 1),
            model: AgentLogIO.text(AgentSQLite.text(statement, column: 2)),
            input: input,
            output: output,
            cached: cached,
            reasoning: reasoning,
            createdAt: DatabaseReaderSupport.flexible(AgentSQLite.text(statement, column: 7))
        )
    }

    /// Substitutes `NULL` for a column an older schema lacks.
    private static func select(_ database: OpaquePointer) -> String {
        let present = DatabaseReaderSupport.columns(database, of: "sessions")
        let columns = [
            "id", "title", "model", "total_input_tokens", "total_output_tokens",
            "total_cached_tokens", "total_reasoning_tokens", "created_at",
        ]
        let list = columns.map { present.contains($0) ? $0 : "NULL" }.joined(separator: ", ")
        return "SELECT \(list) FROM sessions"
    }
}
