// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// The Volcengine Coding Plan, sold on Volcengine Ark.
///
/// Two routes, and unusually for Pulse neither is a browser session:
///
/// - **`arkcli`**, Volcengine's own CLI. `arkcli usage plan --format json`
///   answers with every plan the account is subscribed to — Coding and Agent,
///   personal and team — each with its five-hour, weekly and monthly windows.
///   Nothing to paste; it uses the login `arkcli auth login` already stored.
/// - **An access key pair**, signed against Volcengine's Top OpenAPI
///   (`GetCodingPlanUsage` and `GetAFPUsage`). For anyone who has keys but
///   doesn't run the CLI on this Mac.
///
/// `.automatic` prefers **configured keys over the CLI**, unlike every other
/// automatic in Pulse: `arkcli` carries an ambient SSO session that can be
/// signed in to a different account than the keys, and silently reporting the
/// wrong account's limits is worse than either answer. (The rule is
/// CodexBar's, MIT.)
///
/// **A third route was deliberately left out.** Ark returns
/// `x-ratelimit-remaining-requests` on a chat completion and CodexBar reads it
/// as a fallback, but reading it means *sending a completion*: every refresh
/// would spend quota, and a request-rate throttle is not the plan's quota.
///
/// **Not verified against a live account.** The response shapes are
/// second-hand from CodexBar's parser and tests, weaker evidence than any other
/// provider here, hence fixtures and specific failure copy. See
/// [Docs/providers/volcengine.md](../../Docs/providers/volcengine.md).
struct VolcengineUsageService: Sendable {
    /// Carries an `Unavailability` through a `Result` without making the shared
    /// enum an `Error`.
    struct Refusal: Error, Equatable {
        let reason: ProviderUsage.Unavailability
    }

    private let credentials: VolcengineSigner.Credentials?
    /// Told apart from nothing pasted: "fill this in" versus "what you filled
    /// in is wrong".
    private let hasUnreadableKey: Bool

    /// One string, `AccessKeyID:SecretAccessKey`, split on the *first* colon so
    /// a secret containing one survives.
    init(enteredKey: String?) {
        credentials = Self.credentials(from: enteredKey)
        let entered = enteredKey?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        hasUnreadableKey = credentials == nil && !entered.isEmpty
    }

    static func credentials(from entered: String?) -> VolcengineSigner.Credentials? {
        guard let entered = entered?.trimmingCharacters(in: .whitespacesAndNewlines), !entered.isEmpty,
              let separator = entered.firstIndex(of: ":")
        else { return nil }

        let id = String(entered[entered.startIndex..<separator]).trimmingCharacters(in: .whitespaces)
        let secret = String(entered[entered.index(after: separator)...]).trimmingCharacters(in: .whitespaces)
        guard !id.isEmpty, !secret.isEmpty else { return nil }

        return VolcengineSigner.Credentials(accessKeyID: id, secretAccessKey: secret)
    }

    func fetch(source: UsageSource) async -> ProviderUsage {
        switch source {
        case .endpoint:
            guard let credentials else {
                return ProviderUsage.unavailable(.volcengine, reason: hasUnreadableKey ? .apiKeyRefused : .apiKeyMissing)
                    .recording(.endpoint)
            }
            return await signed(credentials).recording(.endpoint)

        case .tooling:
            return await cli().recording(.arkCLI)

        case .automatic, .desktopApp, .apiKey, .browserSession, .savedLogin, .pulseSignIn:
            // A malformed pair is reported, not a reason to quietly use another
            // route and possibly another account.
            if credentials == nil, hasUnreadableKey {
                return ProviderUsage.unavailable(.volcengine, reason: .apiKeyRefused).recording(.endpoint)
            }
            guard let credentials else { return await cli().recording(.arkCLI) }

            let keyed = await signed(credentials).recording(.endpoint)
            // Wrong keys say so rather than fall through to a CLI that may be
            // another account, which would look like the keys working.
            if case .unavailable(.unreachable) = keyed.state {
                return await cli().recording(.arkCLI, after: keyed.attempts)
            }
            return keyed
        }
    }

    private func cli() async -> ProviderUsage {
        guard let binary = Self.locateArkcli() else {
            return .unavailable(.volcengine, reason: .volcengineCLIMissing)
        }

        let output: Data
        switch await Self.run(binary, ["usage", "plan", "--format", "json"]) {
        case .success(let data): output = data
        case .failure(let refusal): return .unavailable(.volcengine, reason: refusal.reason)
        }

        guard let reply = try? JSONDecoder().decode(ArkcliReply.self, from: output) else {
            return .unavailable(.volcengine, reason: .unreadableReply)
        }

        let windows = Self.windows(from: reply)
        guard !windows.isEmpty else { return .unavailable(.volcengine, reason: .noLimitsReported) }

        return ProviderUsage(
            account: AccountKey(.volcengine),
            windows: windows,
            observedAt: Self.observedAt(from: reply) ?? ProviderInputs.current.now(),
            state: .live,
            plan: nil,
            creditBalance: nil
        )
    }

    /// A GUI app inherits almost no `PATH` (as in `CodexAppServer.locateCodex`).
    /// `ARKCLI_PATH` first.
    static func locateArkcli() -> URL? {
        if let processes = ProviderInputs.current.processes { return processes.find("arkcli") }
        let home = ProviderInputs.current.home()
        var candidates: [String] = []

        if let override = ProcessInfo.processInfo.environment["ARKCLI_PATH"], !override.isEmpty {
            candidates.append(override)
        }
        if let path = ProcessInfo.processInfo.environment["PATH"] {
            candidates += path.split(separator: ":").map { "\($0)/arkcli" }
        }
        candidates += [
            "\(home)/.local/bin/arkcli",
            "/opt/homebrew/bin/arkcli",
            "/usr/local/bin/arkcli"
        ]

        return candidates
            .first { FileManager.default.isExecutableFile(atPath: $0) }
            .map { URL(fileURLWithPath: $0) }
    }

    /// Time and output limits for `arkcli`. The first failure mode below stops
    /// the refresh loop for *every* provider.
    private static let deadline: TimeInterval = 15
    private static let outputCeiling = 512 * 1024

    /// See `BoundedProcess`. Internal with the deadline a parameter, so a test
    /// can produce the two failures it survives (a child flooding stderr, one
    /// that never finishes), which reading the code does not reveal.
    static func run(
        _ binary: URL,
        _ arguments: [String],
        deadline: TimeInterval = deadline
    ) async -> Result<Data, Refusal> {
        switch await BoundedProcess.run(
            binary, arguments,
            environment: BoundedProcess.environment(leading: binary, over: BoundedProcess.inheritedEnvironment),
            deadline: deadline,
            outputCeiling: outputCeiling
        ) {
        case .success(let data): .success(data)
        case .failure(.couldNotStart): .failure(Refusal(reason: .volcengineCLIMissing))
        case .failure(.timedOut): .failure(Refusal(reason: .unreachable))
        case .failure(.exited(_, let problem)): .failure(Refusal(reason: Self.reason(forExitOf: problem)))
        }
    }

    /// **Read from stderr only, and matched on whole words.** Matching `"auth"`
    /// as a substring in stdout hit `authentication`, `authority` and `arkcli`'s
    /// help text (`auth` is a subcommand), so an `arkcli` too old or new for
    /// `usage plan --format json` printed usage and was reported as "not signed
    /// in", a remedy that changes nothing for ever.
    static func reason(forExitOf stderr: String) -> ProviderUsage.Unavailability {
        let phrases = ["not signed in", "not logged in", "unauthorized", "unauthenticated",
                       "auth login", "please login", "please log in", "login required",
                       "credentials expired", "token expired"]
        let text = stderr.lowercased()
        return phrases.contains(where: text.contains) ? .volcengineSignInRequired : .unreadableReply
    }

    private static let codingPlanURL = URL(
        string: "https://open.volcengineapi.com/?Action=GetCodingPlanUsage&Version=2024-01-01"
    )!
    /// AFP is "Agent Flow Points". The two actions are independent, so a
    /// missing Agent Plan must not lose the Coding Plan's windows.
    private static let agentPlanURL = URL(
        string: "https://open.volcengineapi.com/?Action=GetAFPUsage&Version=2024-01-01"
    )!

    private func signed(_ credentials: VolcengineSigner.Credentials) async -> ProviderUsage {
        async let coding = Self.ask(Self.codingPlanURL, credentials: credentials, decode: Self.codingWindows)
        async let agent = Self.ask(Self.agentPlanURL, credentials: credentials, decode: Self.agentWindows)

        let (codingResult, agentResult) = await (coding, agent)

        // Refusal on *both* is a refusal; on one plan the account does not
        // hold, it is not.
        if case .failure(let coding) = codingResult, case .failure(let agent) = agentResult {
            // **The more authoritative refusal wins**: `.unreachable` is what
            // `.automatic` falls through to the CLI on, so a wrong key could
            // be answered with another account's figures.
            let reasons = [coding.reason, agent.reason]
            let refused: ProviderUsage.Unavailability? = reasons.first {
                $0 == .apiKeyRefused || $0 == .rateLimited
            }
            return .unavailable(.volcengine, reason: refused ?? coding.reason)
        }

        let windows = ((try? codingResult.get()) ?? []) + ((try? agentResult.get()) ?? [])
        guard !windows.isEmpty else { return .unavailable(.volcengine, reason: .noLimitsReported) }

        return ProviderUsage(
            account: AccountKey(.volcengine),
            windows: windows,
            observedAt: ProviderInputs.current.now(),
            state: .live,
            plan: nil,
            creditBalance: nil
        )
    }

    private static func ask(
        _ url: URL,
        credentials: VolcengineSigner.Credentials,
        decode: @Sendable (Data) -> [UsageWindow]?
    ) async -> Result<[UsageWindow], Refusal> {
        let body = Data()
        var request = URLRequest(url: url)
        request.httpMethod = "GET"
        request.timeoutInterval = 12
        for (field, value) in VolcengineSigner.headers(
            method: "GET",
            url: url,
            body: body,
            contentType: "application/x-www-form-urlencoded; charset=utf-8",
            credentials: credentials,
            date: ProviderInputs.current.now()
        ) {
            request.setValue(value, forHTTPHeaderField: field)
        }

        guard let (data, response) = try? await NetworkSession.shared.recordedData(for: request) else {
            return .failure(Refusal(reason: .unreachable))
        }

        switch (response as? HTTPURLResponse)?.statusCode {
        case 200: break
        case 401, 403: return .failure(Refusal(reason: .apiKeyRefused))
        case 429: return .failure(Refusal(reason: .rateLimited))
        case 404: return .failure(Refusal(reason: .noLimitsReported))
        default: return .failure(Refusal(reason: .serverError))
        }

        guard let windows = decode(data) else { return .failure(Refusal(reason: .unreadableReply)) }
        return .success(windows)
    }
}

extension VolcengineUsageService {
    /// A bucket can fail on its own (an `error` and no `periods`), so `periods`
    /// is optional and a failed bucket is skipped, not the whole reply.
    struct ArkcliReply: Decodable {
        struct Item: Decodable {
            let product: String
            let subscribed: Bool?
            let periods: [Period]?
            let updatedAt: Double?

            enum CodingKeys: String, CodingKey {
                case product, subscribed, periods
                case updatedAt = "updated_at"
            }
        }

        struct Period: Decodable {
            let label: String
            /// **Used**, 0–100; no inversion, unlike Antigravity.
            let percent: Double
            let resetAt: Stamp?

            enum CodingKeys: String, CodingKey {
                case label, percent
                case resetAt = "reset_at"
            }
        }

        /// `reset_at` and `updated_at` have shipped as ISO strings and numbers
        /// in seconds and milliseconds. By magnitude: 1e11 seconds is the year
        /// 5138, 1e11 ms is 1973.
        enum Stamp: Decodable {
            case text(String)
            case number(Double)

            init(from decoder: any Decoder) throws {
                let container = try decoder.singleValueContainer()
                if let number = try? container.decode(Double.self) {
                    self = .number(number)
                } else {
                    self = .text(try container.decode(String.self))
                }
            }

            var date: Date? {
                switch self {
                case .text(let value):
                    let formatter = ISO8601DateFormatter()
                    formatter.formatOptions = [.withInternetDateTime]
                    return formatter.date(from: value)
                        ?? {
                            formatter.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
                            return formatter.date(from: value)
                        }()
                case .number(let value):
                    return Self.date(fromEpoch: value)
                }
            }

            static func date(fromEpoch value: Double) -> Date? {
                guard value > 0 else { return nil }
                return Date(timeIntervalSince1970: value >= 1e11 ? value / 1000 : value)
            }
        }

        let items: [Item]
    }

    /// The `scope` after a window's name ("Weekly limit · Coding Plan"); product
    /// names, never translated. An unrecognised product is dropped: with four
    /// possible plans, an unlabelled window is worse than none.
    static func planName(for product: String) -> String? {
        switch product.lowercased() {
        case "coding-plan": "Coding Plan"
        case "agent-plan": "Agent Plan"
        case "coding-plan-team": "Coding Plan · Team"
        case "agent-plan-team": "Agent Plan · Team"
        default: nil
        }
    }

    static func windows(from reply: ArkcliReply) -> [UsageWindow] {
        reply.items.flatMap { item -> [UsageWindow] in
            guard item.subscribed != false, let plan = planName(for: item.product) else { return [] }

            return (item.periods ?? [])
                .compactMap { period in
                    window(
                        id: "\(item.product.lowercased()).\(period.label.lowercased())",
                        label: period.label,
                        usedPercent: period.percent,
                        scope: plan,
                        resetsAt: period.resetAt?.date
                    )
                }
                .sorted { $0.windowSeconds < $1.windowSeconds }
        }
    }

    static func observedAt(from reply: ArkcliReply) -> Date? {
        reply.items
            .compactMap { $0.updatedAt.flatMap(ArkcliReply.Stamp.date(fromEpoch:)) }
            .max()
    }

    private struct CodingPlanReply: Decodable {
        struct Quota: Decodable {
            let level: String
            let percent: Double
            let resetTimestamp: Double?

            enum CodingKeys: String, CodingKey {
                case level = "Level"
                case percent = "Percent"
                case resetTimestamp = "ResetTimestamp"
            }
        }

        struct Payload: Decodable {
            let quotaUsage: [Quota]

            enum CodingKeys: String, CodingKey {
                case quotaUsage = "QuotaUsage"
            }

            init(from decoder: any Decoder) throws {
                let container = try decoder.container(keyedBy: CodingKeys.self)
                // A reclaimed or inactive plan has no `QuotaUsage`: nothing to
                // report, and must not fail the Agent Plan beside it.
                quotaUsage = try container.decodeIfPresent([Quota].self, forKey: .quotaUsage) ?? []
            }
        }

        let result: Payload

        enum CodingKeys: String, CodingKey {
            case result = "Result"
        }
    }

    /// Reports quota and used, not a percentage, and names windows in keys.
    private struct AgentPlanReply: Decodable {
        struct Window: Decodable {
            let quota: Double
            let used: Double
            let resetTime: Double?

            enum CodingKeys: String, CodingKey {
                case quota = "Quota"
                case used = "Used"
                case resetTime = "ResetTime"
            }
        }

        struct Payload: Decodable {
            let fiveHour: Window?
            let weekly: Window?
            let monthly: Window?

            enum CodingKeys: String, CodingKey {
                case fiveHour = "AFPFiveHour"
                case weekly = "AFPWeekly"
                case monthly = "AFPMonthly"
            }
        }

        let result: Payload

        enum CodingKeys: String, CodingKey {
            case result = "Result"
        }
    }

    static func codingWindows(_ data: Data) -> [UsageWindow]? {
        guard let reply = try? JSONDecoder().decode(CodingPlanReply.self, from: data) else { return nil }

        return reply.result.quotaUsage
            .compactMap { quota in
                window(
                    id: "coding-plan.\(quota.level.lowercased())",
                    label: quota.level,
                    usedPercent: quota.percent,
                    scope: "Coding Plan",
                    resetsAt: quota.resetTimestamp.flatMap(ArkcliReply.Stamp.date(fromEpoch:))
                )
            }
            .sorted { $0.windowSeconds < $1.windowSeconds }
    }

    static func agentWindows(_ data: Data) -> [UsageWindow]? {
        guard let reply = try? JSONDecoder().decode(AgentPlanReply.self, from: data) else { return nil }

        let named: [(label: String, window: AgentPlanReply.Window?)] = [
            ("5h", reply.result.fiveHour),
            ("weekly", reply.result.weekly),
            ("monthly", reply.result.monthly)
        ]

        return named.compactMap { entry -> UsageWindow? in
            // A zero quota is a plan without that window, not 100% used of nothing.
            guard let reported = entry.window, reported.quota > 0 else { return nil }

            return window(
                id: "agent-plan.\(entry.label)",
                label: entry.label,
                usedPercent: reported.used / reported.quota * 100,
                scope: "Agent Plan",
                resetsAt: reported.resetTime.flatMap(ArkcliReply.Stamp.date(fromEpoch:))
            )
        }
    }

    /// An unreadable label is **left out, not guessed** (as Antigravity's
    /// buckets). `reportsLength` is false for the monthly one on purpose: 30 is
    /// a sort key and dividing by it would draw a clock arc and forecast nobody
    /// reported. Five hours and a week are exact.
    static func window(
        id: String,
        label: String,
        usedPercent: Double,
        scope: String,
        resetsAt: Date?
    ) -> UsageWindow? {
        let kind: UsageWindow.Kind
        let seconds: Int
        var reportsLength = true

        switch label.lowercased() {
        case "5h", "5-hour", "five_hour", "session":
            (kind, seconds) = (.fiveHour, 5 * 3_600)
        case "weekly", "week":
            (kind, seconds) = (.weekly, 7 * 86_400)
        case "monthly", "month":
            (kind, seconds) = (.monthly, 30 * 86_400)
            reportsLength = false
        default:
            return nil
        }

        let used = min(max(usedPercent / 100, 0), 1)
        return UsageWindow(
            id: id,
            kind: kind,
            scope: scope,
            usedFraction: used,
            windowSeconds: seconds,
            resetsAt: resetsAt,
            reportsLength: reportsLength,
            // No blocked flag from Ark; its own figure reaching its ceiling is
            // the only honest signal.
            isExhausted: used >= 1
        )
    }
}
