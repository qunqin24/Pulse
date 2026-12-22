// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// The Claude desktop app as a third route to the account's limits.
///
/// **Why this exists.** The desktop app runs the same `claude` binary but hands
/// it a token through its environment and renews it itself, so a desktop
/// session never writes the keychain item the usage-endpoint route reads and
/// has no terminal status line to push through. Measured over a day of desktop
/// use: the keychain item's modification date and the status line's captured
/// blob stayed frozen at the last terminal run while transcripts kept being
/// written. Both existing routes answered with yesterday, and the cache made
/// that look like a refresh button that did nothing.
///
/// **What it borrows.** The Electron app keeps a Chromium cookie store and a
/// `Safe Storage` key in the login keychain, the two things `BrowserCookies`
/// already reads for Chrome and Edge. Pulse holds no credential of its own.
///
/// **It is steadier than the other routes.** The session cookie runs to a
/// month; the CLI's access token expires in about eight hours and only the CLI
/// renews it.
///
/// **Only `claude.ai`, and only the names that authenticate.** The host match
/// is the host, its dot-form and subdomains, never a suffix; every other cookie
/// is dropped before anything leaves this file. Nothing is written to disk.
///
/// **Not public API.** `/api/bootstrap` and `/api/organizations/{id}/usage`
/// are what the web client calls and can change without notice, which is why
/// the other routes are kept.
enum ClaudeDesktopSession {
    /// Plain Application Support, not a container: no Full Disk Access needed,
    /// unlike Safari. The keychain is needed, and that prompts.
    static var supportDirectory: URL {
        URL(fileURLWithPath: ProviderInputs.current.home())
            .appending(path: "Library/Application Support/Claude")
    }

    /// Written out, not derived (see `BrowserCookies.Browser.keychainService`):
    /// a wrong name fails silently as "not signed in".
    static let keychainService = "Claude Safe Storage"

    static let host = "claude.ai"

    /// The two names that carry the session; the account's endpoints answer
    /// with these alone (verified). The store's analytics, Stripe, Intercom,
    /// Cloudflare and `…LC` cookies are never sent.
    private static let sessionNames = ["sessionKey", "sessionKeyV3"]

    /// The organisation the web client has in front. Not a credential, never
    /// sent; matched against the bootstrap reply's memberships.
    private static let activeOrganizationName = "lastActiveOrg"

    /// Besides the cookie: the organisation to ask about, and the plan name,
    /// which the usage reply does not carry.
    struct Identity: Sendable {
        let organization: String
        let plan: String?
        /// For `.automatic`'s check before standing in for the CLI's account.
        let fingerprint: ClaudeAccountIdentity.Fingerprint
    }

    static func usage(for account: AccountKey) async -> ProviderUsage {
        if ProviderInputs.current.processes != nil {
            guard let cookie = ProviderInputs.current.desktopCookie, !cookie.isEmpty else {
                return .unavailable(account, reason: .claudeDesktopNotSignedIn)
            }
            return await usage(for: account, cookie: cookie, active: nil)
        }
        guard let store = cookieStore() else {
            return .unavailable(account, reason: .claudeDesktopNotSignedIn)
        }
        // This read raises the keychain prompt. Denying it is a decision, not a
        // network problem, hence its own reason.
        guard let key = BrowserCookies.safeStorageKey(service: keychainService) else {
            if !ProviderInputs.current.readOnly { wasPermitted = false }
            return .unavailable(account, reason: .claudeDesktopKeyRefused)
        }
        if !ProviderInputs.current.readOnly { wasPermitted = true }

        // Read once: every row costs an AES decrypt.
        let cookies = BrowserCookies.chromiumCookies(at: store, host: host, key: key)
        guard let cookie = sessionHeader(from: cookies) else {
            return .unavailable(account, reason: .claudeDesktopNotSignedIn)
        }
        let active = activeOrganization(from: cookies)
        return await usage(for: account, cookie: cookie, active: active)
    }

    private static func usage(for account: AccountKey, cookie: String, active: String?) async -> ProviderUsage {
        // The second attempt only covers a stale cached organisation.
        for attempt in 0...1 {
            let identity: Identity
            switch await resolveIdentity(cookie: cookie, preferring: active, ignoringCache: attempt > 0) {
            case .success(let found): identity = found
            case .failure(let reason): return .unavailable(account, reason: reason)
            }

            switch await read(organization: identity.organization, cookie: cookie) {
            case .success(let root):
                if let capture = ProviderInputs.current.desktopQuota,
                   let data = try? JSONSerialization.data(withJSONObject: root) { capture(data) }
                return ClaudeCodeUsageService.parse(root, for: account, plan: identity.plan)
            case .organizationGone where attempt == 0:
                continue
            case .organizationGone:
                return .unavailable(account, reason: .noLimitsReported)
            case .failure(let reason):
                return .unavailable(account, reason: reason)
            }
        }

        return .unavailable(account, reason: .unreachable)
    }

    /// Deliberately does **not** touch the keychain: deciding whether to offer
    /// the route in Settings must not raise a password prompt.
    static var isAvailable: Bool { cookieStore() != nil }

    /// Nil means "not this pass's business"; `.automatic` carries on down the chain.
    ///
    /// **The gate is whether the keychain has already been granted**: there is
    /// no way to ask the keychain for an item *quietly*.
    /// `SecKeychainSetUserInteractionAllowed` is the only switch for the ACL
    /// dialog and is deprecated with no replacement (`kSecUseAuthenticationUI`
    /// governs biometrics, not "may this app read that app's item"). So the
    /// grant is remembered: pick the route once, answer the prompt once, and
    /// later passes read silently. Until then a background pass never touches it.
    ///
    /// A revoked grant costs one surprise prompt: the read fails, the flag is
    /// cleared, nothing asks again.
    static func attemptIfAlreadyPermitted(
        for account: AccountKey
    ) async -> (usage: ProviderUsage, compatible: Bool)? {
        guard ProviderInputs.current.processes == nil, wasPermitted, isAvailable else { return nil }

        let usage = await self.usage(for: account)
        // Only a real reading interrupts the chain; a dated something from the
        // older routes beats a live nothing. The caller keeps the failure for
        // diagnostics.
        guard case .live = usage.state else { return (usage, true) }

        // **The two apps can be signed in as different people**, and this ring
        // is the CLI account's; substituting silently would put one person's
        // limits under another's name. A pinned `.desktopApp` skips this.
        guard let seen = await Known.shared.lastFingerprint(),
              ClaudeAccountIdentity.maySubstitute(seen)
        else { return (usage, false) }

        return (usage, true)
    }

    /// In `UserDefaults` because it records the user's dialog decision across
    /// launches. No secret: a yes or no about a prompt.
    private(set) static var wasPermitted: Bool {
        get { UserDefaults.standard.bool(forKey: permissionKey) }
        set { UserDefaults.standard.set(newValue, forKey: permissionKey) }
    }

    /// Separate from the answer: "not yet asked" and "refused" need opposite
    /// behaviour.
    private static var wasAsked: Bool {
        get { UserDefaults.standard.bool(forKey: askedKey) }
        set { UserDefaults.standard.set(newValue, forKey: askedKey) }
    }

    private static let permissionKey = "claudeDesktop.keychainGranted"
    private static let askedKey = "claudeDesktop.keychainAsked"

    /// **This is a prompt the user did not press anything to get**, so it is
    /// fenced three ways: only when a desktop app with a session exists; only
    /// when Claude Code is a provider the rail shows; and only **once**, since
    /// a refusal is a decision.
    ///
    /// A grant that stops working is asked about again: the keychain ties an
    /// allowance to the code signature and Pulse is ad-hoc signed, so every
    /// update is a different app to the ACL.
    ///
    /// Never on the main thread: the dialog blocks the caller. `onGranted` runs
    /// on the main actor when the answer was yes and the route was not already
    /// usable; otherwise a launch grant would sit unused until the next pass,
    /// up to half an hour away.
    static func requestPermissionAtLaunch(
        willBeUsed: Bool,
        onGranted: @escaping @MainActor () -> Void
    ) {
        // A pinned endpoint or status line never runs this route; asking
        // would be a prompt with no purpose.
        guard willBeUsed, isAvailable else { return }
        // Never asked, or allowed (a re-ask after a signature change, silent
        // while the allowance holds).
        let hadRoute = wasPermitted
        guard !wasAsked || hadRoute else { return }

        Task.detached(priority: .utility) {
            let granted = BrowserCookies.safeStorageKey(service: keychainService) != nil
            wasAsked = true
            wasPermitted = granted

            guard granted, !hadRoute else { return }
            await MainActor.run { onGranted() }
        }
    }

    /// Electron writes the store at the profile root or under `Network/`
    /// depending on version.
    private static func cookieStore() -> URL? {
        let candidates = ["Network/Cookies", "Cookies"].map { supportDirectory.appending(path: $0) }
        return candidates.first { FileManager.default.fileExists(atPath: $0.path) }
    }

    /// **A repeated name is not a malformed store**: Chromium routinely holds a
    /// host-only and a domain row for one name. The first wins; throwing would
    /// report a signed-in app as signed out.
    private static func sessionHeader(from cookies: [(String, String)]) -> String? {
        var seen: Set<String> = []
        let pairs = cookies
            .filter { sessionNames.contains($0.0) && !$0.1.isEmpty }
            .filter { seen.insert($0.0).inserted }

        guard !pairs.isEmpty else { return nil }
        return pairs.map { "\($0.0)=\($0.1)" }.joined(separator: "; ")
    }

    private static func activeOrganization(from cookies: [(String, String)]) -> String? {
        guard let raw = cookies.first(where: { $0.0 == activeOrganizationName })?.1 else { return nil }

        // Stored percent-encoded, and sometimes quoted.
        let decoded = (raw.removingPercentEncoding ?? raw)
            .trimmingCharacters(in: CharacterSet(charactersIn: "\""))
        return decoded.isEmpty ? nil : decoded
    }

    private enum IdentityOutcome {
        case success(Identity)
        case failure(ProviderUsage.Unavailability)
    }

    private enum ReadOutcome {
        case success([String: Any])
        /// The remembered organisation is gone; worth one more round trip.
        case organizationGone
        case failure(ProviderUsage.Unavailability)
    }

    private static func resolveIdentity(
        cookie: String,
        preferring active: String?,
        ignoringCache: Bool
    ) async -> IdentityOutcome {
        // **Keyed by the organisation the app has in front now**, not by time
        // alone: a six-hour cache kept reporting the old organisation's limits
        // under the new one's name after a switch. The clock is only for a
        // changed plan.
        let cache = ProviderInputs.current.desktopSession
        if !ignoringCache, let known = await cache.cached(for: active) { return .success(known) }
        await cache.forget()

        switch await bootstrap(cookie: cookie, preferring: active) {
        case .success(let identity):
            await cache.remember(identity, seenActive: active)
            return .success(identity)
        case .failure(let reason):
            return .failure(reason)
        }
    }

    /// The usage call is addressed to an organisation and nothing on this Mac
    /// names it, so the bootstrap reply is asked, as the app does at launch.
    private static func bootstrap(cookie: String, preferring active: String?) async -> IdentityOutcome {
        let url = URL(string: "https://claude.ai/api/bootstrap")!
        switch await get(url, cookie: cookie) {
        case .success(let root):
            guard
                let account = root["account"] as? [String: Any],
                let memberships = account["memberships"] as? [[String: Any]]
            else { return .failure(.unreadableReply) }

            let organizations = memberships.compactMap { $0["organization"] as? [String: Any] }
            // **The one the app has in front, not the first listed**: an account
            // can belong to a personal and an employer's organisation with
            // different limits, and the order is undocumented.
            guard
                let organization = organizations.first(where: { $0["uuid"] as? String == active })
                    ?? organizations.first,
                let id = organization["uuid"] as? String
            else { return .failure(.unreadableReply) }

            // The tier holds the multiplier (Max is 5× or 20×); read through the
            // endpoint route's reader.
            let plan = ClaudeCodeUsageService.ClaudePlan.shared
                .planName(from: ["organization": organization])
            return .success(Identity(
                organization: id,
                plan: plan,
                fingerprint: ClaudeAccountIdentity.fingerprint(fromBootstrap: root)
            ))
        case .organizationGone:
            return .failure(.unreadableReply)
        case .failure(let reason):
            return .failure(reason)
        }
    }

    private static func read(organization: String, cookie: String) async -> ReadOutcome {
        let url = URL(string: "https://claude.ai/api/organizations/\(organization)/usage")!
        return await get(url, cookie: cookie)
    }

    /// **Not `URLSession.shared`**: its process-wide cookie jar would store a
    /// `Set-Cookie` from these replies and send it on every other request to
    /// the same hosts. Pulse borrows the session for one call and keeps
    /// nothing; ephemeral, and told twice not to store cookies.
    private static func session() -> URLSession {
        let configuration = NetworkSession.configured(.ephemeral)
        configuration.httpShouldSetCookies = false
        configuration.httpCookieAcceptPolicy = .never
        configuration.httpCookieStorage = nil
        // Ephemeral still has an in-process cache; a quota must not be served from it.
        configuration.urlCache = nil
        configuration.requestCachePolicy = .reloadIgnoringLocalCacheData
        return URLSession(configuration: configuration)
    }

    private static func get(_ url: URL, cookie: String) async -> ReadOutcome {
        let session = session()
        defer { session.invalidateAndCancel() }
        var request = URLRequest(url: url)
        request.timeoutInterval = 20
        request.setValue(cookie, forHTTPHeaderField: "Cookie")
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        request.setValue("web_claude_ai", forHTTPHeaderField: "anthropic-client-platform")
        // A web session gets a web client's agent, not the CLI's string.
        request.setValue(
            "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 "
                + "(KHTML, like Gecko) Claude/1.0 Chrome/130.0.0.0 Electron/33.0.0 Safari/537.36",
            forHTTPHeaderField: "User-Agent"
        )

        for attempt in 0...retryLimit {
            do {
                // Redirects are not followed: URLSession would send the
                // hand-written `Cookie` header to whatever host a 3xx named.
                let (data, response) = try await session.recordedData(for: request, delegate: NoRedirects())
                guard let http = response as? HTTPURLResponse else { return .failure(.unreachable) }

                switch http.statusCode {
                case 200:
                    guard let root = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else {
                        return .failure(.unreadableReply)
                    }
                    return .success(root)
                case 401, 403:
                    return .failure(.claudeDesktopSessionExpired)
                case 404:
                    return .organizationGone
                case 429:
                    return .failure(.rateLimited)
                default:
                    return .failure(.serverError)
                }
            } catch {
                guard attempt < retryLimit, isWorthRetrying(error) else { return .failure(.unreachable) }
                try? await Task.sleep(for: .milliseconds(600 * (attempt + 1)))
            }
        }

        return .failure(.unreachable)
    }

    private static let retryLimit = 2

    /// A proxy or VPN dropping a connection shows up as `-1005`, which retrying
    /// usually clears.
    private static func isWorthRetrying(_ error: Error) -> Bool {
        guard let urlError = error as? URLError else { return false }
        return [
            .networkConnectionLost, .timedOut, .cannotConnectToHost,
            .cannotFindHost, .dnsLookupFailed
        ].contains(urlError.code)
    }

    /// Organisation and plan change rarely while refresh runs every few
    /// minutes; without this every pass would cost two requests.
    actor Known {
        static let shared = Known()

        private static let freshFor: TimeInterval = 6 * 3600
        private var stored: (identity: Identity, active: String?, at: Date)?

        var snapshot: (organization: String, plan: String?, at: Date)? {
            stored.map { ($0.identity.organization, $0.identity.plan, $0.at) }
        }

        /// What the cookie says now; an entry under a different answer is about
        /// something else, not stale.
        func cached(for active: String?) -> Identity? {
            guard let stored, stored.active == active else { return nil }
            guard ProviderInputs.current.now().timeIntervalSince(stored.at) < Self.freshFor else { return nil }
            return stored.identity
        }

        func remember(_ identity: Identity, seenActive active: String?) {
            stored = (identity, active, ProviderInputs.current.now())
        }

        /// Independent of cache age: who it is does not go stale on a plan's clock.
        func lastFingerprint() -> ClaudeAccountIdentity.Fingerprint? { stored?.identity.fingerprint }
        func forget() { stored = nil }
    }
}
