// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation
import PulseRust
import SQLite3

/// OpenCode's store, and Kilo CLI's — the same schema, because Kilo is a fork
/// of it down to the migrations.
///
/// ```sql
/// session(id, project_id, slug, directory, title, …)
/// message(id, session_id, time_created, time_updated, data)
/// ```
///
/// `data` is the message as JSON, and an assistant's carries everything a
/// ledger needs:
///
/// ```json
/// { "role": "assistant", "modelID": "mimo-v2.5", "providerID": "…",
///   "cost": 0, "time": { "created": 1777654926954 },
///   "tokens": { "total": 10812, "input": 9705, "output": 11,
///               "reasoning": 72, "cache": { "write": 0, "read": 1024 } } }
/// ```
///
/// **OpenCode 2 moved both tables.** Messages go to
/// `session_message(id, session_id, type, seq, time_created, time_updated, data)`
/// and sessions to `session_v2`; the upgrade copied the history across under
/// the same ids and stopped writing `message` (on the Mac this was found on,
/// `message` ended 2026-09-19 and every request since was missing). A 2 row's
/// role is the `type` column, not a `role` in `data`, and its model is
/// `"model": { "id": "gpt-6.1-sol", "providerID": "openai" }` rather than
/// `modelID`. Both tables are read — the new one first, then any old row the
/// copy did not carry — and a message id is counted once. A store without the
/// new tables (OpenCode 1, Kilo CLI) reads exactly as before.
///
/// **Its own `cost` is ignored.** It is whatever OpenCode's own table said at
/// the time, is zero for a plan it has no rate for, and would put two
/// differently-sourced figures in one total. Everything here is priced from
/// `ModelPrices` like the rest of the page.
///
/// **Reasoning tokens are counted as output**, which is where every price list
/// bills them and where the two CLIs' own counts already put them.
enum OpenCodeStore {
    /// Owned by AgentLedgers. Only normalized counters survive a scan, never
    /// message bodies. A nil count also remembers a non-billable row.
    struct Index {
        fileprivate struct Key: Hashable {
            let modern: Bool
            let id: String
            let session: String
            let created, updated, bytes: Int64
        }
        fileprivate var inode: UInt64?
        fileprivate var rows: [Key: DecodeResult] = [:]
        private(set) var bytesFetched = 0
        /// The core's own row index, kept while the switch is on.
        fileprivate var core: OpenCodeScan?
        fileprivate mutating func fetched(_ count: Int) { bytesFetched += count }
    }

    fileprivate struct Usage {
        let model: String
        let at: Date
        let tally: TokenTally
    }

    fileprivate enum DecodeResult {
        case usage(Usage)
        case none
        case overflow
    }

    static func ledger(at file: URL, prices: [String: ModelPrice], vendor: String? = nil) -> UsageLedger {
        var index = Index()
        return ledger(at: file, prices: prices, vendor: vendor, index: &index)
    }

    static func ledger(
        at file: URL, prices: [String: ModelPrice], vendor: String? = nil, index: inout Index
    ) -> UsageLedger {
        if RustMode.enabled {
            let scan = index.core ?? OpenCodeScan()
            let before = scan.bytesFetched()
            if let ledger = RustLedger.openCode(scan, at: file, prices: prices, vendor: vendor) {
                // The count is of this read alone, as Swift's is.
                index = Index()
                index.core = scan
                index.fetched(Int(scan.bytesFetched() - before))
                return ledger
            }
        }
        return AgentSQLite.read(at: file) { handle in
            // Read the metadata and the selected bodies in the same snapshot.
            guard sqlite3_exec(handle, "BEGIN", nil, nil, nil) == SQLITE_OK else { return .empty }
            defer { sqlite3_exec(handle, "ROLLBACK", nil, nil, nil) }
            let inode = (try? FileManager.default.attributesOfItem(atPath: file.path)[.systemFileNumber] as? NSNumber)?.uint64Value
            var next = Index(inode: inode)
            let old = inode != nil && index.inode == inode ? index : Index()
            let ledger = build(handle, file: file, prices: prices, vendor: vendor, old: old, next: &next)
            if !Task.isCancelled { index = next }
            return ledger
        } ?? .empty
    }

    private static func build(
        _ handle: OpaquePointer, file: URL, prices: [String: ModelPrice], vendor: String?,
        old: Index, next: inout Index
    ) -> UsageLedger {
        let sessions = Self.sessions(handle)

        var buckets: [String: [String: TokenTally]] = [:]
        var perSession: [String: (tally: TokenTally, cost: Double, unpriced: Int, start: Date, end: Date)] = [:]
        // A session resumed across days is several quarter-hours, and the
        // project totals need to be able to count only the ones inside the
        // span on screen.
        var sessionSlots: [String: [String: (tokens: Int, cost: Double, unpriced: Int)]] = [:]
        let calendar = Calendar.current

        var lookup = ModelPriceLookup(prices)
        var seen: Set<String> = []
        var counted = TokenCountSum()
        func count(_ session: String, _ usage: Usage) {
            let (model, at, tally) = (usage.model, usage.at, usage.tally)
            let checked = tally.checkedTotal
            guard counted.add(checked), let total = checked else { return }
            let price = lookup.price(for: model, vendor: vendor)
            let cost = price.map { tally.cost(at: $0) } ?? 0
            let unpriced = price == nil ? total : 0
            let key = UsageLedgerReader.slotKey(for: at)
            buckets[key, default: [:]][model] = (buckets[key]?[model] ?? TokenTally()) + tally

            var slot = sessionSlots[session, default: [:]][key] ?? (tokens: 0, cost: 0, unpriced: 0)
            slot.tokens += total
            slot.cost += cost
            slot.unpriced += unpriced
            sessionSlots[session, default: [:]][key] = slot

            if var running = perSession[session] {
                running.tally = running.tally + tally
                running.cost += cost
                running.unpriced += unpriced
                running.start = min(running.start, at)
                running.end = max(running.end, at)
                perSession[session] = running
            } else {
                perSession[session] = (tally, cost, unpriced, at, at)
            }
        }
        for modern in [true, false] {
            if readMessages(handle, modern: modern, old: old, next: &next, seen: &seen, count: count) {
                _ = counted.add(nil)
            }
        }

        guard !buckets.isEmpty else {
            var ledger = UsageLedger.empty
            ledger.hasPartialCounts = counted.isPartial
            return ledger
        }

        var ledger = UsageLedgerReader.price(buckets, with: prices, calendar: calendar, vendor: vendor)
        ledger.sessions = perSession
            .compactMap { id, totals in
                let session = sessions[id]
                return UsageLedger.Session(
                    id: "\(file.path)#\(id)",
                    name: session?.slug ?? id,
                    title: session?.title,
                    project: UsageProject(session?.directory),
                    start: totals.start,
                    end: totals.end,
                    tokens: totals.tally.total,
                    cost: totals.cost,
                    unpricedTokens: totals.unpriced,
                    slots: UsageLedgerReader.sessionSlots(sessionSlots[id] ?? [:])
                )
            }
            .sorted { $0.end > $1.end }
        ledger.hasPartialCounts = ledger.hasPartialCounts || counted.isPartial

        return ledger
    }

    /// SQLite can answer octet_length from the record header, skipping the
    /// overflow pages that hold large JSON bodies. Fall back on older stores
    /// (and older SQLite) without a usable row revision or rowid.
    private static func readMessages(
        _ db: OpaquePointer, modern: Bool, old: Index, next: inout Index,
        seen: inout Set<String>, count: (String, Usage) -> Void
    ) -> Bool {
        let table = modern ? "session_message" : "message"
        let filter = modern ? " WHERE type = 'assistant'" : ""
        let fields = columns(db, table)
        guard fields.contains("data") else { return false }
        let id = fields.contains("id") ? "id" : "NULL"
        var body: OpaquePointer?
        defer { sqlite3_finalize(body) }
        let indexed = sqlite3_libversion_number() >= 3_043_000
            && fields.isSuperset(of: ["id", "time_created", "time_updated"])
            && sqlite3_prepare_v2(db, "SELECT data FROM \(table) WHERE rowid=?", -1, &body, nil) == SQLITE_OK
        let projection = indexed ? "rowid, time_created, time_updated, octet_length(data)" : "data"
        var overflowed = false
        AgentSQLite.each(db, sql: "SELECT \(id), session_id, \(projection) FROM \(table)\(filter)") { row in
            guard let session = AgentSQLite.text(row, column: 1) else { return }
            let message = AgentSQLite.text(row, column: 0)
            if let message, seen.contains(message) { return }
            let result: DecodeResult
            if indexed, let body {
                let updated = sqlite3_column_int64(row, 4)
                let key = message.map { Index.Key(
                    modern: modern, id: $0, session: session, created: sqlite3_column_int64(row, 3),
                    updated: updated, bytes: sqlite3_column_int64(row, 5)
                ) }
                if let key, let hit = old.rows[key] {
                    result = hit
                } else {
                    sqlite3_reset(body)
                    sqlite3_bind_int64(body, 1, sqlite3_column_int64(row, 2))
                    guard sqlite3_step(body) == SQLITE_ROW, let data = AgentSQLite.data(body, column: 0) else { return }
                    next.fetched(data.count)
                    result = decode(data, modern: modern)
                }
                if let key, updated > 0, next.rows.count < 50_000 {
                    next.rows[key] = result
                }
            } else {
                guard let data = AgentSQLite.data(row, column: 2) else { return }
                next.fetched(data.count)
                result = decode(data, modern: modern)
            }
            if let message { seen.insert(message) }
            switch result {
            case .usage(let usage): count(session, usage)
            case .overflow: overflowed = true
            case .none: break
            }
        }
        return overflowed
    }

    private static func decode(_ json: Data, modern: Bool) -> DecodeResult {
        guard let root = try? JSONSerialization.jsonObject(with: json) as? [String: Any],
              modern || root["role"] as? String == "assistant",
              let model = root["modelID"] as? String ?? (root["model"] as? [String: Any])?["id"] as? String,
              let counts = root["tokens"] as? [String: Any], let at = date(in: root) else { return .none }
        switch tally(counts, totallessFolded: !modern) {
        case .valid(let tally): return .usage(Usage(model: model, at: at, tally: tally))
        case .empty: return .none
        case .overflow: return .overflow
        }
    }

    private struct Session {
        var slug: String?
        var title: String?
        var directory: String?
    }

    /// OpenCode 2's `session_v2` first, then `session` for any it lacks.
    private static func sessions(_ handle: OpaquePointer?) -> [String: Session] {
        var rows: [String: Session] = [:]
        let read: (OpaquePointer?) -> Void = { statement in
            guard let id = sqlite3_column_text(statement, 0) else { return }
            let key = String(cString: id)
            guard rows[key] == nil else { return }
            rows[key] = Session(
                slug: sqlite3_column_text(statement, 1).map { String(cString: $0) },
                title: sqlite3_column_text(statement, 2).map { String(cString: $0) },
                directory: sqlite3_column_text(statement, 3).map { String(cString: $0) }
            )
        }
        each(handle, "SELECT id, slug, title, directory FROM session_v2", read)
        each(handle, "SELECT id, slug, title, directory FROM session", read)
        return rows
    }

    private static func columns(_ handle: OpaquePointer?, _ table: String) -> Set<String> {
        var names: Set<String> = []
        each(handle, "PRAGMA table_info(\(table))") { statement in
            if let name = sqlite3_column_text(statement, 1) { names.insert(String(cString: name)) }
        }
        return names
    }

    /// Read-only and in place, the same way Pulse reads every other
    /// application's store: the agent may be running and its journal belongs
    /// to that process.
    private static func each(
        _ handle: OpaquePointer?,
        _ sql: String,
        _ row: (OpaquePointer?) -> Void
    ) {
        guard let handle else { return }
        AgentSQLite.each(handle, sql: sql) { row($0) }
    }

    /// `time.created`, in milliseconds.
    private static func date(in root: [String: Any]) -> Date? {
        guard let time = root["time"] as? [String: Any] else { return nil }
        guard let created = AgentLogIO.count(time["created"]), created > 0 else { return nil }
        return Date(timeIntervalSince1970: Double(created) / 1000)
    }

    enum Counts {
        case valid(TokenTally), empty, overflow
    }

    /// Output with its reasoning, counted once.
    ///
    /// **Two shapes under one name.** Current OpenCode (and Kilo, and MiMo
    /// Code, which share its store) reports reasoning **beside** output, and
    /// `total` is input, output, reasoning and cache together. Older rows
    /// folded reasoning **into** output and left it out of `total`; adding it
    /// again counted it twice (632 rows on the Mac this was found on). So:
    ///
    /// - reasoning larger than output cannot be inside it, and is added;
    /// - a `total` decides where there is one;
    /// - without one, `totallessFolded` does. OpenCode 1's `message` rows that
    ///   predate `total` all have output at least their reasoning — 78 of 78
    ///   here, where a fifth of later rows with reasoning beside output do
    ///   not — so they are the folded shape. OpenCode 2's `session_message`
    ///   carries no `total` at all and keeps reasoning beside output.
    static func tally(_ counts: [String: Any], totallessFolded: Bool = false) -> Counts {
        let cache = counts["cache"] as? [String: Any] ?? [:]
        guard let input = AgentLogIO.countOrZero(counts["input"]),
              let cacheWrite = AgentLogIO.countOrZero(cache["write"]),
              let cacheRead = AgentLogIO.countOrZero(cache["read"]),
              let output = AgentLogIO.countOrZero(counts["output"]),
              let reasoning = AgentLogIO.countOrZero(counts["reasoning"]),
              let total = AgentLogIO.countOrZero(counts["total"]) else { return .empty }
        var tally = TokenTally(input: input, cacheWrite: cacheWrite, cacheRead: cacheRead, output: output)
        guard let base = tally.checkedTotal else { return .overflow }
        // A written zero is inconclusive; only a missing total signals the old shape.
        let stated = counts["total"].map { !($0 is NSNull) } ?? false
        let folded = output >= reasoning && (stated ? total > 0 && total == base : totallessFolded)
        if !folded {
            guard reasoning <= Int.max - base else { return .overflow }
            tally.output += reasoning
        }
        return base > 0 || tally.output > 0 ? .valid(tally) : .empty
    }
}
