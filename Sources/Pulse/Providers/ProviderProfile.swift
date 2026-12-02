// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// Everything a provider says about itself, in one value, for the providers
/// written after there were dozens of them.
///
/// **Why this exists.** The first twenty-five providers each answer twenty-odd
/// exhaustive `switch`es spread over the app — name, icon, credential, access
/// sentence, route, colour, setup page, discovery, fetch. That is what made
/// every one of them get looked at in every place, and it is also what made
/// adding fifty more a merge conflict in every one of those files. A profiled
/// provider still has its case in every one of those switches, but the arm
/// hands the question to its profile, and the profile lives in the provider's
/// own file under `Providers/Profiled/`. Adding or changing one touches that
/// file and nothing shared.
///
/// Nothing here relaxes a rule. A profile states a credential kind, and the
/// kinds are the ones the rest of the app already knows how to draw and guard:
/// a pasted key, a browser session read on request, a key and a server address,
/// or a login the provider's own tool saved on this Mac.
struct ProviderProfile: Sendable {
    enum Credential: Sendable, Equatable {
        /// A key the user pastes. `optional` when the service can also find a
        /// login its own tool saved, and the field is only for a key from
        /// somewhere else.
        case apiKey(optional: Bool)
        /// A browser session for `host`, read when the user presses Read and
        /// kept to the named cookies. The first name is the one that has to
        /// be there for the session to count. `ProviderProfile.wholeSession`
        /// as the names is a session whose cookie nobody has named: every
        /// cookie but the analytics ones is kept, by the deny list Qoder's
        /// session needed first (`QoderCookie.analytics`). No names at all
        /// keeps nothing, so Read finds nothing and only a pasted header
        /// works (TypeSafe). For a provider with `sites`, this is the first
        /// site's.
        case sessionCookie(host: String, cookies: [String])
        /// A sign-in a site keeps in a Chromium browser's `localStorage` rather
        /// than in a cookie, read when the user presses Read — the same reader
        /// Devin's pane uses. Every named key has to be there; they are stored
        /// together as one JSON object, which is what `context.credential`
        /// then holds. Nothing else in that origin's storage is kept.
        case browserStorage(origin: String, keys: [String])
        /// A self-hosted gateway: a key, and the address it is sent to. The
        /// key goes nowhere else.
        case keyAndAddress
        /// Nothing pasted: the service reads a login its own app or CLI saved.
        case localLogin
    }

    /// One of the places a provider's account can live, for a provider that
    /// runs the same service on more than one host — each its own sign-in,
    /// read from its own host and sent only there. Chosen in Settings; the
    /// first is the default. Each keeps its own session (`keySlot`).
    struct Site: Sendable, Equatable, Identifiable {
        /// What Settings stores. Never shown.
        let id: String
        /// The site's own name, left untranslated.
        let name: String
        /// Where the session's cookies are read from, as in `sessionCookie`.
        let host: String
        /// Where the reader signs in, named when no session was found.
        let signIn: String
        /// As in `sessionCookie`: the cookies kept, or `wholeSession`.
        let cookies: [String]

        /// Where this site's session is kept beside the provider's entry
        /// (`APIKeyStore`). **Every site has its own, the first included.**
        /// With one entry for all of them, a switch had to delete the old
        /// session before the refresh it set off, and a store that could be
        /// read but not written kept it, so the next refresh sent one
        /// tenant's cookie to the other. A switch now writes nothing. The
        /// provider's own entry is never read for a provider with sites.
        var keySlot: String { id }
    }

    /// The product's name, left untranslated.
    let displayName: String
    /// How the account is paid for, which decides where it is listed and
    /// which rail it rides. See `Provider.Billing`.
    var billing: Provider.Billing = .subscription
    /// An SVG in `Resources`, without its extension.
    let iconResource: String
    /// The product's own colour, as `0xRRGGBB`, for the robot in its ring
    /// only — never the ring, whose colour means usage. Nil for a product
    /// whose mark is black and white.
    var brandColour: UInt32? = nil
    let credential: Credential
    /// Shown before the provider is switched on, in the chooser and in
    /// Settings. What is read and from where — never a guess.
    let accessDescription: @Sendable () -> String
    /// The subtitle under the credential field. Nil for the shared wording.
    var keySubtitle: (@Sendable () -> String)? = nil
    /// For a `localLogin` provider, the route named on its pane.
    var soleRoute: (@Sendable () -> (name: String, note: String))? = nil
    /// Money in an account, spent by the call, with a number and a currency.
    var reportsSpendableBalance = false
    /// See `Provider.spendingIsWatchedLocally`. False for anything spent on
    /// somebody else's servers where nothing on this Mac moves.
    var spendingIsWatchedLocally = true
    /// Whether a banked reading may stand in only for the same account.
    var requiresScopeMatch = false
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
    /// `Docs/setup/<slug>.md`, which the in-app Setup help link opens.
    let setupSlug: String
    /// Presence-only hints for the chooser, relative to the home folder
    /// unless absolute. Never read, only checked for existence.
    var discoveryPaths: [String] = []
    /// The reading. Runs off the main actor; must never throw, and must
    /// return `.unavailable` with a reason from the shared set rather than
    /// invent one.
    let fetch: @Sendable (ProfileContext) async -> ProviderUsage
}

/// What the store hands a profiled provider's fetch: the provider, whatever
/// Pulse holds for it, and the settings that can change what it asks.
struct ProfileContext: Sendable {
    let provider: Provider
    /// The pasted key or the imported session header, if there is one.
    let credential: String?
    /// For `keyAndAddress`, the address the reader entered.
    let serverAddress: String?
    /// For a provider with `sites`, the one chosen in Settings.
    var site: ProviderProfile.Site? = nil
    /// For a provider that `sendsBrowserUserAgent`: the browser the saved
    /// session came from (`sessionBrowser(saved:chosen:fallback:)`).
    var sessionBrowser: BrowserCookies.Browser? = nil
    /// The route chosen in Settings, for a provider with more than one
    /// (`UsageSource.options(for:)`). `.automatic` everywhere else.
    var source: UsageSource = .automatic

    /// The pasted credential, unless the route is pinned to the saved login.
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

    /// The browser whose User-Agent goes with the saved session: the one an
    /// imported session was read from, so changing the default browser
    /// later does not send Chrome's cookies as Safari. A pasted session, or
    /// one saved before the browser was kept, has none, and gets the
    /// browser a read would use now — the one chosen for the account, else
    /// the default (`fallback`, asked only then).
    static func sessionBrowser(
        saved: String?,
        chosen: BrowserCookies.Browser?,
        fallback: () -> BrowserCookies.Browser?
    ) -> BrowserCookies.Browser? {
        ImportedSession.decode(saved)?.source ?? chosen ?? fallback()
    }

    /// The one way a profiled fetch says it has nothing. Keeps the account and
    /// the reason together so no provider can file a failure under another.
    func unavailable(_ reason: ProviderUsage.Unavailability) -> ProviderUsage {
        .unavailable(account, reason: reason)
    }
}

extension ProviderProfile {
    /// The names that stand for "the whole session but its analytics
    /// cookies". Not a cookie name anything can set — it has a space and
    /// brackets in it — so it cannot collide with one.
    static let wholeSession = ["(whole session)"]

    /// Keeps only the named cookies out of a browser's `name=value; …`
    /// header, and nothing at all if the first name is missing. What is not
    /// kept never leaves the process.
    ///
    /// A name ending in `*` is a prefix, for a service whose session cookie
    /// carries a suffix of its own — Mistral's is `ory_session_` and then the
    /// deployment's id. The prefix has to be followed by something; `*` alone
    /// would keep every cookie the browser holds for the host.
    ///
    /// Names joined with `|` are alternatives, for a service whose session can
    /// sit under any one of several names. In the first entry that means any
    /// one of them is enough; every one of them is kept.
    ///
    /// `wholeSession` keeps every cookie but the analytics ones, for a
    /// service whose session cookie nobody has named.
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
    /// The named `localStorage` values as one JSON object of strings, or nil
    /// unless every one is there. A value the site stored JSON-encoded — a
    /// quoted string — is unwrapped, so the service reads plain strings
    /// whichever way the site wrote them.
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
/// Every one of them asks an HTTP endpoint and every one of them has to turn
/// the same handful of failures into the same handful of reasons. Written once
/// so that a refused key reads as a refused key everywhere — and so a provider
/// cannot quietly treat a 500 as "no limits".
enum ProfileHTTP {
    struct Reply: Sendable {
        let data: Data
        let status: Int
        /// The reply's header fields, names lowercased. For the provider
        /// whose answer is a header (SiliconFlow China's `x-subject-id`).
        var headers: [String: String] = [:]

        /// One header field's value, its name in any case.
        func header(_ name: String) -> String? { headers[name.lowercased()] }
    }

    /// Sends `request` and returns the body of a 2xx reply, or the reason there
    /// is none. `refused` is what a 401 or 403 means for this credential: a
    /// pasted key, a browser session, or a saved login.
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

    /// What a status means, apart from the request. Separate so a provider's
    /// tests can pin its mapping without a network.
    static func classify(_ reply: Reply, refused: ProviderUsage.Unavailability = .apiKeyRefused)
        -> Result<Data, ProviderUsage.Unavailability> {
        switch reply.status {
        case 200..<300: .success(reply.data)
        // A redirect is never followed (see `reply`), and for every service
        // here the one it sends is to its sign-in page.
        case 300..<400, 401, 403: .failure(refused)
        case 429: .failure(.rateLimited)
        default: .failure(.serverError)
        }
    }

    /// The reply whatever its status, for a provider whose failures carry
    /// meaning in the body. Only a request that never got an answer fails.
    ///
    /// **Redirects are not followed.** A key or a session cookie is set on the
    /// request by hand, and a hand-set header travels with a redirect to
    /// whatever host it names. The redirect comes back as a 3xx instead, which
    /// `classify` reads as the credential being turned away.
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

    /// A GET with a bearer token, which is most of them.
    static func bearer(_ url: URL, token: String) -> URLRequest {
        var request = URLRequest(url: url)
        request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        request.timeoutInterval = 15
        return request
    }

    /// ISO 8601 with or without fractional seconds, the two shapes every
    /// service here uses.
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
    /// The credential, trimmed, or nil when there is nothing usable.
    var trimmedCredential: String? {
        credential.map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }.flatMap { $0.isEmpty ? nil : $0 }
    }

    /// A live reading of this provider, from what it reported.
    func reading(
        _ windows: [UsageWindow],
        plan: String? = nil,
        creditBalance: String? = nil,
        creditRemaining: ProviderUsage.CreditAmount? = nil,
        at now: Date = Date()
    ) -> ProviderUsage {
        var usage = ProviderUsage(
            account: account,
            windows: windows,
            observedAt: now,
            state: .live,
            plan: plan,
            creditBalance: creditBalance
        )
        usage.creditRemaining = creditRemaining
        return usage
    }
}
