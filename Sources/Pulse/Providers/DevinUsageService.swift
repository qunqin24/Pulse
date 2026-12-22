// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import CryptoKit
import Foundation
import SQLite3

/// Devin's daily and weekly quota, read from the cache its own desktop app
/// keeps.
///
/// `Devin.app` is the former Windsurf editor (bundle id still
/// `com.exafunction.windsurf`, keys still `windsurf.*`). As a VS Code fork it
/// keeps global state in `User/globalStorage/state.vscdb`, a SQLite file, and
/// the plan it last read from the account is one row in it.
///
/// ```json
/// { "planName": "Pro", "billingStrategy": "quota",
///   "dailyRemainingPercent": 98, "weeklyRemainingPercent": 99,
///   "dailyResetAtUnix": 1789372800, "weeklyResetAtUnix": 1789891200,
///   "hideDailyQuota": false, "hideWeeklyQuota": false,
///   "remainingMessages": -1, "totalMessages": -1,
///   "overageBalanceMicros": 10000000 }
/// ```
///
/// Both percentages and the resets are stated by the provider, nothing is
/// inferred: `used = 100 − remaining`.
///
/// **Two shapes, because the plans differ.** A paid plan reports the two
/// percentages and sets the message counters to `-1`; a free one reports
/// `remainingMessages`/`totalMessages` instead (captured from
/// `state.vscdb.backup`). A message allowance has no window and no reset,
/// hence `UsageWindow.Kind.messages`.
///
/// ## What this route cannot do
///
/// **The row is written when the app launches, not while it runs.** Measured:
/// the file sat at 100% through a morning of use; the app was quit and
/// reopened at 09:20:01 and the row changed at 09:20:16. So this is a
/// snapshot of the last launch, reported with the launch as `observedAt`,
/// which puts "as of …" on the card. The launch time comes from the newest
/// directory under `logs/`, created once per run. It needs no credential,
/// network, keychain prompt or Full Disk Access.
///
/// ## The other route
///
/// `GET https://app.devin.ai/api/<org>/billing/quota/usage` is live; the
/// app's cache answers when there is no token, the endpoint when there is,
/// hence the route picker.
///
/// **The credential is read from the browser.** It is not in the app's own
/// storage (that authenticates through the Codeium extension against
/// `server.codeium.com`, a different credential). It is in a Chromium
/// browser's `localStorage` for `app.devin.ai`, which `ChromiumLocalStorage`
/// reads without a keychain prompt because it is not encrypted; one origin in
/// a 30 MB profile takes about 40 ms.
///
/// **Read on every fetch rather than saved**, so there is no second copy to go
/// stale. A pasted value still wins, for non-Chromium browsers; see
/// `Credential`.
struct DevinUsageService: Sendable {
    /// What the user pasted, which overrides the browser. Nil is not an error:
    /// the browser answers, failing that the app's cache.
    let enteredKey: String?
    /// The browser to read, or nil to try the default one and then the rest.
    let browser: BrowserCookies.Browser?

    /// Test seams, all nil in production, so the real route decision can run
    /// against a scratch store and a stub endpoint.
    let credential: Credential?
    let store: URL?
    let endpoint: (@Sendable (Credential) async -> ProviderUsage)?
    /// Injectable so fixtures with fixed reset times do not expire.
    let clock: @Sendable () -> Date
    /// False in tests, so a Mac signed in to Devin does not supply a credential
    /// to a test about having none.
    let searchesBrowser: Bool

    init(
        enteredKey: String? = nil,
        browser: BrowserCookies.Browser? = nil,
        credential: Credential? = nil,
        store: URL? = nil,
        endpoint: (@Sendable (Credential) async -> ProviderUsage)? = nil,
        clock: @escaping @Sendable () -> Date = { ProviderInputs.current.now() },
        searchesBrowser: Bool = true
    ) {
        self.enteredKey = enteredKey
        self.browser = browser
        self.credential = credential
        self.store = store
        self.endpoint = endpoint
        self.clock = clock
        self.searchesBrowser = searchesBrowser
    }

    /// Both names are checked because the product was renamed and an Electron
    /// app's support directory follows its product name. Newest wins.
    private static let supportDirectoryNames = ["Devin", "Windsurf"]

    /// Current name first. The second is from CodexBar's notes and never seen
    /// here; a name that changed once can change back.
    private static let planKeyPatterns = [
        "windsurf.reactSettings.cachedPlanInfoData%",
        "windsurf.settings.cachedPlanInfo%",
    ]

    func fetch(source: UsageSource) async -> ProviderUsage {
        // A pinned saved-plan route has no need to open browser storage.
        let credential: Credential? = source == .tooling ? nil : (
            self.credential
                ?? Credential(pasted: enteredKey)
                ?? (searchesBrowser ? Self.fromBrowser(browser)?.credential : nil)
        )
        return await Self.result(
            for: source,
            credential: credential,
            store: store,
            endpoint: endpoint,
            now: clock()
        )
    }

    /// **The endpoint is never crossed with the app's saved plan.** The saved
    /// row names no organization and the endpoint is scoped to one, so two
    /// readings can share a user id and still be different organizations'
    /// allowances. An endpoint failure is reported as it is; the saved plan
    /// answers only when there is no credential or the tooling route was chosen.
    ///
    /// Static and credential-explicit so routing can be tested without a
    /// browser or request.
    static func result(
        for source: UsageSource,
        credential: Credential?,
        store: URL?,
        endpoint: (@Sendable (Credential) async -> ProviderUsage)?,
        now: Date
    ) async -> ProviderUsage {
        let call = endpoint ?? Self.live
        switch source {
        case .endpoint:
            guard let credential else {
                return ProviderUsage.unavailable(.devin, reason: .apiKeyMissing).recording(.endpoint)
            }
            return Self.scoped(await call(credential), credential).recording(.endpoint)

        case .tooling:
            return appCache(store: store, now: now).recording(.appCache)

        case .automatic, .desktopApp, .apiKey, .browserSession, .savedLogin, .pulseSignIn:
            guard let credential else {
                return appCache(store: store, now: now).recording(.appCache)
            }
            // No fallback to the saved plan after a failure; see above.
            return Self.scoped(await call(credential), credential).recording(.endpoint)
        }
    }

    /// How long after launch the saved plan still counts as current; past it
    /// the figures are shown as a snapshot ("as of …").
    static let snapshotFreshFor: TimeInterval = 10 * 60

    /// **The row's key names a user, not an organization.** So this reading's
    /// scope is the app-cache route plus that user id and never matches an
    /// endpoint reading's scope.
    static func appCache(store: URL?, now: Date) -> ProviderUsage {
        guard let support = store ?? defaultSupportDirectory() else {
            return .unavailable(.devin, reason: .devinAppMissing)
        }
        let database = support.appending(path: "User/globalStorage/state.vscdb")
        guard let plan = Self.plan(in: database) else {
            return .unavailable(.devin, reason: .devinPlanUnread)
        }
        return reading(for: plan, launchedAt: lastLaunch(in: support), now: now)
    }

    /// Pure, so the age rules are testable without a file. Three things happen:
    ///
    /// - A window whose reset has passed is **dropped, not aged**: whatever it
    ///   said belongs to a window that no longer exists.
    /// - A snapshot with **no reliable stamp** — missing, in the future, or
    ///   past `UsageCache.maximumAge` — is not shown: the cache would stamp it
    ///   with the fetch's own clock, inventing a fresh reading. It reads as
    ///   `.devinPlanUnread`, neutral to the alert rules; opening the app
    ///   writes a new row.
    /// - A snapshot older than `snapshotFreshFor` is marked `.stale`, which is
    ///   what puts "as of …" on the card.
    static func reading(for plan: Plan, launchedAt: Date?, now: Date) -> ProviderUsage {
        guard let launchedAt, launchedAt <= now,
              now.timeIntervalSince(launchedAt) <= UsageCache.maximumAge else {
            return .unavailable(.devin, reason: .devinPlanUnread)
        }

        let windows = Self.windows(from: plan).filter { ($0.resetsAt ?? .distantFuture) > now }
        let balance = plan.overageBalance
        guard !windows.isEmpty || balance != nil else {
            return .unavailable(.devin, reason: .noLimitsReported)
        }

        var reading = ProviderUsage(
            account: AccountKey(.devin),
            windows: windows,
            observedAt: launchedAt,
            state: now.timeIntervalSince(launchedAt) <= snapshotFreshFor ? .live : .stale,
            plan: plan.planName,
            creditBalance: balance.map(Self.money)
        )
        // So the cache never lends these figures to another account's or
        // organization's failure.
        reading.sourceScope = UsageScope(route: .appCache, organization: nil, identity: plan.accountID)
        return reading
    }

    /// Read by `Provider` to decide whether a ring is worth offering: there is
    /// nothing to paste, so an install is the only evidence.
    static func isInstalled() -> Bool { defaultSupportDirectory() != nil }

    /// A Bearer token, and the organisation the quota path is scoped by.
    ///
    /// One field, because the store, settings row and "is it set" test are
    /// built around one string per provider (as with Volcengine's key pair).
    /// Separated by whitespace rather than a colon: a token may contain one
    /// and an organisation URL does.
    ///
    /// Accepted, in any combination:
    ///
    /// ```text
    /// eyJ… my-team
    /// Authorization: Bearer eyJ… org_1a2b3c
    /// eyJ… https://app.devin.ai/org/my-team/settings
    /// ```
    struct Credential: Equatable, Sendable {
        let token: String
        /// Normalised to the path segment, `org/<slug>` or `organizations/<id>`.
        /// Nil when nothing was given; the endpoint refuses that, with a
        /// reason separate from a missing token.
        let organization: String?
        /// The `userId` that `auth1_session` carries beside the token. It
        /// identifies endpoint readings only together with their organization.
        /// A pasted token and the older flat store name no user; their cache
        /// scope uses a credential fingerprint.
        let accountID: String?

        init?(pasted: String?) {
            var text = pasted?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
            guard !text.isEmpty else { return nil }

            // A whole header line, as copied out of a browser's network tab.
            if let colon = text.firstIndex(of: ":"),
               text[text.startIndex..<colon].lowercased() == "authorization" {
                text = String(text[text.index(after: colon)...])
                    .trimmingCharacters(in: .whitespacesAndNewlines)
            }
            if text.lowercased().hasPrefix("bearer ") {
                text = String(text.dropFirst(7)).trimmingCharacters(in: .whitespacesAndNewlines)
            }

            let parts = text.split(whereSeparator: \.isWhitespace).map(String.init)
            guard let token = parts.first, !token.isEmpty else { return nil }

            self.token = token
            organization = parts.dropFirst().first.flatMap(Self.normalize)
            // A pasted string asserts no account.
            accountID = nil
        }

        /// Nil unless **both** a token and an organisation are there: half a
        /// session would fire a request that can only fail and stop the search
        /// at a browser with nothing to offer.
        init?(storage: [String: String]) {
            guard let session = Self.session(in: storage),
                  let organization = Self.organization(in: storage),
                  let normalized = Self.normalize(organization)
            else { return nil }
            token = session.token
            accountID = session.userID
            self.organization = normalized
        }

        /// Token and user id from one object, not two searches that could
        /// return different accounts' halves.
        private static func session(in storage: [String: String]) -> (token: String, userID: String?)? {
            if let session = storage["auth1_session"], let found = auth1(in: session) { return found }
            if let flat = storage["devin_auth1_token"].flatMap(unquote), flat.count > 20 {
                return (flat, nil)
            }

            for value in storage.values.sorted() {
                if let found = auth1(in: value) { return found }
            }
            for value in storage.values.sorted() {
                guard let object = object(in: value),
                      let token = object["access_token"] as? String, token.count > 20
                else { continue }
                return (token, object["userId"] as? String)
            }
            return nil
        }

        private static func auth1(in value: String) -> (token: String, userID: String?)? {
            guard let object = object(in: value), let token = object["token"] as? String,
                  token.hasPrefix("auth1_"), token.count > 20
            else { return nil }
            return (token, object["userId"] as? String)
        }

        /// The key's suffix is the *external* slug and is often the string
        /// `null`, so the value is read, not the name.
        private static func organization(in storage: [String: String]) -> String? {
            let live = storage
                .filter { $0.key.hasPrefix("last-internal-org-for-external-org-v1-") }
                .sorted { $0.key < $1.key }
            for (_, value) in live {
                if let id = unquote(value), isInternalID(id) { return id }
            }

            if let flat = storage["devin_primary_org_id"].flatMap(unquote), !flat.isEmpty { return flat }

            // What pages fall back to when the "last used" note is missing; the
            // first is the one the UI opens.
            for (key, value) in storage.sorted(by: { $0.key < $1.key }) where key.hasPrefix("known-org-ids") {
                guard let ids = try? JSONSerialization.jsonObject(with: Data(value.utf8)) as? [String],
                      let first = ids.first(where: { isInternalID($0) })
                else { continue }
                return first
            }
            return nil
        }

        private static func object(in value: String) -> [String: Any]? {
            try? JSONSerialization.jsonObject(with: Data(value.utf8)) as? [String: Any]
        }

        /// A page may have stored a JSON string rather than a bare one.
        private static func unquote(_ value: String) -> String? {
            let trimmed = value.trimmingCharacters(in: .whitespacesAndNewlines)
            if let decoded = try? JSONDecoder().decode(String.self, from: Data(trimmed.utf8)) {
                return decoded.isEmpty ? nil : decoded
            }
            return trimmed.isEmpty ? nil : trimmed
        }

        /// Reduces a slug, `org_…` id or `app.devin.ai` URL to the API's path
        /// segment. The rules are CodexBar's (MIT), not measured live.
        static func normalize(_ raw: String) -> String? {
            var value = raw.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !value.isEmpty else { return nil }

            if let url = URL(string: value), let host = url.host()?.lowercased(),
               host == "devin.ai" || host.hasSuffix(".devin.ai") {
                let segments = url.path().split(separator: "/").map(String.init)
                if segments.count >= 2, segments[0] == "org" || segments[0] == "organizations" {
                    value = "\(segments[0])/\(segments[1])"
                }
            }

            value = value.trimmingCharacters(in: CharacterSet(charactersIn: "/"))
            guard !value.isEmpty else { return nil }
            if value.hasPrefix("org/") || value.hasPrefix("organizations/") { return value }
            // `org_` and `org-` are internal id prefixes; anything else is a slug.
            return isInternalID(value) ? "organizations/\(value)" : "org/\(value)"
        }

        static func isInternalID(_ value: String) -> Bool {
            value.hasPrefix("org_") || value.hasPrefix("org-")
        }

        /// Also sent as a header, which is how the service resolves an account
        /// with several organisations.
        var internalID: String? {
            guard let organization, organization.hasPrefix("organizations/") else { return nil }
            return String(organization.dropFirst("organizations/".count))
        }

        /// **The organization is part of the scope**: two sessions can share a
        /// user id and be different organizations' allowances. The identity is
        /// the session's user id, otherwise a hash of the pasted credential,
        /// **never the credential itself**.
        var endpointScope: UsageScope {
            let namedAccount = accountID.flatMap {
                $0.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? nil : $0
            }
            return UsageScope(
                route: .endpoint,
                organization: organization,
                identity: namedAccount ?? Self.fingerprint(of: token)
            )
        }

        private static func fingerprint(of value: String) -> String {
            SHA256.hash(data: Data(value.utf8))
                .map { String(format: "%02x", $0) }
                .joined()
        }

        /// The API is undocumented and CodexBar found this segment varies, so a
        /// 404 on one spelling is retried as the others, not reported as "no quota".
        var paths: [String] {
            guard let organization else { return [] }
            var paths = [organization]
            if let internalID { paths.insert(internalID, at: 0) }
            if organization.hasPrefix("org/") {
                let slug = String(organization.dropFirst(4))
                paths.append(slug)
                if Self.isInternalID(slug) { paths.append("organizations/\(slug)") }
            }
            var seen = Set<String>()
            return paths.filter { seen.insert($0).inserted }.map { "\($0)/billing/quota/usage" }
        }
    }

    /// Devin's session, out of a Chromium browser's `localStorage`. Two keys
    /// under `https://app.devin.ai` carry what the endpoint needs (read off
    /// this Mac):
    ///
    /// ```text
    /// auth1_session                                {"token":"auth1_…","userId":"user-…"}
    /// last-internal-org-for-external-org-v1-<slug> org-<32 hex>
    /// ```
    ///
    /// The organisation id is hyphenated here (`org-`), so
    /// `Credential.isInternalID` accepts both. `windsurf.com` is a fallback:
    /// the older storefront leaves `devin_auth1_token` and
    /// `devin_primary_org_id`, the same two values.
    static func fromBrowser(
        _ browser: BrowserCookies.Browser? = nil
    ) -> (credential: Credential, browser: BrowserCookies.Browser)? {
        let browsers = browser.map { [$0] } ?? BrowserCookies.defaultOnly(among: ChromiumLocalStorage.present())

        // Origin before browser, so a complete session in the second browser
        // beats half of one in the first: a site can leave a stale key behind
        // long after the value beside it has gone.
        for origin in ["https://app.devin.ai", "https://windsurf.com"] {
            for browser in browsers {
                for store in ChromiumLocalStorage.stores(browser) {
                    let values = ChromiumLocalStorage.entries(origin: origin, in: store)
                    if let credential = Credential(storage: values) { return (credential, browser) }
                }
            }
        }
        return nil
    }

    private static let host = "https://app.devin.ai"

    /// **Measured against a live account** and the app's cache at the same
    /// moment: the row said 98% and 99% *remaining* while this said 2% and 1%
    /// *used*. The path's shape is still second-hand, so each spelling is tried.
    static func live(_ credential: Credential) async -> ProviderUsage {
        guard !credential.paths.isEmpty else {
            return scoped(.unavailable(.devin, reason: .devinOrganizationMissing), credential)
        }

        var lastReason = ProviderUsage.Unavailability.unreachable
        for path in credential.paths {
            switch await get(path, credential) {
            case .reply(let data):
                guard let reply = Reply(json: data) else {
                    return scoped(.unavailable(.devin, reason: .unreadableReply), credential)
                }
                let windows = Self.windows(from: reply)
                guard !windows.isEmpty || reply.overageBalance != nil else {
                    return scoped(.unavailable(.devin, reason: .noLimitsReported), credential)
                }
                return scoped(ProviderUsage(
                    account: AccountKey(.devin),
                    windows: windows,
                    observedAt: ProviderInputs.current.now(),
                    state: .live,
                    // Only the reply's own plan name: the saved row names no
                    // organization, so borrowing its plan would be the same
                    // invention as borrowing its figures.
                    plan: reply.planName,
                    creditBalance: reply.overageBalance.map(money)
                ), credential)
            case .failed(let reason):
                // A refused token is refused at every spelling; only a missing
                // path is retried.
                guard reason == .serverError else {
                    return scoped(.unavailable(.devin, reason: reason), credential)
                }
                lastReason = reason
            }
        }
        return scoped(.unavailable(.devin, reason: lastReason), credential)
    }

    /// Applied to every return, failures included: a failure still has to say
    /// which scope it failed in.
    private static func scoped(_ usage: ProviderUsage, _ credential: Credential) -> ProviderUsage {
        var copy = usage
        copy.sourceScope = credential.endpointScope
        return copy
    }

    private enum Fetch {
        case reply(Data)
        case failed(ProviderUsage.Unavailability)
    }

    private static func get(_ path: String, _ credential: Credential) async -> Fetch {
        guard let url = URL(string: "\(host)/api/\(path)") else { return .failed(.unreadableReply) }

        var request = URLRequest(url: url)
        request.setValue("Bearer \(credential.token)", forHTTPHeaderField: "Authorization")
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        // Only the internal id works here, not a slug.
        if let internalID = credential.internalID {
            request.setValue(internalID, forHTTPHeaderField: "x-cog-org-id")
        }
        request.timeoutInterval = 15

        guard let (data, response) = try? await NetworkSession.shared.recordedData(for: request) else {
            return .failed(.unreachable)
        }

        return switch (response as? HTTPURLResponse)?.statusCode {
        case 200: .reply(data)
        case 401, 403: .failed(.apiKeyRefused)
        case 429: .failed(.rateLimited)
        default: .failed(.serverError)
        }
    }

    /// The live reply is **not** shaped like the cached row: it reports what
    /// has been **used**, in snake case. Measured, 232 bytes:
    ///
    /// ```json
    /// { "daily_percentage": 2, "weekly_percentage": 1,
    ///   "daily_reset_at": "2026-09-14T00:00:00-08:00",
    ///   "weekly_reset_at": "2026-09-20T00:00:00-08:00",
    ///   "hide_daily_quota": false, "has_quota_allocation": true,
    ///   "is_quota_plan": true, "overage_balance": 10 }
    /// ```
    ///
    /// **This captured reply names no plan**; the plan line stays absent unless
    /// the endpoint supplies one.
    ///
    /// CodexBar reads a value of 1 or less as a fraction and multiplies by 100.
    /// **Deliberately not copied**: a genuine 0.4% used would be drawn as 40%,
    /// a figure nobody reported, and the cached row is whole percentages.
    struct Reply: Equatable, Sendable {
        var planName: String?
        var dailyUsedPercent: Double?
        var weeklyUsedPercent: Double?
        var dailyResetAt: Date?
        var weeklyResetAt: Date?
        var hideDailyQuota = false
        var hideWeeklyQuota = false
        var overageBalance: Double?
        /// False on an account with no quota (legacy credit plan or lapsed);
        /// the percentages beside it are then not drawn.
        var hasQuotaAllocation = true

        init?(json data: Data) {
            guard let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else {
                return nil
            }
            planName = ["plan_name", "planName", "plan", "tier"]
                .lazy.compactMap { object[$0] as? String }.first.flatMap { $0.isEmpty ? nil : $0 }
            dailyUsedPercent = Plan.number(object["daily_percentage"])
            weeklyUsedPercent = Plan.number(object["weekly_percentage"])
            dailyResetAt = Self.date(object["daily_reset_at"])
            weeklyResetAt = Self.date(object["weekly_reset_at"])
            hideDailyQuota = object["hide_daily_quota"] as? Bool ?? false
            hideWeeklyQuota = object["hide_weekly_quota"] as? Bool ?? false
            // Absent means yes, so a field that stops being sent does not
            // silently empty the rings.
            hasQuotaAllocation = object["has_quota_allocation"] as? Bool ?? true
            overageBalance = Plan.number(object["overage_balance"])
                ?? Plan.number(object["overage_balance_cents"]).map { $0 / 100 }

            // Neither window nor money: something else is being read.
            guard dailyUsedPercent != nil || weeklyUsedPercent != nil || overageBalance != nil else {
                return nil
            }
        }

        /// ISO 8601, epoch seconds or milliseconds; all appear in CodexBar's notes.
        static func date(_ value: Any?) -> Date? {
            if let text = value as? String {
                if let date = ISO8601DateFormatter().date(from: text) { return date }
                return Double(text).flatMap(epoch)
            }
            return Plan.number(value).flatMap(epoch)
        }

        private static func epoch(_ number: Double) -> Date? {
            guard number > 0 else { return nil }
            return Date(timeIntervalSince1970: number > 10_000_000_000 ? number / 1000 : number)
        }
    }

    static func windows(from reply: Reply) -> [UsageWindow] {
        guard reply.hasQuotaAllocation else { return [] }

        var windows: [UsageWindow] = []

        if !reply.hideDailyQuota, let used = reply.dailyUsedPercent {
            windows.append(
                UsageWindow(
                    id: "devin-daily", kind: .daily, scope: nil,
                    usedFraction: min(max(used / 100, 0), 1),
                    windowSeconds: 86_400, resetsAt: reply.dailyResetAt
                )
            )
        }

        if !reply.hideWeeklyQuota, let used = reply.weeklyUsedPercent {
            windows.append(
                UsageWindow(
                    id: "devin-weekly", kind: .weekly, scope: nil,
                    usedFraction: min(max(used / 100, 0), 1),
                    windowSeconds: 604_800, resetsAt: reply.weeklyResetAt
                )
            )
        }

        return windows
    }

    private static func defaultSupportDirectory() -> URL? {
        let support = URL(fileURLWithPath: ProviderInputs.current.home()).appending(path: "Library/Application Support")
        let manager = FileManager.default

        return supportDirectoryNames
            .map { support.appending(path: $0) }
            .filter { manager.fileExists(atPath: $0.appending(path: "User/globalStorage/state.vscdb").path) }
            .max { (modified($0) ?? .distantPast) < (modified($1) ?? .distantPast) }
    }

    /// Taken from `logs/`, where each run creates a directory **named** for
    /// its start time (`20260914T092003`, local zone). The name, not the
    /// directory's date, because a log file created an hour in bumps the date
    /// and the card would under-report the reading's age. An unparseable name
    /// is ignored.
    ///
    /// **Not the database's modification date**, which every other key keeps
    /// current.
    private static func lastLaunch(in support: URL) -> Date? {
        let logs = support.appending(path: "logs")
        guard let entries = try? FileManager.default.contentsOfDirectory(
            at: logs, includingPropertiesForKeys: [.isDirectoryKey]
        ) else { return nil }

        return entries.compactMap { entry -> Date? in
            guard (try? entry.resourceValues(forKeys: [.isDirectoryKey]).isDirectory) == true else {
                return nil
            }
            return launchStamp(entry.lastPathComponent)
        }.max()
    }

    /// Local time with no zone on it, so the formatter gets this Mac's zone.
    static func launchStamp(_ name: String) -> Date? {
        guard name.count == 15 else { return nil }
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.timeZone = ProviderInputs.current.calendar().timeZone
        formatter.dateFormat = "yyyyMMdd'T'HHmmss"
        formatter.isLenient = false
        guard let date = formatter.date(from: name), formatter.string(from: date) == name else { return nil }
        return date
    }

    private static func modified(_ url: URL) -> Date? {
        try? url.resourceValues(forKeys: [.contentModificationDateKey]).contentModificationDate
    }

    /// Opened read-only and in place: the app may be running and its journal
    /// belongs to that process.
    ///
    /// Two signed-in accounts can leave two rows with nothing saying which is
    /// current; the one whose plan runs longest wins.
    static func plan(in file: URL) -> Plan? {
        var handle: OpaquePointer?
        guard sqlite3_open_v2(file.path, &handle, SQLITE_OPEN_READONLY, nil) == SQLITE_OK else {
            sqlite3_close(handle)
            return nil
        }
        defer { sqlite3_close(handle) }

        var found: [Plan] = []
        for pattern in planKeyPatterns {
            found += rows(handle, pattern).compactMap { row in
                Plan(json: row.value, accountID: Self.accountID(fromKey: row.key))
            }
            if !found.isEmpty { break }
        }

        return found.max { ($0.endTimestamp ?? 0) < ($1.endTimestamp ?? 0) }
    }

    /// The newer key ends `:user-<32 hex>`; the older one has no suffix and
    /// names no one.
    static func accountID(fromKey key: String) -> String? {
        guard let colon = key.lastIndex(of: ":") else { return nil }
        let suffix = String(key[key.index(after: colon)...])
        return suffix.isEmpty ? nil : suffix
    }

    private static func rows(_ handle: OpaquePointer?, _ pattern: String) -> [(key: String, value: Data)] {
        var statement: OpaquePointer?
        let sql = "SELECT key, value FROM ItemTable WHERE key LIKE ?"
        guard sqlite3_prepare_v2(handle, sql, -1, &statement, nil) == SQLITE_OK else { return [] }
        defer { sqlite3_finalize(statement) }

        let transient = unsafeBitCast(-1, to: sqlite3_destructor_type.self)
        sqlite3_bind_text(statement, 1, pattern, -1, transient)

        var values: [(key: String, value: Data)] = []
        while sqlite3_step(statement) == SQLITE_ROW {
            guard let key = sqlite3_column_text(statement, 0),
                  let bytes = sqlite3_column_text(statement, 1)
            else { continue }
            values.append((String(cString: key), Data(String(cString: bytes).utf8)))
        }
        return values
    }

    /// Every figure is optional: this is a client's own cache, and a field that
    /// stops being written should drop its window, not the whole reading.
    struct Plan: Equatable, Sendable {
        var planName: String?
        /// From the key's suffix; the JSON carries none. Nil for the older key.
        var accountID: String?
        var dailyRemainingPercent: Double?
        var weeklyRemainingPercent: Double?
        var dailyResetAtUnix: Double?
        var weeklyResetAtUnix: Double?
        var hideDailyQuota = false
        var hideWeeklyQuota = false
        var remainingMessages: Int?
        var totalMessages: Int?
        var overageBalanceMicros: Double?
        var endTimestamp: Double?

        var overageBalance: Double? { overageBalanceMicros.map { $0 / 1_000_000 } }

        init?(json data: Data, accountID: String? = nil) {
            guard let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else {
                return nil
            }
            planName = (object["planName"] as? String).flatMap { $0.isEmpty ? nil : $0 }
            self.accountID = accountID
            dailyRemainingPercent = Self.number(object["dailyRemainingPercent"])
            weeklyRemainingPercent = Self.number(object["weeklyRemainingPercent"])
            dailyResetAtUnix = Self.number(object["dailyResetAtUnix"])
            weeklyResetAtUnix = Self.number(object["weeklyResetAtUnix"])
            hideDailyQuota = object["hideDailyQuota"] as? Bool ?? false
            hideWeeklyQuota = object["hideWeeklyQuota"] as? Bool ?? false
            remainingMessages = Self.number(object["remainingMessages"]).map(Int.init)
            totalMessages = Self.number(object["totalMessages"]).map(Int.init)
            overageBalanceMicros = Self.number(object["overageBalanceMicros"])
            endTimestamp = Self.number(object["endTimestamp"])
        }

        /// Booleans are `NSNumber` too and `NSNumber(true).doubleValue` is 1,
        /// so they are rejected. Shared with `Reply`.
        static func number(_ value: Any?) -> Double? {
            guard let value = value as? NSNumber,
                  CFGetTypeID(value) != CFBooleanGetTypeID()
            else { return nil }
            let double = value.doubleValue
            return double.isFinite ? double : nil
        }
    }

    static func windows(from plan: Plan) -> [UsageWindow] {
        var windows: [UsageWindow] = []

        if !plan.hideDailyQuota,
           let window = window(
               id: "devin-daily", kind: .daily, seconds: 86_400,
               remainingPercent: plan.dailyRemainingPercent, resetAt: plan.dailyResetAtUnix
           ) {
            windows.append(window)
        }

        if !plan.hideWeeklyQuota,
           let window = window(
               id: "devin-weekly", kind: .weekly, seconds: 604_800,
               remainingPercent: plan.weeklyRemainingPercent, resetAt: plan.weeklyResetAtUnix
           ) {
            windows.append(window)
        }

        // A free plan's message pool. **`-1` means "not applicable"** on paid
        // plans, so anything below zero is absent rather than empty.
        if let total = plan.totalMessages, let remaining = plan.remainingMessages,
           total > 0, remaining >= 0 {
            windows.append(
                UsageWindow(
                    id: "devin-messages",
                    kind: .messages,
                    scope: nil,
                    usedFraction: min(max(Double(total - remaining) / Double(total), 0), 1),
                    // No window reported; the seconds only sort this after the
                    // timed ones.
                    windowSeconds: 2_592_000,
                    resetsAt: nil,
                    reportsLength: false
                )
            )
        }

        return windows
    }

    /// Nil, not a zeroed window, when the percentage is missing.
    private static func window(
        id: String,
        kind: UsageWindow.Kind,
        seconds: Int,
        remainingPercent: Double?,
        resetAt: Double?
    ) -> UsageWindow? {
        guard let remainingPercent else { return nil }
        return UsageWindow(
            id: id,
            kind: kind,
            scope: nil,
            usedFraction: min(max(1 - remainingPercent / 100, 0), 1),
            windowSeconds: seconds,
            resetsAt: resetAt.map { Date(timeIntervalSince1970: $0) }
        )
    }

    /// The field has no currency beside it; Devin bills in USD.
    private static func money(_ amount: Double) -> String {
        amount.formatted(Money.reportedStyle("USD"))
    }
}
