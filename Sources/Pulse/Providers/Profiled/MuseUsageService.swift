// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// Muse, Meta's personal agent (muse.ai): the plan's weekly allowance as
/// the share used, its reset, and any additional tokens bought or granted on
/// top, which never expire and sit outside the weekly allowance. This is the
/// consumer subscription, not Muse Code's.
///
/// **There is no usage API.** The figures come from the settings dialog's
/// Next.js server action, `fetchSubscriptionAction`, read with the muse.ai
/// browser session the user imports:
///
/// 1. The action's id changes on every deploy. It is found in the signed-in
///    page's script chunks — one of them names `fetchSubscriptionAction`
///    beside its id, either directly or in the lazy settings module a loader
///    chunk lists. Found once and kept for twelve hours; the page and chunks
///    are fetched again only when the id goes stale (the action answers 400,
///    404 or 409).
/// 2. `POST https://muse.ai/` with `Next-Action: <id>`, the session
///    cookie and same-origin `Sec-Fetch-*` headers — the read the settings
///    dialog itself makes. It changes nothing.
/// 3. The reply is React's line format: `n:{json}` per line, and the line
///    whose object carries `success` holds the subscription.
///
/// **No cookie of muse.ai's has a published name** that this read is known
/// to need, so the session is every cookie for the site but the analytics
/// ones (`wholeSession`), as WorkBuddy and Helmcode keep theirs. An imported
/// session is saved with each cookie's scope, and each request carries only
/// the cookies the browser would send to muse.ai — the static chunks are
/// asked for without any cookie at all.
///
/// The shapes are second-hand — taken from CodexBar's Muse provider and its
/// tests (MIT), not from a captured reply — and the fixtures in the tests
/// say so.
///
/// **What is left out, and why.** The reply reports a percentage, not raw
/// weekly token totals; the "tokens left" wording muse.ai puts beside it is
/// display text, not a denominator, so no amounts are derived from it. The
/// subscription's renewal date has no place on the card yet.
extension ProviderProfile {
    static let muse = ProviderProfile(
        displayName: "Muse",
        iconResource: "muse",
        credential: .sessionCookie(host: "muse.ai", cookies: ProviderProfile.wholeSession),
        accessDescription: { .localized("Uses a browser session you import in Settings. Importing may ask for browser Keychain access.") },
        spendingIsWatchedLocally: false,
        setupSlug: "muse",
        fetch: { await MuseUsageService.fetch($0) }
    )
}

enum MuseUsageService {
    static let origin = "https://muse.ai"
    static let home = URL(string: "https://muse.ai/")!

    /// The browser the request names. muse.ai answers 403 to server actions
    /// that do not look like same-origin browser fetches, so the headers are
    /// the ones CodexBar sends, this User-Agent included.
    static let userAgent =
        "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Safari/537.36"

    /// How long a found action id is trusted before the page is read again.
    static let actionLifetime: TimeInterval = 12 * 3_600
    /// At most this many of the page's chunks are opened looking for it, and
    /// at most this many of the settings module's.
    static let maximumPageChunks = 192
    static let maximumSettingsChunks = 32
    /// Chunks are fetched a few at a time, stopping once the action turns up.
    static let chunkBatch = 8
    /// The page chunks held while looking for the settings loader. Past this
    /// the search gives up rather than holding a whole site's scripts.
    static let maximumSearchedBytes = 12 * 1_024 * 1_024

    /// The action id, kept for the launch. One site, one id.
    actor ActionCache {
        private var id: String?
        private var foundAt: Date?

        func current(at now: Date) -> String? {
            guard let id, let foundAt, now.timeIntervalSince(foundAt) < MuseUsageService.actionLifetime
            else { return nil }
            return id
        }

        func remember(_ id: String?, at now: Date) {
            self.id = id
            foundAt = id == nil ? nil : now
        }
    }

    private static let cache = ActionCache()

    static func fetch(
        _ context: ProfileContext,
        session: URLSession? = nil,
        cache: ActionCache = Self.cache,
        now: Date = ProviderInputs.current.now()
    ) async -> ProviderUsage {
        guard let saved = context.trimmedCredential, let cookie = cookieHeader(saved)
        else { return context.unavailable(.sessionMissing) }

        var action: String
        var discovered = false
        if let cached = await cache.current(at: now) {
            action = cached
        } else {
            switch await discoverAction(cookie: cookie, session: session) {
            case .failure(let reason): return context.unavailable(reason)
            case .success(let found): action = found
            }
            discovered = true
        }

        var reply = await post(action: action, cookie: cookie, session: session)
        // A redeployed muse.ai answers a stale action with 400, 404 or 409.
        // Find the new id, once.
        if case .success(let answer) = reply, needsRediscovery(answer), !discovered {
            await cache.remember(nil, at: now)
            switch await discoverAction(cookie: cookie, session: session) {
            case .failure(let reason): return context.unavailable(reason)
            case .success(let found): action = found
            }
            discovered = true
            reply = await post(action: action, cookie: cookie, session: session)
        }

        switch reply {
        case .failure(let reason):
            return context.unavailable(reason)
        case .success(let answer):
            if isSignedOut(answer) { return context.unavailable(.sessionExpired) }
            // A fresh id refused the same way means the action changed
            // shape, not that the session is at fault.
            if needsRediscovery(answer) { return context.unavailable(.unreadableReply) }
            switch ProfileHTTP.classify(answer, refused: .sessionExpired) {
            case .failure(let reason):
                return context.unavailable(reason)
            case .success(let data):
                let usage = reading(from: data, context: context, now: now)
                // Only an id that just answered is kept.
                if usage.state == .live { await cache.remember(action, at: now) }
                return usage
            }
        }
    }

    /// The saved value as the header for muse.ai: an imported session's
    /// cookies that the browser would send there, or a pasted header with
    /// `Cookie:` taken off; either kept to the site's own cookies.
    static func cookieHeader(_ saved: String) -> String? {
        guard var header = ImportedSession.header(from: saved, for: home) else { return nil }
        // One plain line: it goes into a header.
        guard header.unicodeScalars.allSatisfy({ (32...126).contains($0.value) }) else { return nil }
        if header.lowercased().hasPrefix("cookie:") {
            header = String(header.dropFirst("cookie:".count)).trimmingCharacters(in: .whitespaces)
        }
        return ProviderProfile.keep(header, cookies: ProviderProfile.wholeSession)
    }

    private static func post(action: String, cookie: String, session: URLSession?)
        async -> Result<ProfileHTTP.Reply, ProviderUsage.Unavailability> {
        var request = URLRequest(url: home)
        request.httpMethod = "POST"
        request.httpBody = Data(#"[{"includeAgreement":true}]"#.utf8)
        request.setValue(cookie, forHTTPHeaderField: "Cookie")
        request.setValue("text/x-component", forHTTPHeaderField: "Accept")
        request.setValue(action, forHTTPHeaderField: "Next-Action")
        request.setValue(origin, forHTTPHeaderField: "Origin")
        request.setValue("same-origin", forHTTPHeaderField: "Sec-Fetch-Site")
        request.setValue("cors", forHTTPHeaderField: "Sec-Fetch-Mode")
        request.setValue("empty", forHTTPHeaderField: "Sec-Fetch-Dest")
        request.setValue("text/plain;charset=UTF-8", forHTTPHeaderField: "Content-Type")
        request.setValue(userAgent, forHTTPHeaderField: "User-Agent")
        request.timeoutInterval = 15
        return await ProfileHTTP.reply(for: request, session: session)
    }

    /// Whether muse.ai treated the session as signed out: refused, sent to
    /// the sign-in host, or answered with a page whose own state says so.
    static func isSignedOut(_ reply: ProfileHTTP.Reply) -> Bool {
        if reply.status == 401 || reply.status == 403 { return true }
        if reply.header("location")?.hasPrefix("https://auth.muse.ai/") == true { return true }
        let body = String(decoding: reply.data, as: UTF8.self)
            .replacingOccurrences(of: "\\\"", with: "\"")
        return body.contains(#""prelude":{"user":{"kind":"loggedOut""#)
    }

    /// A stale action id, as opposed to a refused session or a failing site.
    static func needsRediscovery(_ reply: ProfileHTTP.Reply) -> Bool {
        !isSignedOut(reply) && [400, 404, 409].contains(reply.status)
    }

    private static func discoverAction(cookie: String, session: URLSession?)
        async -> Result<String, ProviderUsage.Unavailability> {
        var request = URLRequest(url: home)
        request.setValue(cookie, forHTTPHeaderField: "Cookie")
        request.setValue("text/html", forHTTPHeaderField: "Accept")
        request.setValue(userAgent, forHTTPHeaderField: "User-Agent")
        request.timeoutInterval = 15

        let page: String
        switch await ProfileHTTP.reply(for: request, session: session) {
        case .failure(let reason):
            return .failure(reason)
        case .success(let reply):
            if isSignedOut(reply) { return .failure(.sessionExpired) }
            switch ProfileHTTP.classify(reply, refused: .sessionExpired) {
            case .failure(let reason): return .failure(reason)
            case .success(let data): page = String(decoding: data, as: UTF8.self)
            }
        }

        // Current deploys bundle the action into a page chunk. Earlier ones
        // kept it in the lazy settings module: an app chunk preloads that
        // through `.A(<module>).then(({…Settings…` and a loader row lists
        // the module's files.
        let paths = Array(chunkPaths(in: page).prefix(maximumPageChunks))
        var searched = ""
        var loader: String?
        for start in stride(from: 0, to: paths.count, by: chunkBatch) {
            let batch = await fetchChunks(Array(paths[start..<min(start + chunkBatch, paths.count)]),
                                          session: session)
            if let id = batch.lazy.compactMap(actionID(inChunk:)).first { return .success(id) }
            if loader != nil { continue }
            searched += batch.joined(separator: "\n")
            if searched.utf8.count > maximumSearchedBytes { return .failure(.unreadableReply) }
            loader = settingsLoader(in: searched)
        }

        let settingsPaths = loader.map { Array(chunkPaths(in: $0).prefix(maximumSettingsChunks)) } ?? []
        for start in stride(from: 0, to: settingsPaths.count, by: chunkBatch) {
            let batch = await fetchChunks(
                Array(settingsPaths[start..<min(start + chunkBatch, settingsPaths.count)]),
                session: session
            )
            if let id = batch.lazy.compactMap(actionID(inChunk:)).first { return .success(id) }
        }
        return .failure(.unreadableReply)
    }

    /// The site's public script chunks, asked for without the cookie. A
    /// chunk that does not answer is empty text, not a failed search.
    private static func fetchChunks(_ paths: [String], session: URLSession?) async -> [String] {
        await withTaskGroup(of: (Int, String).self) { group in
            for (index, path) in paths.enumerated() {
                group.addTask { (index, await chunkText(path, session: session)) }
            }
            var texts = [String](repeating: "", count: paths.count)
            for await (index, text) in group { texts[index] = text }
            return texts
        }
    }

    private static func chunkText(_ path: String, session: URLSession?) async -> String {
        guard let url = URL(string: origin + path) else { return "" }
        var request = URLRequest(url: url)
        request.setValue("*/*", forHTTPHeaderField: "Accept")
        request.setValue(userAgent, forHTTPHeaderField: "User-Agent")
        request.timeoutInterval = 5
        guard case .success(let reply) = await ProfileHTTP.reply(for: request, session: session),
              reply.status == 200
        else { return "" }
        return String(decoding: reply.data, as: UTF8.self)
    }

    /// The chunk paths a page or loader row names, each once, in order.
    static func chunkPaths(in text: String) -> [String] {
        let pattern = try! NSRegularExpression(pattern: #"static/(?:immutable/)?chunks/[\w~.-]+\.js"#)
        let source = text as NSString
        var paths: [String] = []
        for match in pattern.matches(in: text, range: NSRange(location: 0, length: source.length)) {
            let path = "/_next/" + source.substring(with: match.range)
            if !paths.contains(path) { paths.append(path) }
        }
        return paths
    }

    /// The id written just before `"fetchSubscriptionAction"` in a chunk:
    /// `createServerReference("<id>", …, "fetchSubscriptionAction")`. The
    /// sibling `fetchSubscriptionPlansAction` is a different action and its
    /// name does not match.
    static func actionID(inChunk script: String) -> String? {
        let pattern = try! NSRegularExpression(
            pattern: #""([0-9a-f]{40,})",[^"]{0,200}"fetchSubscriptionAction""#
        )
        let text = script as NSString
        guard let match = pattern.firstMatch(in: script, range: NSRange(location: 0, length: text.length))
        else { return nil }
        return text.substring(with: match.range(at: 1))
    }

    /// The loader row for the settings module, whose file list names the
    /// chunks to search next.
    static func settingsLoader(in text: String) -> String? {
        let preload = try! NSRegularExpression(pattern: #"\.A\((\d+)\)\.then\(\(\{[^}]*Settings"#)
        let source = text as NSString
        guard let match = preload.firstMatch(in: text, range: NSRange(location: 0, length: source.length))
        else { return nil }
        let module = source.substring(with: match.range(at: 1))
        let loader = try! NSRegularExpression(
            pattern: #"[,{\[]"# + module + #",\w+=>\{\w+\.v\(\w+=>Promise\.all\(\[([^\]]*)"#
        )
        guard let row = loader.firstMatch(in: text, range: NSRange(location: 0, length: source.length))
        else { return nil }
        return source.substring(with: row.range(at: 1))
    }

    static func reading(from data: Data, context: ProfileContext, now: Date = ProviderInputs.current.now())
        -> ProviderUsage {
        let body = String(decoding: data, as: UTF8.self)
        if isSignedOut(.init(data: data, status: 200)) {
            return context.unavailable(.sessionExpired)
        }

        // Each line is `id:payload`; the subscription is the object whose
        // `success` is true.
        var subscription: [String: Any]?
        for line in body.split(whereSeparator: \.isNewline) {
            guard let colon = line.firstIndex(of: ":"),
                  line[..<colon].allSatisfy({ $0.isHexDigit }),
                  let object = try? JSONSerialization.jsonObject(
                      with: Data(line[line.index(after: colon)...].utf8)
                  ) as? [String: Any],
                  object["success"] as? Bool == true
            else { continue }
            subscription = object["subscription"] as? [String: Any]
        }
        guard let subscription,
              let usage = subscription["usage"] as? [String: Any],
              let percentUsed = figure(usage["percentUsed"])
        else { return context.unavailable(.unreadableReply) }

        let fraction = min(max(percentUsed, 0), 100) / 100
        var windows = [UsageWindow(
            id: "muse.weekly",
            kind: .weekly,
            scope: nil,
            usedFraction: fraction,
            windowSeconds: 7 * 86_400,
            resetsAt: date(usage["resetsAt"]),
            // The week is the allowance's stated length, anchored per
            // account; the reset is the figure that matters.
            reportsLength: true,
            isExhausted: fraction >= 1
        )]

        // Additional tokens never expire and are spent only once the weekly
        // allowance is gone. muse.ai reports the balance in micro-dollars;
        // its own "tokens left" wording is preferred where it gives one.
        var balance: String?
        if let left = figure(subscription["topupBalance"]),
           let total = figure(subscription["topupTotal"]), total > 0, left >= 0 {
            windows.append(UsageWindow(
                id: "muse.topup",
                kind: .topUp,
                scope: nil,
                usedFraction: min(max((total - left) / total, 0), 1),
                // A sort key alone: no expiry, spent after the week's.
                windowSeconds: 30 * 86_400,
                resetsAt: nil,
                reportsLength: false,
                isExhausted: left <= 0
            ))
            // Only muse.ai's own "tokens left" wording, never the raw
            // label: a label like "75% used" is not a balance.
            balance = tokensLeft(subscription["topupRowValueLabel"] as? String)
                ?? (left / 1_000_000).formatted(Money.reportedStyle("USD"))
        }

        let plan = text((subscription["tier"] as? [String: Any])?["name"])
            ?? text(subscription["usageRowLabel"])
        return context.reading(windows, plan: plan, creditBalance: balance, at: now)
    }

    /// A figure the reply states as a number. Anything else is no figure.
    private static func figure(_ value: Any?) -> Double? {
        guard let number = value as? NSNumber, CFGetTypeID(number) != CFBooleanGetTypeID(),
              number.doubleValue.isFinite
        else { return nil }
        return number.doubleValue
    }

    /// A reset stated in Unix seconds, within a range a date can be.
    private static func date(_ value: Any?) -> Date? {
        guard let seconds = figure(value), seconds > 0, seconds < 4_102_444_800 else { return nil }
        return Date(timeIntervalSince1970: seconds)
    }

    private static func text(_ value: Any?) -> String? {
        guard let raw = value as? String else { return nil }
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? nil : trimmed
    }

    /// `0% used (1B tokens left)` → `1B tokens left`, as muse.ai words it.
    static func tokensLeft(_ label: String?) -> String? {
        guard let label else { return nil }
        let pattern = try! NSRegularExpression(pattern: #"\(([^()]+ tokens left)\)"#)
        let text = label as NSString
        guard let match = pattern.firstMatch(in: label, range: NSRange(location: 0, length: text.length))
        else { return nil }
        return text.substring(with: match.range(at: 1))
    }
}
