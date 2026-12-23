// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation
import SQLite3

/// Devin's CLI, which keeps its conversations in SQLite.
///
/// `message_nodes.chat_message` is the message as JSON, and an assistant's
/// carries its own metrics:
///
/// ```json
/// { "role": "assistant", "metadata": {
///     "generation_model": "…", "created_at": …,
///     "metrics": { "input_tokens": 11486, "output_tokens": 254,
///                  "cache_read_tokens": 6450, "cache_creation_tokens": null } } }
/// ```
///
/// **Not the same store as the quota route.** `DevinUsageService` reads the
/// desktop app's saved plan for the ring; this is the CLI's own transcript
/// database, and the two know nothing about each other.
enum DevinCLIStore {
    static func ledger(at file: URL, prices: [String: ModelPrice]) -> UsageLedger {
        if RustMode.enabled, let ledger = RustLedger.store("devinCLI", roots: [file], prices: prices) { return ledger }
        var handle: OpaquePointer?
        guard sqlite3_open_v2(file.path, &handle, SQLITE_OPEN_READONLY, nil) == SQLITE_OK else {
            sqlite3_close(handle)
            return .empty
        }
        defer { sqlite3_close(handle) }

        var directories: [String: (directory: String?, title: String?)] = [:]
        Self.each(handle, "SELECT id, working_directory, title FROM sessions") { statement in
            guard let id = sqlite3_column_text(statement, 0) else { return }
            directories[String(cString: id)] = (
                sqlite3_column_text(statement, 1).map { String(cString: $0) },
                sqlite3_column_text(statement, 2).map { String(cString: $0) }
            )
        }

        var buckets: [String: [String: TokenTally]] = [:]
        var perSession: [String: (tokens: Int, cost: Double, unpriced: Int, start: Date, end: Date)] = [:]
        var sessionSlots: [String: [String: (tokens: Int, cost: Double, unpriced: Int)]] = [:]
        var lookup = ModelPriceLookup(prices)
        let counted = Self.eachUsage(handle) { session, model, at, tally in
            let total = tally.total
            let key = UsageLedgerReader.slotKey(for: at)
            buckets[key, default: [:]][model] = (buckets[key]?[model] ?? TokenTally()) + tally

            let price = lookup.price(for: model)
            let cost = price.map { tally.cost(at: $0) } ?? 0
            let unpriced = price == nil ? total : 0

            var slot = sessionSlots[session, default: [:]][key] ?? (tokens: 0, cost: 0, unpriced: 0)
            slot.tokens += total
            slot.cost += cost
            slot.unpriced += unpriced
            sessionSlots[session, default: [:]][key] = slot

            if var running = perSession[session] {
                running.tokens += total
                running.cost += cost
                running.unpriced += unpriced
                running.start = min(running.start, at)
                running.end = max(running.end, at)
                perSession[session] = running
            } else {
                perSession[session] = (total, cost, unpriced, at, at)
            }
        }

        guard !buckets.isEmpty else {
            var ledger = UsageLedger.empty
            ledger.hasPartialCounts = counted.isPartial
            return ledger
        }

        var ledger = UsageLedgerReader.price(buckets, with: prices)
        ledger.sessions = perSession.map { id, totals in
            let session = directories[id]
            return UsageLedger.Session(
                id: "\(file.path)#\(id)",
                name: id,
                title: session?.title,
                project: UsageProject(session?.directory),
                start: totals.start,
                end: totals.end,
                tokens: totals.tokens,
                cost: totals.cost,
                unpricedTokens: totals.unpriced,
                slots: UsageLedgerReader.sessionSlots(sessionSlots[id] ?? [:])
            )
        }
        .sorted { $0.end > $1.end }
        ledger.hasPartialCounts = ledger.hasPartialCounts || counted.isPartial

        return ledger
    }

    /// Only sessions this reader can actually count suppress their Desktop
    /// mirror. A metadata row, an empty metrics object or an undated message
    /// is not usage. Share the exact parser so the two routes cannot disagree.
    static func countedSessionIDs(in database: OpaquePointer?) -> Set<String> {
        var ids: Set<String> = []
        _ = eachUsage(database) { session, _, _, _ in ids.insert(session) }
        return ids
    }

    private static func eachUsage(
        _ database: OpaquePointer?,
        _ consume: (String, String, Date, TokenTally) -> Void
    ) -> TokenCountSum {
        // **One message, two nodes.** The CLI keeps a message's node and a
        // sibling under the same parent with the same `message_id` and the
        // same metrics; read node by node, every reply counted twice (5
        // messages, 10 metered rows, on the Mac this was found on). A message
        // is counted once, by its id, or by its request where it has none.
        var seen: Set<String> = []
        var counted = TokenCountSum()
        each(database, "SELECT session_id, chat_message, created_at FROM message_nodes") { statement in
            guard
                let sessionText = sqlite3_column_text(statement, 0),
                let messageText = sqlite3_column_text(statement, 1),
                let root = try? JSONSerialization.jsonObject(with: Data(String(cString: messageText).utf8)) as? [String: Any],
                let metadata = root["metadata"] as? [String: Any],
                let metrics = metadata["metrics"] as? [String: Any]
            else { return }

            guard let input = AgentLogIO.countOrZero(metrics["input_tokens"]),
                  let cacheWrite = AgentLogIO.countOrZero(metrics["cache_creation_tokens"]),
                  let cacheRead = AgentLogIO.countOrZero(metrics["cache_read_tokens"]),
                  let output = AgentLogIO.countOrZero(metrics["output_tokens"])
            else { return }
            let tally = TokenTally(
                input: input,
                cacheWrite: cacheWrite,
                cacheRead: cacheRead,
                output: output
            )
            let seconds = Double(sqlite3_column_int64(statement, 2))
            let at = Date(timeIntervalSince1970: seconds > 10_000_000_000 ? seconds / 1000 : seconds)
            guard at.timeIntervalSince1970 > 0 else { return }
            let message = (root["message_id"] as? String) ?? (metadata["request_id"] as? String)
            if let message, seen.contains(message) { return }
            let total = tally.checkedTotal
            guard total != 0, counted.add(total) else { return }
            if let message { seen.insert(message) }
            consume(String(cString: sessionText), metadata["generation_model"] as? String ?? "devin", at, tally)
        }
        return counted
    }

    private static func each(
        _ handle: OpaquePointer?,
        _ sql: String,
        _ row: (OpaquePointer?) -> Void
    ) {
        guard let handle else { return }
        AgentSQLite.each(handle, sql: sql) { row($0) }
    }
}
