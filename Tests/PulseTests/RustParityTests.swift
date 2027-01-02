import Foundation
import SQLite3
import Testing
@testable import Pulse

/// Every calculation the switch moves to the Rust core: each is run both ways
/// over synthetic figures, the core must be shown to have answered, and the
/// two answers must agree. The switch is set per task (`RustMode.override`),
/// so tests running beside these are not moved.
@Suite("Rust core parity")
struct RustParityTests {
    /// Any value as text, with dictionaries and sets in a settled order and
    /// sums compared to nine figures: the two sides add in different orders.
    private static func canon(_ value: Any) -> String {
        if let number = value as? Double { return String(format: "%.9g", number) }
        if let date = value as? Date { return String(format: "%.3f", date.timeIntervalSinceReferenceDate) }
        if let text = value as? String { return text.debugDescription }
        let mirror = Mirror(reflecting: value)
        switch mirror.displayStyle {
        case .dictionary, .set:
            return "[" + mirror.children.map { canon($0.value) }.sorted().joined(separator: ",") + "]"
        case .collection:
            return "[" + mirror.children.map { canon($0.value) }.joined(separator: ",") + "]"
        case .optional:
            return mirror.children.first.map { canon($0.value) } ?? "nil"
        case .struct, .class, .tuple:
            return "(" + mirror.children.map { "\($0.label ?? ""):\(canon($0.value))" }.joined(separator: ",") + ")"
        case .enum:
            guard let child = mirror.children.first else { return "\(value)" }
            return "\(child.label ?? "")(\(canon(child.value)))"
        default:
            return "\(value)"
        }
    }

    private func same<T>(
        _ names: Set<String>, _ work: () throws -> T, sourceLocation: SourceLocation = #_sourceLocation
    ) rethrows {
        let swift = try RustMode.$override.withValue(false) { try work() }
        let trace = RustTrace()
        let rust = try RustMode.$override.withValue(true) { try RustMode.$trace.withValue(trace) { try work() } }
        #expect(names.subtracting(trace.names).isEmpty, "not answered by the core: \(names.subtracting(trace.names))",
                sourceLocation: sourceLocation)
        let (mine, theirs) = (Self.canon(rust), Self.canon(swift))
        #expect(mine == theirs, "\(Self.difference(mine, theirs))", sourceLocation: sourceLocation)
    }

    /// Where two texts part, with what follows on each side.
    private static func difference(_ rust: String, _ swift: String) -> String {
        let common = rust.commonPrefix(with: swift)
        return "after …\(common.suffix(60)) core: \(rust.dropFirst(common.count).prefix(120)) swift: \(swift.dropFirst(common.count).prefix(120))"
    }

    private static let now = Date(timeIntervalSinceReferenceDate: (Date().timeIntervalSinceReferenceDate / 3600).rounded(.down) * 3600 + 1234.5678)
    private static let prices: [String: ModelPrice] = [
        "priced": ModelPrice(input: 1.25, output: 10, cacheRead: 0.125, cacheWrite: 1.5625, name: "Priced"),
        "tiered": ModelPrice(input: 3, output: 15, cacheRead: 0.3, cacheWrite: 3.75, name: "Tiered",
                             tiers: [.init(threshold: 200_000, input: 6, output: 22.5, cacheRead: 0.6,
                                                  cacheWrite: 7.5)]),
    ]

    private static func window(
        _ id: String = "w", kind: UsageWindow.Kind = .fiveHour, used: Double = 0.63, length: Int = 18_000,
        left: TimeInterval = 4000, scope: String? = nil
    ) -> UsageWindow {
        UsageWindow(id: id, kind: kind, scope: scope, usedFraction: used, windowSeconds: length,
                    resetsAt: now.addingTimeInterval(left))
    }

    private static func temporary() throws -> URL {
        let root = URL.temporaryDirectory.appending(path: "PulseRustParity-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        return root
    }

    private static func database(_ file: URL, _ statements: [String]) throws {
        var handle: OpaquePointer?
        try #require(sqlite3_open(file.path, &handle) == SQLITE_OK)
        defer { sqlite3_close(handle) }
        for sql in statements { try #require(sqlite3_exec(handle, sql, nil, nil, nil) == SQLITE_OK) }
    }

    // MARK: - Forecasts

    @Test func forecasts() throws {
        for used in [0, 0.01, 0.2, 0.63, 0.999, 1, 1.4] {
            for left in [-10.0, 200, 4000, 17_900] {
                same(["burnRate"]) {
                    BurnRate.reading(for: Self.window(used: used, left: left),
                                     observedAt: Self.now.addingTimeInterval(-100), now: Self.now)
                }
            }
        }
        let gemini = Self.window("gemini-5h", scope: "Gemini")
        let argon = Self.window("gemini-argon-weekly", kind: .weekly, scope: "Argon")
        for window in [gemini, argon, Self.window("3p-5h", scope: "Claude")] {
            same(["modelFilter"]) {
                BudgetEstimator.modelFilter(for: window, provider: .antigravity, siblings: [gemini, argon])
            }
        }
        for basis in [BalanceBasis.balanceOnly, .sinceTopUp, .budget] {
            for (balance, budget) in [(3.0, 10.0), (12, 10), (0, 0.0)] {
                same(["balanceWindow"]) {
                    BalanceRing.window(balance: balance, currency: "USD", basis: basis, budget: budget, peak: 20,
                                       isExhausted: balance == 0)
                }
            }
        }
        let mark = DeepSeekBaseline.Mark(peak: 10, setAt: Self.now.addingTimeInterval(-50))
        for (held, balance) in [(nil, 4.0), (mark, 4), (mark, 25), (nil, -1)] as [(DeepSeekBaseline.Mark?, Double)] {
            same(["balanceMark"]) { DeepSeekBaseline.advanced(held, seeing: balance, at: Self.now) }
        }
    }

    @Test @MainActor func resetWatch() {
        same(["resetWatch"]) {
            let watch = ResetWatch()
            let account = AccountKey(.codex)
            var seen: [Bool] = []
            for (used, left) in [(0.8, 500.0), (0.9, 400), (0.02, 18_000), (0.1, 18_000)] {
                watch.observe(ProviderUsage(account: account, windows: [Self.window(used: used, left: left)],
                                            observedAt: Self.now, state: .live, plan: nil, creditBalance: nil),
                              as: account, now: Self.now)
                seen.append(watch.justReset(account, now: Self.now))
            }
            return seen
        }
    }

    // MARK: - Prices and money

    @Test func prices() throws {
        let data = Data(#"""
        {"anthropic":{"models":{"claude-fixture-4-6":{"name":"Claude Fixture","cost":{"input":3,"output":15,
        "cache_read":0.3,"cache_write":3.75,"context_over_200k":{"input":6,"output":22.5}}}}},
        "openai":{"models":{"gpt-fixture":{"name":"GPT Fixture","cost":{"input":1,"output":8,"tiers":[
        {"tier":{"type":"context","size":272000},"input":2,"output":12}]}},"free":{"cost":{"input":0,"output":0}}}},
        "relay":{"models":{"gpt-fixture":{"cost":{"input":9,"output":9}}}}}
        """#.utf8)
        same(["priceTable"]) { ModelPrices.table(parsing: data) }
        let table = try #require(RustMode.$override.withValue(false) { ModelPrices.table(parsing: data) })
        for model in ["claude-fixture-4-6", "claude-fixture-4.6", "anthropic/claude-fixture-4-6", "CLAUDE-FIXTURE-4-6",
                      "claude-fixture-4-6-20260101", "gpt-fixture", "gpt-fixture-high", "auto/gpt-fixture-high",
                      "auto/swe-2", "auto/", "unknown", ""] {
            for vendor in [nil, "openai", "relay", "nobody"] as [String?] {
                // An exact id is answered from the table before either side is asked.
                let asked: Set<String> = table[model] == nil ? ["priceLookup"] : []
                same(asked) { ModelPrices.price(for: model, in: table, vendor: vendor) }
                same(asked) {
                    var lookup = ModelPriceLookup(table)
                    return [lookup.price(for: model, vendor: vendor), lookup.price(for: model, vendor: vendor)]
                }
            }
            same(["defaultPrice"]) {
                ModelPrices.defaultPrice(for: model, in: table).map { "\(Self.canon($0))" }
            }
        }
        var long = TokenTally(input: 300_000, cacheWrite: 40_000, cacheRead: 100, output: 900, cacheWrite1h: 10_000)
        long = long.request(context: 340_100)
        for price in Self.prices.values {
            same(["costBreakdown"]) { (long + TokenTally(input: 77, output: 3)).costBreakdown(at: price) }
        }
    }

    @Test func money() {
        for conversion in [Money.Conversion(currency: .usd, rates: [:], manual: [:]),
                           Money.Conversion(currency: .cny, rates: ["CNY": 7.1], manual: [:]),
                           Money.Conversion(currency: .cny, rates: ["CNY": 7.1], manual: ["CNY": 6.5]),
                           Money.Conversion(currency: .hkd, rates: [:], manual: ["HKD": -1])] {
            same(["moneyRate"]) { ["CNY", "USD", "HKD"].map { conversion.rate(for: $0) } }
            same(["moneyConverted"]) { conversion.converted(12.34) }
        }
        let reply = Data(#"{"result":"success","base_code":"USD","time_last_update_unix":1700000000,"time_next_update_unix":1700086400,"rates":{"USD":1,"CNY":7.1,"EUR":0.9,"BAD":-1}}"#.utf8)
        for data in [reply, Data("{}".utf8), Data("x".utf8)] {
            same([]) { ExchangeRates.parse(data, fetchedAt: Self.now) }
        }
        same(["exchangeRates"]) { ExchangeRates.parse(reply, fetchedAt: Self.now) }
        let kept = RustMode.$override.withValue(false) { ExchangeRates.parse(reply, fetchedAt: Self.now) }
        for age in [0.0, 3600, 90_000, -90_000] {
            same(kept == nil ? [] : ["exchangeDue"]) {
                ExchangeRates.isDue(kept, now: Self.now.addingTimeInterval(age))
            }
        }
    }

    // MARK: - Extensions

    @Test(arguments: [
        #"{"schemaVersion":1,"plan":" Pro ","limits":[{"label":"Day","usedPercent":40,"resetsAt":"2030-01-01T00:00:00Z","windowSeconds":86400},{"label":"  ","usedPercent":1},{"id":"x","label":"Credits","used":3,"limit":12},7]}"#,
        #"{"schemaVersion":1,"balance":{"amount":12.5,"currency":"usd"},"metrics":[{"label":"Requests","value":2.0,"unit":" req ","history":[{"t":"2030-01-01T08:00:00.123456+08:00","v":1},{"t":"nope","v":2}]}]}"#,
        #"{"schemaVersion":1,"limits":[{"label":"\u200b Week \u00a0","usedPercent":250,"resetsAt":"2030-01-01T00:00:00.5-0700","windowSeconds":0}]}"#,
        #"{"schemaVersion":1,"status":"signedOut"}"#,
        #"{"schemaVersion":1,"status":"surprise"}"#,
        #"{"schemaVersion":2,"limits":[]}"#,
        #"{"schemaVersion":1}"#,
        "not json",
    ])
    func extensions(reply: String) {
        let account = AccountKey(.pulseExtension, slot: "fixture")
        // A reply the core cannot read as Foundation would is handed back, so
        // only the plain ones are required to be its own answer.
        same(reply.contains("\"limits\":[{\"label\":\"Day\"") ? ["extensionReading"] : []) {
            ExtensionReport.reading(from: Data(reply.utf8), for: account, now: Self.now)
        }
    }

    // MARK: - Token spend

    private static let records: [AgentUsageRecord] = [
        AgentUsageRecord(timestamp: now, model: "priced", tally: TokenTally(input: 100, cacheRead: 500, output: 9),
                         sessionID: "a", project: "/tmp/fixture", deduplicationID: "1"),
        AgentUsageRecord(timestamp: now, model: "priced", tally: TokenTally(input: 100), sessionID: "a",
                         deduplicationID: "1"),
        AgentUsageRecord(timestamp: now.addingTimeInterval(-86_400 * 3), model: "mystery",
                         tally: TokenTally(output: 40), sessionID: "b", title: "Fixture", unclassifiedTokens: 7),
        AgentUsageRecord(timestamp: now.addingTimeInterval(-3000), model: "tiered",
                         tally: TokenTally(input: 250_000, output: 100).request(context: 250_000),
                         isAggregate: true, isPartial: true),
        AgentUsageRecord(timestamp: now, model: "", tally: TokenTally(input: 1)),
        AgentUsageRecord(timestamp: now, model: "priced", tally: TokenTally(input: -1)),
    ]

    private static func ledger() -> UsageLedger {
        RustMode.$override.withValue(false) {
            AgentUsageLedger.build(records, prices: prices, namespace: "fixture")
        }
    }

    @Test func agentLedger() {
        same(["agentLedger"]) { AgentUsageLedger.build(Self.records, prices: Self.prices, namespace: "fixture") }
    }

    @Test func rollups() {
        let ledger = Self.ledger()
        let start = Self.now.addingTimeInterval(-86_400), end = Self.now.addingTimeInterval(60)
        same(["spend"]) { ledger.spend(since: start) }
        same(["cost"]) { ledger.cost(from: start, to: end) }
        same(["costModels"]) { ledger.cost(from: start, to: end) { $0.hasPrefix("tie") } }
        same(["tokens"]) { ledger.tokens(from: start, to: end) }
        same(["totals"]) { ledger.allTime }
        for count in [0, 1, 2, 7, 400] {
            same(count > 0 ? ["recent"] : []) { ledger.recent(count, now: Self.now) }
            same([]) { ledger.total(overLast: count) }
            same(["cacheRates"]) { ledger.cacheHitRatesByModel(overLast: count) }
            same(["shares"]) { ledger.modelShares(overLast: count) }
            same(["topModel"]) { ledger.topModel(overLast: count) }
        }
        same(["cacheReading"]) { ledger.cacheReading(in: ledger.days) }
        same(["speeds"]) { ledger.outputSpeedsByModel(since: start) }
        same(["adding"]) { UsageLedger.adding([ledger, ledger]) }
        let window = Self.window(used: 0.5, length: 604_800, left: 3600)
        same(["budgetEstimate"]) {
            BudgetEstimator.estimate(for: window, ledger: ledger, observedAt: Self.now, now: Self.now)
        }
    }

    @Test func openCode() throws {
        let root = try Self.temporary()
        defer { try? FileManager.default.removeItem(at: root) }
        let file = root.appending(path: "opencode.db")
        let at = Int(Self.now.timeIntervalSince1970) * 1000
        let reply = #"{"role":"assistant","modelID":"priced","time":{"created":\#(at)},"tokens":{"total":0,"input":100,"output":10,"reasoning":5,"cache":{"write":20,"read":300}}}"#
        try Self.database(file, [
            "CREATE TABLE session (id TEXT, slug TEXT, directory TEXT, title TEXT)",
            "CREATE TABLE message (id TEXT, session_id TEXT, time_created INTEGER, time_updated INTEGER, data TEXT)",
            "INSERT INTO session VALUES ('s1','one','/tmp/fixture','Fixture')",
            "INSERT INTO message VALUES ('m1','s1',1,1,'\(reply)')",
            #"INSERT INTO message VALUES ('m2','s1',2,2,'{"role":"user"}')"#,
        ])
        same(["openCode"]) { OpenCodeStore.ledger(at: file, prices: Self.prices) }
    }

    @Test func otherStores() throws {
        let root = try Self.temporary()
        defer { try? FileManager.default.removeItem(at: root) }
        let at = Int(Self.now.timeIntervalSince1970)
        func write(_ text: String, _ path: String) throws {
            let file = root.appending(path: path)
            try FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
            try text.write(to: file, atomically: true, encoding: .utf8)
        }
        try write([at, at - 86_400].map {
            #"{"timestamp":\#($0),"message":{"payload":{"token_usage":{"input_other":100,"output":4,"input_cache_read":9,"input_cache_creation":2}}}}"#
        }.joined(separator: "\n"), "kimi/hash/session/wire.jsonl")
        try write(#"{"custom_title":"Fixture"}"#, "kimi/hash/session/state.json")
        try write([at, at - 86_400].map {
            #"{"timestamp":\#($0),"params":{"update":{"sessionUpdate":"turn_completed","usage":{"modelUsage":{"priced":{"inputTokens":100,"outputTokens":7}}}}}}"#
        }.joined(separator: "\n"), "grok/%2Ftmp%2Ffixture/01a0/updates.jsonl")
        let database = root.appending(path: "sessions.db")
        let reply = #"{"role":"assistant","message_id":"m1","metadata":{"generation_model":"priced","metrics":{"input_tokens":100,"output_tokens":10}}}"#
        try Self.database(database, [
            "CREATE TABLE sessions (id TEXT, working_directory TEXT, title TEXT)",
            "CREATE TABLE message_nodes (session_id TEXT, chat_message TEXT, created_at INTEGER)",
            "INSERT INTO sessions VALUES ('s1','/tmp/fixture','Fixture')",
            "INSERT INTO message_nodes VALUES ('s1','\(reply)',\(at))",
            "INSERT INTO message_nodes VALUES ('s1','\(reply)',\(at))",
        ])
        same(["kimiCLI"]) { KimiCLIStore.ledger(at: root.appending(path: "kimi"), prices: Self.prices) }
        same(["grok"]) { GrokStore.ledger(at: root.appending(path: "grok"), prices: Self.prices) }
        same(["devinCLI"]) { DevinCLIStore.ledger(at: database, prices: Self.prices) }
        // Stores reached through links, as a moved home folder is.
        func link(_ name: String, to target: String) throws -> URL {
            let at = root.appending(path: name)
            try FileManager.default.createSymbolicLink(at: at, withDestinationURL: root.appending(path: target))
            return at
        }
        let kimi = try link("kimi-link", to: "kimi"), grok = try link("grok-link", to: "grok")
        let all = try link("all-link", to: ".")
        for folder in [kimi, all.appending(path: "kimi")] {
            same(["kimiCLI"]) { KimiCLIStore.ledger(at: folder, prices: Self.prices) }
        }
        for folder in [grok, all.appending(path: "grok")] {
            same(["grok"]) { GrokStore.ledger(at: folder, prices: Self.prices) }
        }
    }

    @Test func pricedBuckets() {
        let key = UsageLedgerReader.slotKey(for: Self.now)
        let later = UsageLedgerReader.slotKey(for: Self.now.addingTimeInterval(86_400 * 2))
        let buckets = [key: ["priced": TokenTally(input: 1000, output: 10), "mystery": TokenTally(input: 3)],
                       later: ["tiered": TokenTally(input: 250_000).request(context: 250_000)]]
        same(["pricedLedger"]) {
            UsageLedgerReader.price(buckets, with: Self.prices,
                                    timings: [key: ["priced": ReplyTiming(outputTokens: 200, seconds: 4, replies: 1)]])
        }
    }

    /// A whole transcript scan, sessions included, through the reader.
    @Test func transcriptScan() async throws {
        let home = try Self.temporary()
        defer { try? FileManager.default.removeItem(at: home) }
        let project = home.appending(path: ".claude/projects/-tmp-fixture")
        try FileManager.default.createDirectory(at: project, withIntermediateDirectories: true)
        let rows = ["2026-09-20T10:00:00Z", "2026-09-21T11:00:00Z"].enumerated().map {
            #"{"type":"assistant","cwd":"/tmp/fixture","timestamp":"\#($0.element)","message":{"id":"m\#($0.offset)","model":"priced","usage":{"input_tokens":10,"output_tokens":200,"cache_read_input_tokens":5}}}"#
        }
        try #"{"type":"user","timestamp":"2026-09-20T09:59:00Z","message":{"role":"user","content":"Fixture question"}}"#
            .appending("\n" + rows.joined(separator: "\n") + "\n")
            .write(to: project.appending(path: "one.jsonl"), atomically: true, encoding: .utf8)
        func scan(_ rust: Bool, _ trace: RustTrace) async -> UsageLedger {
            await RustMode.$override.withValue(rust) {
                await RustMode.$trace.withValue(trace) {
                    await UsageLedgerReader(home: home, cacheDirectory: home.appending(path: "cache-\(rust)"))
                        .ledger(for: .claudeCode, prices: Self.prices)
                }
            }
        }
        let trace = RustTrace()
        let swift = await scan(false, RustTrace()), rust = await scan(true, trace)
        #expect(trace.names.isSuperset(of: ["pricedLedger", "transcriptSessions"]))
        #expect(swift.sessions.count == 1)
        #expect(Self.canon(rust) == Self.canon(swift))
    }

    // MARK: - Around the card

    private static func reading(
        _ account: AccountKey, _ windows: [UsageWindow], state: ProviderUsage.State = .live, balance: String? = nil
    ) -> ProviderUsage {
        ProviderUsage(account: account, windows: windows, observedAt: now.addingTimeInterval(-90), state: state,
                      plan: "Fixture", creditBalance: balance).recording(.endpoint)
    }

    @Test func reminders() {
        let account = AccountKey(.codex)
        for (used, left, state) in [(0.5, 4000.0, ProviderUsage.State.live), (1, 4000, .live), (0.5, -5, .live),
                                    (0.5, 4000, .stale)] {
            let reading = Self.reading(account, [Self.window(kind: .weekly, used: used, length: 604_800, left: left)],
                                       state: state)
            same(["weeklyDeadline"]) { ResetReminderRule.weeklyDeadline(in: reading, now: Self.now) }
        }
        for reason in [ProviderUsage.Unavailability.signedOut, .noPlan, .unreachable, .systemProxyOff, .rateLimited] {
            same(["dropsHeldWeekly"]) { ResetReminderRule.dropsHeldWeekly(reason) }
        }
        let credits = [CodexResetCredit(id: "a", expiresAt: Self.now.addingTimeInterval(1800)),
                       CodexResetCredit(id: "b", expiresAt: Self.now.addingTimeInterval(-1))]
        for age in [10.0, 90_000] {
            same(["creditDeadlines"]) {
                ResetReminderRule.creditDeadlines(credits, for: account,
                                                  readAt: Self.now.addingTimeInterval(-age), now: Self.now)
            }
        }
        let deadlines = [1800.0, 50_000, 200_000, -4].enumerated().map {
            ResetDeadline(account: account, subject: .creditExpiry(id: "\($0.offset)"),
                          at: Self.now.addingTimeInterval($0.element))
        }
        same(["resetReminders", "nextReminder"]) {
            var memory = ResetReminderMemory()
            var said: [String] = []
            for step in [0.0, 1, 40_000, 47_000, 120_000] {
                let now = Self.now.addingTimeInterval(step)
                said.append(Self.canon(memory.reminders(for: deadlines, now: now)))
                said.append(Self.canon(memory))
                said.append(Self.canon(memory.nextCheck(for: deadlines, now: now) as Any))
            }
            return said
        }
    }

    @Test func outages() throws {
        let page = try #require(StatusPage.of(.claudeCode))
        func list(_ states: [ServiceStatus.State]) -> [ServiceStatus.Component] {
            states.enumerated().map { .init(id: "c\($0.offset)", name: "n", state: $0.element) }
        }
        same(["outageChanges", "outageKeepOnly"]) {
            var memory = OutageMemory()
            var said: [String] = []
            for states in [[ServiceStatus.State.degraded, .operational, .fullOutage],
                           [.partialOutage, .degraded, .maintenance], [.degraded, .unrecognised, .operational],
                           [.operational]] {
                said.append(Self.canon(memory.changes(in: list(states), on: page)))
                said.append(Self.canon(memory))
            }
            memory.keepOnly([])
            said.append(Self.canon(memory))
            return said
        }
    }

    @Test(arguments: ["UTC", "America/New_York", "Asia/Kolkata", "Australia/Lord_Howe"])
    @MainActor func windowStarter(zone: String) throws {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = try #require(TimeZone(identifier: zone))
        // 2026-03-08 06:30 UTC: the morning the clocks move in New York.
        let base = Date(timeIntervalSince1970: 1_772_951_400)
        let weekly = UsageWindow(id: "w", kind: .weekly, scope: nil, usedFraction: 0, windowSeconds: 604_800,
                                 resetsAt: base.addingTimeInterval(600))
        let idle = UsageWindow(id: "w", kind: .weekly, scope: nil, usedFraction: 0, windowSeconds: 604_800,
                               resetsAt: nil)
        for hours in [PrimerHours(start: 2, end: 3), PrimerHours(start: 9, end: 18), PrimerHours(start: 22, end: 6),
                      PrimerHours(start: 5, end: 5)] {
            for step in [0.0, 1800, 7200, 43_200, 90_000] {
                same(["primerContains"]) { hours.contains(base.addingTimeInterval(step), calendar: calendar) }
                same(["primerNext"]) { hours.next(after: base.addingTimeInterval(step), calendar: calendar) }
                same(["primerIsDue"]) {
                    WindowPrimer.isDue(reset: base, current: weekly, now: base.addingTimeInterval(step),
                                       hours: hours, calendar: calendar)
                }
            }
            for outcome in [nil, WindowStarter.Outcome.sent, .failed] {
                same(["primerRecord", "primerNextStart", "primerDueByClock"]) {
                    var state = WindowPrimer.WindowState()
                    var said: [String] = []
                    for (window, step) in [(weekly, 0.0), (weekly, 30), (idle, 700), (idle, 800), (nil, 900),
                                           (weekly, 1000)] as [(UsageWindow?, Double)] {
                        let now = base.addingTimeInterval(step)
                        let last: WindowPrimer.Run? = outcome.map { (date: base.addingTimeInterval(20), outcome: $0) }
                        state.record(window, receivedAt: now, now: now, last: last)
                        said.append(Self.canon(state.reset as Any))
                        said.append(Self.canon(state.nextStart(last: last, now: now, hours: hours, calendar: calendar) as Any))
                        said.append(Self.canon(state.dueByClock(last: last, now: now.addingTimeInterval(4000),
                                                                hours: hours, calendar: calendar)))
                    }
                    return said
                }
            }
        }
        for (due, at) in [(true, nil), (false, nil), (false, base), (false, base.addingTimeInterval(-301))]
            as [(Bool, Date?)] {
            same(["primerNeedsFresh"]) { WindowPrimer.needsFreshReading(dueByClock: due, receivedAt: at, now: base) }
        }
        for provider in [Provider.claudeCode, .codex, .grok] {
            same(["primerEligible"]) {
                [weekly, Self.window(), Self.window(scope: "x")].map { WindowPrimer.eligible($0, of: provider) }
            }
        }
    }

    @Test func recapNotice() {
        for day in [0.0, 1, 2, 3, 15, 31, 365] {
            let now = Date(timeIntervalSince1970: 1_767_225_600 + day * 86_400)
            same(["recapCandidate"]) { RecapNoticeRule.candidate(now: now) }
        }
        same(["recapIdentifier"]) { RecapNoticeRule.identifier(for: .month(year: 2026, month: 9)) }
    }

    @Test func diagnostics() {
        let account = AccountKey(.claudeCode, slot: "fixture")
        let raw = Self.reading(account, [Self.window()], state: .unavailable(.rateLimited))
        let shown = Self.reading(account, [Self.window()], state: .stale)
        let diagnostic = ConnectionDiagnostic(raw: raw, displayed: shown, previous: nil, now: Self.now)
        for held in [diagnostic, nil] {
            same(["diagnosticReport"]) {
                ConnectionDiagnostic.report(account: account, preference: .automatic, displayed: shown,
                                            diagnostic: held, version: "1.0", now: Self.now)
            }
        }
        same(["redacted"]) {
            ResponseLog.redacted("""
            Bad key sk-proj-Ab3dEf6hIj9kLm2nOp5qRs8tUv1wXy4z, model claude-opus-4-6-20260101, \
            id 123e4567-e89b-12d3-a456-426614174000, hex \(String(repeating: "a1", count: 24)) \
            eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.abc
            """)
        }
        same(["isSecretName"]) {
            ["access_token", "Session", "input_tokens", "key", "monkey", "a_very_long_monkey", "plan", "OTP", "api-Key"]
                .map(ResponseLog.isSecretName)
        }
    }

    @Test func quotaCurve() async {
        let account = AccountKey(.claudeCode)
        let history = await MainActor.run { QuotaHistory(file: nil) }
        await MainActor.run {
            for (step, used, left) in [(0.0, 0.1, 900.0), (100, 0.2, 800), (1000, 0.05, 18_000), (1100, 0.3, 18_000),
                                       (90_000, 0.4, 100_000)] {
                let at = Self.now.addingTimeInterval(step - 100_000)
                let window = Self.window(used: used, left: at.addingTimeInterval(left).timeIntervalSince(Self.now))
                history.observe(ProviderUsage(account: account, windows: [window], observedAt: at, state: .live,
                                             plan: nil, creditBalance: nil), as: account, now: at, rust: false)
            }
            for span in QuotaCurveSpan.allCases {
                for now in [Self.now.addingTimeInterval(-10_000), Self.now.addingTimeInterval(80_000)] {
                    same(["quotaSeries"]) {
                        history.series(for: account, window: Self.window(used: 0.4, left: 0), span: span, now: now)
                    }
                }
            }
        }
    }

    @Test func jsonReport() throws {
        let codex = AccountKey(.codex), meshy = AccountKey(.meshy), claude = AccountKey(.claudeCode, slot: "two")
        var window = Self.window(used: 0.123456789)
        window.isExhausted = false
        var money = Self.reading(codex, [window, Self.window("s", kind: .spend, used: 1e-7)], balance: "Unlimited")
        money.metrics = [UsageMetric(id: "m", label: "a/b \"q\"", value: 3, unit: nil,
                                     history: [.init(at: Self.now, value: 0.5)])]
        let units = ProviderUsage(account: meshy, windows: [], observedAt: Self.now, state: .live, plan: nil,
                                  creditBalance: nil, unitBalance: .init(amount: 1234, unit: "credits", reserved: nil))
        let rail = AppSettings.StoredRail(accounts: [codex, meshy, claude], labels: [claude.id: "Two"],
                                          pinnedWindows: [codex.id: "s"])
        same(["usageReport"]) {
            UsageReport.encode(rail: rail, readings: [codex.id: money, meshy.id: units], generatedAt: Self.now)
                .map { String(decoding: $0, as: UTF8.self) }
        }
    }
}
