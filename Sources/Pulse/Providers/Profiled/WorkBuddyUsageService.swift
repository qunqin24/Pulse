// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// WorkBuddy, Tencent's desktop work assistant: the month's credit allowance
/// and, inside it, the platform reward credits (平台奖励积分), with the soonest
/// day a reward grant still holding credits lapses.
///
/// **Two routes to the same endpoints.** While the desktop app runs, it makes
/// the calls itself with its own sign-in, over its local channel
/// (`WorkBuddyDesktop`); otherwise, or when the app is signed out, they are
/// made with the `www.workbuddy.cn` browser session the user imports. A
/// browser session left unused expires within a day or two (#135); the app's
/// sign-in does not. The endpoints are the ones the **Plans & usage** page
/// calls:
///
/// - `POST /billing/meter/get-user-resource-summary` with `{}` — the packages'
///   totals and remainders (`data.Packages[]`), the same allowance split by
///   origin (`data.CreditGroups[]`, of which only `Kind: "benefit"` is read)
///   and the plan's name.
/// - `POST /billing/meter/get-user-resource-paid-packages` and
///   `…-free-packages` — each grant's `CycleEndTime`. The paid listing's is
///   the subscription cycle, which is what refills the allowance; the free
///   listing holds the trial grant and the reward grants. Both are optional:
///   a listing that fails costs the reset or the expiry, never the figures.
///   Each is read to its last page (at most `maxPages`); one cut short counts
///   as failed. A paid listing that failed gives no reset at all — the trial
///   grant's end stands in only when the paid listing said there is no paid
///   cycle.
///   They refuse a request without the package codes (HTTP 400, code 10001),
///   so these are the WorkBuddy 5.6.2 client's, as CodexBar sends them, with
///   the BuddyOne VIP plan a later client added (as cc-switch sends it).
///
/// **The session is bound to the browser's User-Agent.** The same cookies
/// come back 401 under any other, an older Chrome included, so the request
/// carries the User-Agent of the browser the session was read from
/// (`BrowserUserAgent`), or the one pasted beneath the cookies. Chrome and
/// Edge also try the previous major version, which covers an update that is
/// installed and not yet restarted into.
///
/// **No cookie of WorkBuddy's has a published name**, so the session is
/// every cookie for the site but the analytics ones (`wholeSession`). An
/// imported one is saved with each cookie's scope (`ImportedSession`), and
/// each request carries only the cookies the browser would send to its URL —
/// never one another `workbuddy.cn` subdomain set.
///
/// The shapes are second-hand — taken from CodexBar's WorkBuddy plugin and
/// its tests (MIT), not from a captured reply — and the tests say so.
///
/// **An enterprise account's allowance is not in any of these** (#135): the
/// summary answers it with no packages. Its own route, asked through the app
/// only, is `POST /v2/billing/meter/get-enterprise-user-usage` with `{}`:
/// the account's share for the cycle (`limitNum`, `-1` for no limit), what
/// it has used (`credit`, the reverse of the summary's remainder) and the
/// cycle's end. It is asked when the login file says the account belongs to
/// an enterprise (`WorkBuddyDesktop.isEnterprise`), and after a summary with
/// nothing in it, in case the file could not say. cc-switch, opencodex and
/// workbuddy-manager read it the same way; no reply has been seen here.
///
/// **Left out:** the reserved (`CycleFrozenCapacity`) figure, which has no
/// place on the card; and the desktop app's own token, which is never read:
/// the app is asked instead. An enterprise account through the browser
/// session, whose request would need the enterprise's id in a header.
extension ProviderProfile {
    static let workBuddy = ProviderProfile(
        displayName: "WorkBuddy",
        iconResource: "workbuddy",
        credential: .sessionCookie(host: "workbuddy.cn", cookies: ProviderProfile.wholeSession),
        routes: [.desktopApp, .browserSession],
        accessDescription: {
            .localized("Asks the WorkBuddy app while it is open. Otherwise uses a browser session you import in Settings, which may ask for browser Keychain access.")
        },
        keySubtitle: {
            .localized("Optional while the WorkBuddy app is open and signed in. To paste by hand, put the same request's User-Agent after the Cookie. Stored encrypted on this Mac.")
        },
        sendsBrowserUserAgent: true,
        asksItsApp: true,
        setupSlug: "workbuddy",
        discoveryPaths: [".workbuddy"],
        fetch: { await WorkBuddyUsageService.fetch($0) }
    )
}

enum WorkBuddyUsageService {
    static let origin = "https://www.workbuddy.cn"
    static let summaryPath = "/billing/meter/get-user-resource-summary"
    static let paidPath = "/billing/meter/get-user-resource-paid-packages"
    static let freePath = "/billing/meter/get-user-resource-free-packages"
    static let enterprisePath = "/v2/billing/meter/get-enterprise-user-usage"

    /// The package codes the WorkBuddy client sends for its paid and free
    /// listings: 5.6.2's, and BuddyOne VIP (`code_043`) after them. A package
    /// added later is not in either, and its cycle is not considered for the
    /// reset.
    static let paidPackageCodes = [
        "TCACA_code_002_AkiJS3ZHF5", "TCACA_code_005_maRGyrHhw1", "TCACA_code_003_FAnt7lcmRT",
        "TCACA_code_023_4xbGhMrE6q", "TCACA_code_026_BaESVICNoi", "TCACA_code_027_0FCGVA6vSa",
        "TCACA_code_043_6oIkxT7Z0S", "TCACA_code_009_0XmEQc2xOf", "TCACA_code_038_OhvqZtiPKr",
        "TCACA_code_036_lupO5WgNdG",
    ]
    static let freePackageCodes = [
        "TCACA_code_001_PqouKr6QWV", "TCACA_code_008_cfWoLwvjU4", "TCACA_code_035_ArVxJcGDsm",
        "TCACA_code_006_DbXS0lrypC", "TCACA_code_039_KRcQj7wUat", "TCACA_code_040_mi9rCYg46x",
        "TCACA_code_007_nzdH5h4Nl0", "TCACA_code_028_NtpWi0jzXs", "TCACA_code_037_WxOD3MpI2o",
        "TCACA_code_029_6wCGEWquYy", "TCACA_code_030_BjSt89qTvr",
    ]
    /// The platform reward grants, all under one code in the free listing.
    static let rewardPackageCode = "TCACA_code_007_nzdH5h4Nl0"

    /// What Pulse holds for the account: the cookies, and the User-Agent when
    /// one was pasted beneath them.
    struct Credential: Equatable {
        /// The header for the summary's URL; for a pasted session, for every
        /// request.
        let cookie: String
        let userAgent: String?
        /// An imported session, whose header is built for each request.
        var session: ImportedSession? = nil

        /// The cookies to send with a request to `path`: the ones the
        /// browser would send there, but the analytics ones.
        func cookie(for path: String) -> String? {
            guard let session else { return cookie }
            return URL(string: origin + path).flatMap(session.header(for:)).flatMap {
                ProviderProfile.keep($0, cookies: ProviderProfile.wholeSession)
            }
        }
    }

    /// The saved value read back. An imported session is the cookies with
    /// their scope (`ImportedSession`); a pasted one may start with `Cookie:`
    /// and be followed by `User-Agent:` and the browser's — on the next line
    /// or on the same one, since the field holds one line. Every cookie but
    /// the analytics ones is kept, and a User-Agent that is not plain
    /// printable text is dropped: both go into headers.
    static func credential(from saved: String) -> Credential? {
        if ImportedSession.isStructured(saved) {
            guard let session = ImportedSession.decode(saved),
                  let cookie = Credential(cookie: "", userAgent: nil, session: session).cookie(for: summaryPath)
            else { return nil }
            return Credential(cookie: cookie, userAgent: nil, session: session)
        }
        var cookiePart = Substring(saved)
        var userAgent: String?
        if let marker = saved.range(of: "user-agent:", options: .caseInsensitive) {
            cookiePart = saved[..<marker.lowerBound]
            let value = saved[marker.upperBound...].trimmingCharacters(in: .whitespacesAndNewlines)
            if !value.isEmpty, value.unicodeScalars.allSatisfy({ (32...126).contains($0.value) }) {
                userAgent = value
            }
        }
        let cookie = cookiePart.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !cookie.isEmpty, let kept = ProviderProfile.keep(cookie, cookies: ProviderProfile.wholeSession)
        else { return nil }
        return Credential(cookie: kept, userAgent: userAgent)
    }

    /// Opens the desktop app's channel; replaced in tests.
    typealias Desktop = @Sendable () async -> Result<WorkBuddyDesktop.Connection, WorkBuddyDesktop.Failure>

    /// One billing call: a route's path and its JSON body in, the reply's
    /// `data` out.
    typealias Post = (_ path: String, _ body: [String: Any]) async -> Result<Data, ProviderUsage.Unavailability>

    /// **The desktop app first, the browser session after it.** The app
    /// answers with its own sign-in, which neither expires with a browser's
    /// cookies nor is bound to a User-Agent. A closed app is no failure and
    /// leaves no trace; a signed-out or failing one is kept as an attempt, and
    /// is the answer when there is no session to fall back on. A closed app
    /// with no session is `.localAppClosed`, which lets the last reading stand
    /// in, so a reader who only uses the app keeps it while the app is shut.
    ///
    /// **Pinned in Settings, only that route is asked**, and its failure is
    /// its own: `.desktopApp` never sends the session, and a closed app is
    /// `.localAppNotRunning`; `.browserSession` never connects to the app.
    static func fetch(
        _ context: ProfileContext,
        session: URLSession? = nil,
        userAgents: (BrowserCookies.Browser) -> [String] = { BrowserUserAgent.candidates(for: $0) },
        desktop: Desktop = { await WorkBuddyDesktop.open() },
        enterprise: @Sendable () -> Bool = { WorkBuddyDesktop.isEnterprise() },
        now: Date = ProviderInputs.current.now()
    ) async -> ProviderUsage {
        switch context.source {
        case .browserSession:
            guard let credential = context.trimmedCredential.flatMap(credential(from:)) else {
                return context.unavailable(.sessionMissing).recording(.webSession)
            }
            return await fetchWithSession(credential, context: context, session: session, userAgents: userAgents,
                                          now: now).recording(.webSession)
        case .desktopApp:
            let reason: ProviderUsage.Unavailability
            switch await fetchFromApp(desktop: desktop, enterprise: enterprise, context: context, now: now) {
            case .success(let usage): return usage.recording(.desktopSession)
            case .failure(.notRunning): reason = .localAppNotRunning
            case .failure(.notSignedIn): reason = .localLoginMissing
            case .failure(.failed(let failure)): reason = failure
            }
            return context.unavailable(reason).recording(.desktopSession)
        default:
            break
        }

        var attempts: [ConnectionDiagnostic.Attempt] = []
        var desktopReason: ProviderUsage.Unavailability?
        switch await fetchFromApp(desktop: desktop, enterprise: enterprise, context: context, now: now) {
        case .success(let usage):
            return usage.recording(.desktopSession)
        case .failure(.notRunning):
            break
        case .failure(.notSignedIn):
            desktopReason = .localLoginMissing
        case .failure(.failed(let reason)):
            desktopReason = reason
        }
        if let desktopReason { attempts.append(.init(route: .desktopSession, state: .unavailable(desktopReason))) }

        guard let credential = context.trimmedCredential.flatMap(credential(from:)) else {
            guard let desktopReason else { return context.unavailable(.localAppClosed) }
            var failure = context.unavailable(desktopReason)
            failure.attempts = attempts
            return failure
        }
        return await fetchWithSession(credential, context: context, session: session, userAgents: userAgents, now: now)
            .recording(.webSession, after: attempts)
    }

    /// The figures through the running app, or why not. A summary the app
    /// fetched but could not have answered is a failure here, so the session
    /// still gets its turn.
    private static func fetchFromApp(
        desktop: Desktop,
        enterprise: @Sendable () -> Bool,
        context: ProfileContext,
        now: Date
    ) async -> Result<ProviderUsage, WorkBuddyDesktop.Failure> {
        let connection: WorkBuddyDesktop.Connection
        switch await desktop() {
        case .failure(let failure): return .failure(failure)
        case .success(let value): connection = value
        }
        defer { connection.close() }
        let post: Post = { path, body in
            guard let encoded = try? JSONSerialization.data(withJSONObject: body, options: .sortedKeys) else {
                return .failure(.unreadableReply)
            }
            switch await connection.post(path, body: encoded) {
            case .success(let data): return answer(data)
            case .failure(.failed(let reason)): return .failure(reason)
            case .failure: return .failure(.sessionExpired)
            }
        }
        guard let encoded = try? JSONSerialization.data(withJSONObject: [String: Any]()) else {
            return .failure(.failed(.unreadableReply))
        }
        // An enterprise account's allowance has a route of its own; the
        // personal summary would answer it with nothing.
        if enterprise() {
            switch await connection.post(enterprisePath, body: encoded) {
            case .failure(let failure): return .failure(failure)
            case .success(let data):
                switch answer(data) {
                case .failure(let reason): return .failure(.failed(reason))
                case .success(let reply):
                    guard let figures = Enterprise.read(reply) else { return .failure(.failed(.unreadableReply)) }
                    return .success(reading(figures, context: context, now: now))
                }
            }
        }
        switch await connection.post(summaryPath, body: encoded) {
        case .failure(let failure):
            return .failure(failure)
        case .success(let data):
            switch answer(data) {
            case .failure(let reason): return .failure(.failed(reason))
            case .success(let summary):
                guard let figures = Summary.read(summary) else { return .failure(.failed(.unreadableReply)) }
                // Nothing in the summary may be an enterprise account the
                // login file did not name; its route says so or refuses.
                if figures.total <= 0, figures.rewards == nil,
                   case .success(let data) = await connection.post(enterprisePath, body: encoded),
                   case .success(let reply) = answer(data),
                   let team = Enterprise.read(reply) {
                    return .success(reading(team, context: context, now: now))
                }
                return .success(await reading(figures, post: post, context: context, now: now))
            }
        }
    }

    /// An enterprise account's share for the cycle.
    struct Enterprise: Equatable {
        /// Nil when the enterprise set no limit (`limitNum` -1).
        let limit: Double?
        let used: Double
        let cycleEnd: Date?

        /// Nil when the reply states no limit, or a figure is not one. Both
        /// spellings WorkBuddy's client reads are taken: `limitNum` and
        /// `credit`, `limit_num` and `used_num`.
        static func read(_ data: Data) -> Enterprise? {
            guard let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { return nil }
            func field(_ names: String...) -> Any? { names.lazy.compactMap { object[$0] }.first }
            let rawLimit: Double? = switch field("limitNum", "limit_num") {
            case let text as String: Double(text.trimmingCharacters(in: .whitespaces))
            case let number as NSNumber where CFGetTypeID(number) != CFBooleanGetTypeID(): number.doubleValue
            default: nil
            }
            guard let rawLimit, rawLimit.isFinite else { return nil }
            let usedField = field("credit", "used_num")
            let used = amount(usedField)
            // A used figure that is there and not a number is no reading.
            if usedField != nil, !(usedField is NSNull), used == nil { return nil }
            return Enterprise(
                limit: rawLimit < 0 ? nil : rawLimit,
                used: used ?? 0,
                cycleEnd: WorkBuddyUsageService.cycleEnd(field("cycleEndTime", "cycle_end_time") as? String)
            )
        }
    }

    /// The enterprise's share as one allowance, reset at the cycle's end. No
    /// limit, or a limit of nothing, draws no ring: a share of an unlimited
    /// allowance is no fraction.
    static func reading(_ figures: Enterprise, context: ProfileContext, now: Date = ProviderInputs.current.now()) -> ProviderUsage {
        guard let limit = figures.limit, limit > 0 else { return context.unavailable(.noLimitsReported) }
        let remaining = max(limit - figures.used, 0)
        var allowance = window(id: "workbuddy.enterprise", kind: .credits, total: limit, remaining: remaining,
                               resetsAt: figures.cycleEnd.flatMap { $0 > now ? $0 : nil }, exhausts: true)
        // Used as WorkBuddy states it, past the limit too.
        allowance.amounts = .init(used: figures.used, remaining: remaining, limit: limit)
        return context.reading([allowance], plan: nil, at: now)
    }

    private static func fetchWithSession(
        _ credential: Credential,
        context: ProfileContext,
        session: URLSession?,
        userAgents: (BrowserCookies.Browser) -> [String],
        now: Date
    ) async -> ProviderUsage {
        // A pasted User-Agent is the browser's own word and is the only one
        // tried. Otherwise the session's browser's, likeliest first; with
        // neither, the request goes as Pulse and the session is refused.
        let found = context.sessionBrowser.map(userAgents) ?? []
        let agents: [String?] = if let pasted = credential.userAgent { [pasted] } else if found.isEmpty { [nil] } else { found }

        var summary: Data?
        var agent: String?
        for candidate in agents {
            switch await post(summaryPath, body: [:], credential: credential, userAgent: candidate, session: session) {
            case .success(let data):
                summary = data
                agent = candidate
            case .failure(.sessionExpired):
                continue
            case .failure(let reason):
                return context.unavailable(reason)
            }
            break
        }
        guard let summary else { return context.unavailable(.sessionExpired) }
        guard let figures = Summary.read(summary) else { return context.unavailable(.unreadableReply) }
        let post: Post = { path, body in
            await self.post(path, body: body, credential: credential, userAgent: agent, session: session)
        }
        return await reading(figures, post: post, context: context, now: now)
    }

    /// The summary's figures, with the reset and the rewards' expiry from the
    /// listings, asked over whichever route answered the summary.
    private static func reading(
        _ figures: Summary,
        post: Post,
        context: ProfileContext,
        now: Date
    ) async -> ProviderUsage {
        // The free listing is worth asking only for what it can still tell:
        // the reset when the paid one said there is no paid cycle, or the
        // rewards' expiry.
        let paid = await listing(paidPath, codes: paidPackageCodes, post: post)
        let paidCycle = PaidCycle(paid, now: now)
        var free: [Grant]?
        if paidCycle == .none || figures.rewards != nil {
            free = await listing(freePath, codes: freePackageCodes, post: post)
        }
        let allowanceReset: Date? = switch paidCycle {
        case .resets(let at): at
        // Only a paid listing that answered, and answered with no paid cycle,
        // lets the trial grant's end stand for the allowance's reset.
        case .none: free.flatMap { reset(in: $0.filter { $0.packageCode != rewardPackageCode }, now: now) }
        // A paid listing that failed may hide the subscription's cycle; the
        // trial's end is not the plan's reset, so the allowance has none.
        case .unknown: nil
        }

        return reading(figures, reset: allowanceReset, rewardGrants: free ?? [], context: context, now: now)
    }

    enum PaidCycle: Equatable {
        /// The listing failed, was cut short, or holds a cycle whose end
        /// cannot be read.
        case unknown
        /// It answered whole, and no paid cycle is still running.
        case none
        /// The soonest paid cycle end still ahead.
        case resets(Date)

        init(_ grants: [Grant]?, now: Date) {
            guard let grants, !grants.contains(where: { $0.endsAt == nil }) else {
                self = .unknown
                return
            }
            self = WorkBuddyUsageService.reset(in: grants, now: now).map(PaidCycle.resets) ?? .none
        }
    }

    /// One of the billing calls, as the page makes it: JSON in, JSON out, from
    /// the site's own origin. A reply is only an answer when its `code` is 0.
    private static func post(
        _ path: String,
        body: [String: Any],
        credential: Credential,
        userAgent: String?,
        session: URLSession?
    ) async -> Result<Data, ProviderUsage.Unavailability> {
        // An imported session with nothing the browser would send here has
        // nothing to send.
        guard let cookie = credential.cookie(for: path) else { return .failure(.sessionMissing) }
        guard let url = URL(string: origin + path),
              let encoded = try? JSONSerialization.data(withJSONObject: body, options: .sortedKeys)
        else { return .failure(.unreadableReply) }
        var request = URLRequest(url: url)
        request.httpMethod = "POST"
        request.httpBody = encoded
        request.setValue(cookie, forHTTPHeaderField: "Cookie")
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        request.setValue(origin, forHTTPHeaderField: "Origin")
        request.setValue(origin + "/profile/plans-usage", forHTTPHeaderField: "Referer")
        if let userAgent { request.setValue(userAgent, forHTTPHeaderField: "User-Agent") }
        request.timeoutInterval = 15

        switch await ProfileHTTP.data(for: request, refused: .sessionExpired, session: session) {
        case .failure(let reason): return .failure(reason)
        case .success(let data): return answer(data)
        }
    }

    /// A reply's `data`, re-encoded, when it is an answer: `code` 0 and an
    /// object. The same over either route, since the app hands back the
    /// backend's body as it came.
    static func answer(_ data: Data) -> Result<Data, ProviderUsage.Unavailability> {
        guard let root = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else {
            return .failure(.unreadableReply)
        }
        // A refusal the service words itself: not a session problem
        // anyone has seen, and not a reply to read figures from.
        guard let code = root["code"] as? NSNumber, CFGetTypeID(code) != CFBooleanGetTypeID(),
              code.intValue == 0
        else {
            return .failure(.serverError)
        }
        // Every route answers with an object. Anything else (`null`, a
        // string, a list) is no reply, and is never handed to the
        // serializer: a top-level `NSNull` or string there raises an
        // Objective-C exception that `try?` does not catch.
        guard let inner = root["data"] as? [String: Any], JSONSerialization.isValidJSONObject(inner),
              let payload = try? JSONSerialization.data(withJSONObject: inner)
        else {
            return .failure(.unreadableReply)
        }
        return .success(payload)
    }

    static let pageSize = 100
    static let maxPages = 10

    /// One package listing's grants, every page of it, or nil when it could
    /// not be had whole: a page that fails, a listing that stops before its
    /// stated `TotalCount`, or one still going after `maxPages`. The soonest
    /// cycle end and the reward grants' expiry are read across the whole
    /// list, so a part of it could give a later date than the real one.
    private static func listing(_ path: String, codes: [String], post: Post) async -> [Grant]? {
        var grants: [Grant] = []
        var listed = 0
        for page in 1...maxPages {
            let body: [String: Any] = ["PageNumber": page, "PageSize": pageSize, "PackageCodes": codes,
                                       "Status": [0, 3]]
            guard case .success(let data) = await post(path, body),
                  let reply = Grant.page(data)
            else { return nil }
            grants += reply.grants
            listed += reply.listed
            if let total = reply.total {
                if listed >= total { return grants }
                if reply.listed == 0 { return nil }
            } else if reply.listed < pageSize {
                return grants
            }
        }
        return nil
    }

    struct Summary {
        let total: Double
        let remaining: Double
        /// The reward credits' total and remainder, when the summary splits
        /// them out and there are any.
        let rewards: (total: Double, remaining: Double)?
        let plan: String?

        /// Nil when the packages are not there or a credit package's figures
        /// cannot be read — a total that silently left one out would be
        /// smaller than the account's.
        static func read(_ data: Data) -> Summary? {
            guard let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
                  let packages = object["Packages"] as? [Any]
            else { return nil }
            var total = 0.0
            var remaining = 0.0
            for case let package as [String: Any] in packages where package["CapacityUnit"] as? String == "credits" {
                guard let size = amount(package["CycleTotalCapacity"]),
                      let left = amount(package["CycleRemainCapacity"])
                else { return nil }
                total += size
                remaining += left
            }

            // The split is optional: a group that cannot be read is left
            // out, and the allowance stands without it.
            var rewardTotal = 0.0
            var rewardRemaining = 0.0
            for case let group as [String: Any] in object["CreditGroups"] as? [Any] ?? []
            where group["Kind"] as? String == "benefit" && group["CapacityUnit"] as? String == "credits" {
                guard let size = amount(group["CycleTotalCapacity"]),
                      let left = amount(group["CycleRemainCapacity"])
                else { continue }
                rewardTotal += size
                rewardRemaining += left
            }

            let plan = (object["SubscriptionPackageName"] as? String)?.trimmingCharacters(in: .whitespaces)
            return Summary(
                total: total,
                remaining: remaining,
                rewards: rewardTotal > 0 ? (rewardTotal, rewardRemaining) : nil,
                plan: plan.flatMap { $0.isEmpty ? nil : $0 }
            )
        }
    }

    struct Grant: Equatable {
        let packageCode: String?
        let endsAt: Date?
        let remaining: Double?

        static func read(_ data: Data) -> [Grant]? { page(data)?.grants }

        /// One page of a listing: its credit grants, how many entries it
        /// listed in any unit, and the listing's `TotalCount` when stated.
        static func page(_ data: Data) -> (grants: [Grant], listed: Int, total: Int?)? {
            guard let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
                  let accounts = object["Accounts"] as? [Any]
            else { return nil }
            let grants = accounts.compactMap { item -> Grant? in
                guard let account = item as? [String: Any], account["CapacityUnit"] as? String == "credits"
                else { return nil }
                return Grant(
                    packageCode: account["PackageCode"] as? String,
                    endsAt: cycleEnd(account["CycleEndTime"] as? String),
                    remaining: amount(account["CycleCapacityRemain"])
                )
            }
            var total: Int?
            if let count = object["TotalCount"] as? NSNumber, CFGetTypeID(count) != CFBooleanGetTypeID(),
               count.doubleValue >= 0, count.doubleValue == count.doubleValue.rounded() {
                total = count.intValue
            }
            return (grants, accounts.count, total)
        }
    }

    private static func reset(in grants: [Grant], now: Date) -> Date? {
        grants.compactMap(\.endsAt).filter { $0 > now }.min()
    }

    static func reading(
        _ figures: Summary,
        reset: Date?,
        rewardGrants: [Grant],
        context: ProfileContext,
        now: Date = ProviderInputs.current.now()
    ) -> ProviderUsage {
        var windows: [UsageWindow] = []
        if figures.total > 0 {
            windows.append(window(id: "workbuddy.credits", kind: .credits, total: figures.total,
                                  remaining: figures.remaining, resetsAt: reset, exhausts: true))
        }
        if let rewards = figures.rewards {
            var part = window(id: "workbuddy.rewards", kind: .rewardCredits, total: rewards.total,
                              remaining: rewards.remaining, resetsAt: nil, exhausts: false)
            // Only the reward grants that still hold something: a spent one
            // stays listed until its cycle ends, and the page ignores it.
            let lapsing = rewardGrants.compactMap { grant -> (amount: Double, at: Date)? in
                guard grant.packageCode == rewardPackageCode, let at = grant.endsAt,
                      let left = grant.remaining, left > 0 else { return nil }
                return (left, at)
            }
            part.nextExpiry = UsageWindow.Expiry.soonest(of: lapsing, after: now)
            windows.append(part)
        }

        guard !windows.isEmpty else { return context.unavailable(.noLimitsReported) }
        return context.reading(windows, plan: figures.plan, at: now)
    }

    /// Used is the size less what is left, both as WorkBuddy states them; a
    /// remainder above the size (credits rolled over) is nothing used. Only
    /// the whole allowance can be spent: the rewards are a part of it, and
    /// none left there is not the account out of credits.
    private static func window(
        id: String,
        kind: UsageWindow.Kind,
        total: Double,
        remaining: Double,
        resetsAt: Date?,
        exhausts: Bool
    ) -> UsageWindow {
        var window = UsageWindow(
            id: id,
            kind: kind,
            scope: nil,
            usedFraction: max(total - remaining, 0) / total,
            // A month as a sort key: the cycle's length is not stated.
            windowSeconds: 30 * 86_400,
            resetsAt: resetsAt,
            reportsLength: false,
            isExhausted: exhausts && remaining <= 0,
            // WorkBuddy states what is left of both, so the verdict is its own
            // both ways: the rewards used up is not the account out of credits.
            reportsExhaustion: true
        )
        window.amounts = .init(used: max(total - remaining, 0), remaining: remaining, limit: total)
        return window
    }

    /// Figures arrive as decimal strings (`"500"`), sometimes as numbers.
    /// Anything negative or not a plain number is no figure.
    static func amount(_ value: Any?) -> Double? {
        let number: Double? = switch value {
        case let text as String:
            text.trimmingCharacters(in: .whitespaces).range(of: #"^\d+(\.\d+)?$"#, options: .regularExpression) != nil
                ? Double(text.trimmingCharacters(in: .whitespaces)) : nil
        case let value as NSNumber where CFGetTypeID(value) != CFBooleanGetTypeID():
            value.doubleValue
        default:
            nil
        }
        return number.flatMap { $0.isFinite && $0 >= 0 ? $0 : nil }
    }

    /// `2026-10-31 23:59:59`, which carries no zone: WorkBuddy's are China
    /// Standard Time. The cycle includes that second, and the page shows the
    /// allowance refilled one second after it.
    static func cycleEnd(_ text: String?) -> Date? {
        guard let text else { return nil }
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.timeZone = TimeZone(secondsFromGMT: 8 * 3_600)
        formatter.dateFormat = "yyyy-MM-dd HH:mm:ss"
        return formatter.date(from: text.trimmingCharacters(in: .whitespaces)).map { $0.addingTimeInterval(1) }
    }
}
