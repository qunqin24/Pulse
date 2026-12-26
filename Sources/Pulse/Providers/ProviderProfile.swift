// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// Everything a provider says about itself, in one value, for the providers
/// written after there were dozens of them.
///
/// **Why this exists.** The first twenty-five providers each answer twenty-odd
/// exhaustive `switch`es across the app (name, icon, credential, route, colour,
/// setup page, discovery, fetch), so adding fifty more would conflict in every
/// one of those files. A profiled provider keeps its case in each switch, but
/// the arm hands the question to its profile under `Providers/Profiled/`;
/// adding or changing one touches that file only.
///
/// Nothing here relaxes a rule: a profile states one of the credential kinds
/// the app already draws and guards (pasted key, browser session read on
/// request, key and server address, login saved by the provider's own tool).
struct ProviderProfile: Sendable {
    enum Credential: Sendable, Equatable {
        /// `optional` when the service can also find a login its own tool saved.
        case apiKey(optional: Bool)
        /// A browser session for `host`, read on Read and kept to the named
        /// cookies; the first name must be present for the session to count.
        /// `ProviderProfile.wholeSession` keeps every cookie but the analytics
        /// ones (`QoderCookie.analytics`), for a session cookie nobody has
        /// named. No names keeps nothing, so only a pasted header works
        /// (TypeSafe). With `sites`, this is the first site's.
        case sessionCookie(host: String, cookies: [String])
        /// A sign-in in a Chromium browser's `localStorage` (the reader Devin
        /// uses). Every named key must be there; they are stored as one JSON
        /// object, which `context.credential` holds. Nothing else is kept.
        case browserStorage(origin: String, keys: [String])
        /// The key goes nowhere but that address.
        case keyAndAddress
        case localLogin
    }

    /// For a service on more than one host, each its own sign-in, read from and
    /// sent only to its host. Chosen in Settings; the first is the default.
    struct Site: Sendable, Equatable, Identifiable {
        let id: String
        let name: String
        let host: String
        let signIn: String
        let cookies: [String]

        /// Where this site's session is kept (`APIKeyStore`). **Every site has
        /// its own, the first included**: with one shared entry a switch had to
        /// delete the old session first, and a store readable but not writable
        /// kept it, sending one tenant's cookie to the other. The provider's
        /// own entry is never read for a provider with sites.
        var keySlot: String { id }
    }

    let displayName: String
    /// Decides where it is listed and which rail it rides. See `Provider.Billing`.
    var billing: Provider.Billing = .subscription
    let iconResource: String
    /// `0xRRGGBB`, for the mark in its ring only, never the ring (whose colour
    /// means usage). Nil for a black-and-white mark.
    var brandColour: UInt32? = nil
    let credential: Credential
    /// Explicit choices, in the provider's fallback order. Automatic is
    /// always offered first. An optional key already implies a saved login.
    var routes: [UsageSource] = []
    var sourceOptions: [UsageSource] {
        if credential == .apiKey(optional: true) { return [.automatic, .apiKey, .savedLogin] }
        return [.automatic] + routes
    }
    /// Shown before the provider is switched on: what is read and from where.
    let accessDescription: @Sendable () -> String
    var keySubtitle: (@Sendable () -> String)? = nil
    var soleRoute: (@Sendable () -> (name: String, note: String))? = nil
    var reportsSpendableBalance = false
    /// Display of the provider's own non-monetary unit, including offline.
    var formatUnitBalance: (@Sendable (ProviderUsage.UnitBalance) -> String)? = nil
    /// See `Provider.spendingIsWatchedLocally`. False for anything spent on
    /// somebody else's servers where nothing on this Mac moves.
    var spendingIsWatchedLocally = true
    /// A key alone cannot identify a gateway deployment.
    var requiresScopeMatch: Bool { credential == .keyAndAddress }
    /// A full-remainder expiry without grouped lots is the whole window's
    /// invalidation time, not merely the earliest expiry in a pooled balance.
    var expiresWholeBuckets = false
    /// The hosts a `sessionCookie` provider's account can be on, when there
    /// is more than one. Empty for every provider with one host.
    var sites: [Site] = []
    /// Whether the service turns a session away unless it comes with the
    /// User-Agent of the browser it was signed in with, so the fetch is told
    /// which browser that is (`ProfileContext.sessionBrowser`).
    var sendsBrowserUserAgent = false
    /// Whether the service's own desktop app is asked first while it runs,
    /// so the credential is a second way in and an account without one
    /// still waits for the first fetch rather than asking for it.
    var asksItsApp = false
    /// `Docs/setup/<slug>.md`, whose page on the website the in-app Setup help link opens.
    let setupSlug: String
    /// Presence-only hints for the chooser, relative to the home folder
    /// unless absolute. Never read, only checked for existence.
    var discoveryPaths: [String] = []
    /// Runs off the main actor; must never throw, and returns `.unavailable`
    /// with a reason from the shared set.
    let fetch: @Sendable (ProfileContext) async -> ProviderUsage
}

/// What the store hands a profiled provider's fetch: the provider, whatever
/// Pulse holds for it, and the settings that can change what it asks.
struct ProfileContext: Sendable {
    let provider: Provider
    let credential: String?
    let serverAddress: String?
    var site: ProviderProfile.Site? = nil
    /// For a provider that `sendsBrowserUserAgent`: the browser the saved
    /// session came from (`sessionBrowser(saved:chosen:fallback:)`).
    var sessionBrowser: BrowserCookies.Browser? = nil
    var source: UsageSource = .automatic

    var pastedForRoute: String? { source == .savedLogin ? nil : trimmedCredential }
    /// Whether a login the provider's own tool saved may stand in for a
    /// pasted key: not when the route is pinned to the key.
    var allowsSavedLogin: Bool { source != .apiKey }
    /// What is missing when neither was there: the saved login, if that was
    /// the route asked for, else the key.
    var missingCredential: ProviderUsage.Unavailability {
        source == .savedLogin ? .localLoginMissing : .apiKeyMissing
    }

    var account: AccountKey { AccountKey(provider) }

    /// The browser an imported session was read from, so changing the default
    /// later does not send Chrome's cookies as Safari. A pasted or older
    /// session has none and gets the browser a read would use now (`fallback`,
    /// asked only then).
    static func sessionBrowser(
        saved: String?,
        chosen: BrowserCookies.Browser?,
        fallback: () -> BrowserCookies.Browser?
    ) -> BrowserCookies.Browser? {
        ImportedSession.decode(saved)?.source ?? chosen ?? fallback()
    }

    /// Keeps account and reason together so no provider files a failure under another.
    func unavailable(_ reason: ProviderUsage.Unavailability) -> ProviderUsage {
        .unavailable(account, reason: reason)
    }
}

extension ProviderProfile {
    /// Has a space and brackets, so it cannot collide with a real cookie name.
    static let wholeSession = ["(whole session)"]

    /// Nothing at all if the first name is missing; what is not kept never
    /// leaves the process.
    ///
    /// A trailing `*` is a prefix, for a session cookie with its own suffix
    /// (Mistral's `ory_session_` plus the deployment id); `*` alone would keep
    /// every cookie for the host, so something must follow.
    ///
    /// Names joined with `|` are alternatives; in the first entry any one is
    /// enough, and every one present is kept.
    static func keep(_ header: String, cookies names: [String]) -> String? {
        if names == wholeSession { return try? QoderCookie.normalize(header) }
        guard let first = names.first else { return nil }
        let required = first.split(separator: "|").map(String.init)
        let patterns = names.flatMap { $0.split(separator: "|").map(String.init) }
        func matches(_ name: String, _ pattern: String) -> Bool {
            guard pattern.hasSuffix("*") else { return name == pattern }
            let prefix = String(pattern.dropLast())
            return !prefix.isEmpty && name.hasPrefix(prefix) && name.count > prefix.count
        }
        let pairs = header.split(separator: ";").compactMap { part -> (String, String)? in
            let trimmed = part.trimmingCharacters(in: .whitespaces)
            guard let equals = trimmed.firstIndex(of: "=") else { return nil }
            let name = String(trimmed[..<equals])
            let value = String(trimmed[trimmed.index(after: equals)...])
            return patterns.contains(where: { matches(name, $0) }) && !value.isEmpty ? (name, value) : nil
        }
        guard pairs.contains(where: { pair in required.contains { matches(pair.0, $0) } }) else { return nil }
        var seen: Set<String> = []
        return pairs.filter { seen.insert($0.0).inserted }
            .map { "\($0.0)=\($0.1)" }
            .joined(separator: "; ")
    }
}

extension ProviderProfile {
    /// Nil unless every named value is there; JSON-encoded (quoted) values are
    /// unwrapped.
    static func storageCredential(from values: [String: String], keys: [String]) -> String? {
        var picked: [String: String] = [:]
        for key in keys {
            guard let raw = values[key]?.trimmingCharacters(in: .whitespacesAndNewlines), !raw.isEmpty else { return nil }
            let unwrapped = (try? JSONSerialization.jsonObject(with: Data(raw.utf8), options: .fragmentsAllowed)) as? String
            picked[key] = unwrapped ?? raw
        }
        guard let data = try? JSONSerialization.data(withJSONObject: picked, options: .sortedKeys) else { return nil }
        return String(data: data, encoding: .utf8)
    }
}

/// So a request can fail with the reason itself: `Result<Data, Unavailability>`.
extension ProviderUsage.Unavailability: Error {}

/// One request, and what its status means, for the profiled providers.
///
/// Written once so a refused key reads as a refused key everywhere, and no
/// provider quietly treats a 500 as "no limits".
enum ProfileHTTP {
    struct Reply: Sendable {
        let data: Data
        let status: Int
        /// Names lowercased; for a provider whose answer is a header (SiliconFlow
        /// China's `x-subject-id`).
        var headers: [String: String] = [:]

        func header(_ name: String) -> String? { headers[name.lowercased()] }
    }

    /// `refused` is what a 401 or 403 means for this credential kind.
    static func data(
        for request: URLRequest,
        refused: ProviderUsage.Unavailability = .apiKeyRefused,
        session: URLSession? = nil
    ) async -> Result<Data, ProviderUsage.Unavailability> {
        switch await reply(for: request, session: session) {
        case .failure(let reason): return .failure(reason)
        case .success(let reply): return classify(reply, refused: refused)
        }
    }

    /// Separate so tests can pin a mapping without a network.
    static func classify(_ reply: Reply, refused: ProviderUsage.Unavailability = .apiKeyRefused)
        -> Result<Data, ProviderUsage.Unavailability> {
        switch reply.status {
        case 200..<300: .success(reply.data)
        // Redirects are not followed (see `reply`) and here go to sign-in.
        case 300..<400, 401, 403: .failure(refused)
        case 429: .failure(.rateLimited)
        default: .failure(.serverError)
        }
    }

    /// For a provider whose failures carry meaning in the body.
    ///
    /// **Redirects are not followed**: a hand-set key or cookie header would
    /// travel to whatever host a redirect names. The 3xx comes back and
    /// `classify` reads it as the credential being turned away.
    static func reply(
        for request: URLRequest,
        session: URLSession? = nil
    ) async -> Result<Reply, ProviderUsage.Unavailability> {
        guard let (data, response) = try? await (session ?? NetworkSession.shared)
                .recordedData(for: request, delegate: NoRedirects()),
              let http = response as? HTTPURLResponse
        else { return .failure(.unreachable) }
        var headers: [String: String] = [:]
        for case let (name as String, value as String) in http.allHeaderFields {
            headers[name.lowercased()] = value
        }
        return .success(Reply(data: data, status: http.statusCode, headers: headers))
    }

    static func bearer(_ url: URL, token: String) -> URLRequest {
        var request = URLRequest(url: url)
        request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        request.timeoutInterval = 15
        return request
    }

    static func date(_ text: String?) -> Date? {
        guard let text, !text.isEmpty else { return nil }
        let plain = ISO8601DateFormatter()
        if let date = plain.date(from: text) { return date }
        let fractional = ISO8601DateFormatter()
        fractional.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        return fractional.date(from: text)
    }
}

extension ProfileContext {
    var trimmedCredential: String? {
        credential.map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }.flatMap { $0.isEmpty ? nil : $0 }
    }

    func reading(
        _ windows: [UsageWindow],
        plan: String? = nil,
        creditBalance: String? = nil,
        unitBalance: ProviderUsage.UnitBalance? = nil,
        creditRemaining: ProviderUsage.CreditAmount? = nil,
        at now: Date = ProviderInputs.current.now()
    ) -> ProviderUsage {
        ProviderUsage(
            account: account,
            windows: windows,
            observedAt: now,
            state: .live,
            plan: plan,
            creditBalance: creditBalance,
            unitBalance: unitBalance,
            creditRemaining: creditRemaining
        )
    }
}
