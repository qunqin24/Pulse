// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// The account's own record of every request on the workspace, across machines
/// and every client using its keys.
///
/// **Read with the console's session, not the Go key.** The key answers the
/// plan's limits (`OpenCodeGoUsageService`); logs are behind the signed-in
/// console, `GET /console/api/request-logs`. Every console route wants the
/// workspace in an `x-org-id` header (else `400 {"_tag":"BadRequest"}`);
/// `GET /console/api/orgs` lists them (`OpenCodeConsoleWorkspace`). The session
/// is read from the browser in Settings into its own slot beside the key.
/// Undocumented; can change without notice.
///
/// **Only what a ledger needs is decoded**: each entry also carries the
/// request's city, the key's id and headers, never read or held.
enum OpenCodeConsole {
    static let host = "opencode.ai"
    static let slot = "console"
    /// Stripe tracking and the language preference are dropped.
    static let cookieNames: Set<String> = ["__Host-console_session", "auth"]

    /// The console keeps 30 days; one more is asked so a month's chart starts on a whole day.
    static let span: TimeInterval = 31 * 86_400
    /// 100 is answered, 200 is a `400` (measured).
    static let pageSize = 100
    /// More than six simultaneous requests slowed the console in local probes.
    /// The adaptive pager shares this bound across all time ranges and retries.
    static let concurrentPages = 6
    /// A total budget across the entire scan, not a separate budget per range.
    /// A history needing more is marked partial and resumed on the next read.
    static let pageLimit = 200

    /// Nil when the session is not among them: "signed out of the console".
    static func keep(_ header: String) -> String? {
        let pairs = header.split(separator: ";").compactMap { part -> (String, String)? in
            let trimmed = part.trimmingCharacters(in: .whitespaces)
            guard let equals = trimmed.firstIndex(of: "=") else { return nil }
            let name = String(trimmed[..<equals])
            return cookieNames.contains(name) ? (name, String(trimmed[trimmed.index(after: equals)...])) : nil
        }
        guard pairs.contains(where: { $0.0 == "__Host-console_session" && !$0.1.isEmpty }) else { return nil }
        return pairs.map { "\($0.0)=\($0.1)" }.joined(separator: "; ")
    }

    private static let lock = NSLock()
    nonisolated(unsafe) private static var stored = false

    /// From memory, since the detailed card asks every frame; refreshed with
    /// the keys (`UsageStore.loadAPIKeys`).
    static var hasSession: Bool { lock.withLock { stored } }

    static func clearSessionFlag() { lock.withLock { stored = false } }

    static func refreshSession() {
        let present = APIKeyStore.key(for: .openCodeGo, slot: slot) != nil
        lock.withLock { stored = present }
    }

    struct Page: Decodable, Sendable {
        let items: [Item]
        let nextCursor: String?
    }

    struct Item: Codable, Sendable, Equatable {
        let id: String
        let startedAt: Double
        let product: String?
        let model: String?
        let inputTokens: Int?
        let outputTokens: Int?
        let cacheReadTokens: Int?
        let cacheWriteTokens: Int?
        /// Dollars as charged; nil if it failed before anything was spent.
        let cost: Double?

        var date: Date { Date(timeIntervalSince1970: startedAt / 1000) }

        /// Input is fresh input; cache reads are counted beside it (a request
        /// reading 294,272 cached tokens logs 184 of input).
        var tally: TokenTally {
            TokenTally(
                input: inputTokens ?? 0,
                cacheWrite: cacheWriteTokens ?? 0,
                cacheRead: cacheReadTokens ?? 0,
                output: outputTokens ?? 0
            )
        }
    }

    enum Read: Sendable {
        case answered(UsageLedger)
        case signedOut
        case failed
    }

    /// `complete` is false when the walk stopped for any reason but the
    /// server's end (page limit, repeated cursor, a later page failing), so a
    /// short history is said to be short.
    static func collect(
        retryDelay: Duration = .seconds(1),
        fetch: (_ cursor: String?) async -> PageResult
    ) async -> (items: [Item], complete: Bool, outcome: PageResult?) {
        var items: [Item] = []
        var cursor: String?
        var seen: Set<String> = []
        for _ in 0..<pageLimit {
            let result = await retryPage(retryDelay: retryDelay) { await fetch(cursor) }
            if case .signedOut = result { return (items, false, .signedOut) }
            guard case .page(let page) = result else {
                return (items, false, items.isEmpty ? result : nil)
            }
            items.append(contentsOf: page.items)
            guard let next = page.nextCursor, !next.isEmpty, !page.items.isEmpty else {
                return (items, true, nil)
            }
            guard seen.insert(next).inserted else { return (items, false, nil) }
            cursor = next
        }
        return (items, false, nil)
    }

    /// Retry transient failures twice, but never retry cancellation or a
    /// session the server rejected. Shared by sequential and adaptive walks.
    static func retryPage(
        retryDelay: Duration,
        fetch: () async -> PageResult
    ) async -> PageResult {
        for attempt in 0...2 {
            guard !Task.isCancelled else { return .failed }
            if attempt > 0 {
                do { try await Task.sleep(for: retryDelay * attempt) }
                catch { return .failed }
            }
            let result = await fetch()
            if case .failed = result {
                if attempt == 2 { return result }
            } else { return result }
        }
        return .failed
    }

    enum PageResult: Sendable {
        case page(Page)
        case signedOut
        case failed
    }

    /// Keeps the exact millisecond for an inclusive query boundary; truncating
    /// round-off can lose the rest of a page's last timestamp.
    static func milliseconds(_ date: Date) -> Int64 {
        Int64((date.timeIntervalSince1970 * 1000).rounded())
    }

    static func fetchPage(cookie: String, org: String, since: Date, until: Date? = nil, cursor: String?) async -> PageResult {
        var components = URLComponents(string: "https://\(host)/console/api/request-logs")!
        var query = [
            URLQueryItem(name: "since", value: String(milliseconds(since))),
            URLQueryItem(name: "category", value: "inference"),
            URLQueryItem(name: "limit", value: String(pageSize)),
        ]
        if let until { query.append(URLQueryItem(name: "until", value: String(milliseconds(until)))) }
        if let cursor { query.append(URLQueryItem(name: "cursor", value: cursor)) }
        components.queryItems = query
        guard let url = components.url else { return .failed }

        var request = URLRequest(url: url)
        request.setValue(cookie, forHTTPHeaderField: "Cookie")
        request.setValue(org, forHTTPHeaderField: "x-org-id")
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        request.timeoutInterval = 20

        guard let (data, response) = try? await NetworkSession.shared.recordedData(for: request, delegate: NoRedirects()) else { return .failed }
        switch (response as? HTTPURLResponse)?.statusCode {
        case 200: break
        case 401, 403: return .signedOut
        default: return .failed
        }
        guard let page = try? JSONDecoder().decode(Page.self, from: data) else {
            let text = String(decoding: data.prefix(64), as: UTF8.self)
            return text.contains("<") ? .signedOut : .failed
        }
        return .page(page)
    }

    struct Workspace: Decodable, Sendable, Equatable {
        let id: String
        let name: String?
    }

    enum Resolved: Sendable {
        case workspace(Workspace)
        case signedOut
        case failed
    }

    static func workspaces(cookie: String) async -> Result<[Workspace], WorkspaceFailure> {
        var request = URLRequest(url: URL(string: "https://\(host)/console/api/orgs")!)
        request.setValue(cookie, forHTTPHeaderField: "Cookie")
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        request.timeoutInterval = 15

        guard let (data, response) = try? await NetworkSession.shared.recordedData(for: request, delegate: NoRedirects()) else { return .failure(.failed) }
        switch (response as? HTTPURLResponse)?.statusCode {
        case 200: break
        case 401, 403: return .failure(.signedOut)
        default: return .failure(.failed)
        }
        guard let list = try? JSONDecoder().decode([Workspace].self, from: data) else {
            let text = String(decoding: data.prefix(64), as: UTF8.self)
            return .failure(text.contains("<") ? .signedOut : .failed)
        }
        return .success(list.filter { !$0.id.isEmpty })
    }

    enum WorkspaceFailure: Error { case signedOut, failed }

    /// **Go only**: the console logs every product, but the ring is the Go
    /// plan's. Gaps are closed; quarter-hours serve the value estimate.
    ///
    /// A record whose counts are negative or overflow is the console's error,
    /// not usage: it is skipped, never counted as some number of tokens.
    static func ledger(from items: [Item], now: Date = ProviderInputs.current.now(), calendar: Calendar = .current) -> UsageLedger {
        let start = calendar.startOfDay(for: now.addingTimeInterval(-span))
        let go = items.filter {
            $0.product == "go" && $0.date >= start && $0.date <= now && $0.tally.checkedTotal != nil
        }

        var byDay: [Date: [Item]] = [:]
        var bySlot: [Date: (tokens: Int, cost: Double, unpriced: Int, models: [String: TokenTally])] = [:]
        var unpricedModels: Set<String> = []
        for item in go {
            byDay[calendar.startOfDay(for: item.date), default: []].append(item)
            let quarter = 15.0 * 60
            let slot = Date(timeIntervalSince1970: (item.date.timeIntervalSince1970 / quarter).rounded(.down) * quarter)
            var entry = bySlot[slot] ?? (0, 0, 0, [:])
            let tally = item.tally
            entry.tokens = addingTokens(entry.tokens, tally.total)
            entry.cost += item.cost ?? 0
            if item.cost == nil, tally.total > 0 {
                entry.unpriced = addingTokens(entry.unpriced, tally.total)
                if let model = item.model { unpricedModels.insert(model) }
            }
            if let model = item.model { entry.models[model] = (entry.models[model] ?? TokenTally()) + tally }
            bySlot[slot] = entry
        }

        var days: [LedgerDay] = []
        var date = start
        let today = calendar.startOfDay(for: now)
        while date <= today {
            let items = byDay[date] ?? []
            var models: [String: Int] = [:]
            var modelTallies: [String: TokenTally] = [:]
            var tally = TokenTally()
            var cost = 0.0
            var unpriced = 0
            for item in items {
                let kinds = item.tally
                tally = tally + kinds
                cost += item.cost ?? 0
                if item.cost == nil { unpriced = addingTokens(unpriced, kinds.total) }
                if let model = item.model {
                    models[model] = addingTokens(models[model] ?? 0, kinds.total)
                    modelTallies[model] = (modelTallies[model] ?? TokenTally()) + kinds
                }
            }
            var day = LedgerDay(date: date, tokens: tally.total, cost: cost, unpricedTokens: unpriced, models: models)
            day.tally = tally
            day.modelTallies = modelTallies
            days.append(day)
            guard let next = calendar.date(byAdding: .day, value: 1, to: date) else { break }
            date = next
        }

        var ledger = UsageLedger(
            days: days,
            earliest: go.map(\.date).min(),
            unpricedModels: unpricedModels.sorted(),
            modelNames: [:],
            slots: bySlot.keys.sorted().map { start in
                let entry = bySlot[start]!
                return UsageLedger.Slot(start: start, tokens: entry.tokens, cost: entry.cost,
                                        unpricedTokens: entry.unpriced, models: entry.models)
            }
        )
        ledger.origin = .providerLogs
        return ledger
    }
}

/// One workspace is used as it is; with several, the first holding a Go
/// subscription, else the first.
actor OpenCodeConsoleWorkspace {
    static let shared = OpenCodeConsoleWorkspace()

    private var cached: (cookie: String, workspace: OpenCodeConsole.Workspace)?
    func workspaceID(for cookie: String) -> String? {
        cached?.cookie == cookie ? cached?.workspace.id : nil
    }

    func resolve(cookie: String) async -> OpenCodeConsole.Resolved {
        if let cached, cached.cookie == cookie { return .workspace(cached.workspace) }
        switch await OpenCodeConsole.workspaces(cookie: cookie) {
        case .failure(.signedOut): return .signedOut
        case .failure(.failed): return .failed
        case .success(let list):
            guard let first = list.first else { return .failed }
            guard list.count > 1 else {
                cached = (cookie, first)
                return .workspace(first)
            }
            for workspace in list where await OpenCodeGoUsageService.hasGoAccess(cookie: cookie, org: workspace.id) {
                cached = (cookie, workspace)
                return .workspace(workspace)
            }
            // No workspace answered with Go (or the console blipped): the first
            // is used but **not kept**, so a launch blip does not pin the wrong
            // workspace until restart.
            return .workspace(first)
        }
    }

    func forget() { cached = nil }
}
