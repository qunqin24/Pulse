// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation
import PulseRust

/// The last good reading from each provider, so a failed fetch shows numbers
/// with a date on them instead of an error with nothing.
///
/// Everything Pulse talks to can say no for a while — the endpoint is
/// undocumented and rate limits, a saved token expires, a VPN drops a
/// connection. The figures behind those calls move in percent over hours, so
/// the last answer is very nearly the right one and a card reading "82%, as of
/// four minutes ago" is worth more than one reading "checking too often".
///
/// Two rules keep that honest:
///
/// - Everything banked comes back marked `.stale`, which is what puts the "as
///   of" line on the card. That covers a live reading when it is read back,
///   and a reading out of an app's own saved state — Devin's — which is banked
///   even when it is already stale, because it cannot be re-fetched. Nothing
///   banked is ever passed off as current.
/// - A window whose reset time has **passed** is dropped rather than shown.
///   It hasn't aged, it has *reset* — whatever it says now is not a stale
///   version of the truth, it is a number about a window that no longer
///   exists.
actor UsageCache {
    static let shared = UsageCache()

    /// A backstop for windows that never say when they reset. Past this, an
    /// old reading stops being "nearly right" and starts being a fiction with
    /// a date attached.
    static let maximumAge: TimeInterval = 24 * 3600

    /// Injectable so the rules can be exercised against a scratch file rather
    /// than the one the running app depends on.
    private let file: URL
    /// Keyed by account id. On disk that is unchanged for the accounts every
    /// installation already has — a provider's first account's id is the
    /// provider's own raw value — so nothing written by an older version is
    /// lost when this file is next read.
    private var readings: [String: Stored]?

    private let prepare: @Sendable () -> Void

    init(file: URL = PulseStorage.directory.appending(path: "last-readings.json"),
         prepare: @escaping @Sendable () -> Void = { PulseStorage.prepare() }) {
        self.file = file
        self.prepare = prepare
    }

    private struct Stored: Codable, Equatable {
        let windows: [UsageWindow]
        let observedAt: Date
        let plan: String?
        let creditBalance: String?
        var unitBalance: ProviderUsage.UnitBalance?
        /// The balance as a number, so a restored reading can draw the short
        /// form on the rail rather than falling back to the long one
        /// `CreditAmount.railText` exists to avoid. Optional: entries written
        /// before this field existed simply have none.
        var creditRemaining: CreditAmountStored?
        /// An extension's figures beside its limits. Optional: entries written
        /// before this field existed have none.
        var metrics: [UsageMetric]?
        /// The week's split by product. Optional: entries written before this
        /// field existed have none.
        var productShare: ProductShare?
        var origin: UsageRoute?
        /// The account and organization the provider said these figures belong
        /// to, where it said. Persisted so a failure after a relaunch still
        /// cannot borrow another account's or another organization's banked
        /// reading. Optional: entries written before this field existed have
        /// none, and none never matches.
        var scope: UsageScope?
    }

    /// The original shape on disk.
    private struct CreditAmountStored: Codable, Equatable {
        let amount: Double
        let currency: String
    }

    /// Returns the reading worth showing: the fetched one when it carries
    /// anything, otherwise whatever was last banked — and, when both have
    /// something, whichever was actually taken later.
    func reconciled(_ result: ProviderUsage, rust: Bool = RustMode.enabled) -> ProviderUsage {
        // A switch may cancel a pass while it waits to enter this actor.
        guard !Task.isCancelled else { return result }
        if rust, let bytes = RustReading.encode(result),
           var reading = rustReading(result.account, input: bytes) {
            if !reading.isCached { reading.responses = result.responses }
            return reading
        }
        let fetched = result.recordingSoleRoute()
        // The service confirmed there is no plan or no allowance: Qoder's
        // credits, StepFun's Step Plan, Z.ai's and Xiaomi's Coding Plan, a
        // Cursor plan without Grok Bot, a profiled provider's plan. It
        // supersedes the old figures, including on the next launch and in the
        // cached JSON export. A failed or unreadable request still uses the
        // ordinary fallback.
        if case .unavailable(let reason) = fetched.state, Self.confirmsNoPlan(reason) {
            if !Task.isCancelled { discard(for: fetched.account) }
            return fetched
        }
        let now = ProviderInputs.current.now()
        let valid = fetched.current(at: now)

        // **Expiry is not only a read-back concern.** Devin's figures come out
        // of a row its own app writes at launch, so a fetch every few minutes
        // keeps returning the same morning-old stamp — a window it reports may
        // have reset and the whole snapshot may be past the age this cache
        // keeps. The live branch below used to hand such a reading straight
        // back, which is how a day-old snapshot sat on the rail with no "as
        // of" line and a window that had already turned over.
        if fetched.reportsSomething, valid == nil {
            // Everything it reported has since reset or aged out. Last good
            // figures are still worth more than an error — but only the same
            // account's and organization's, exactly as every other fallback.
            if let cached = reading(for: fetched.account), Self.mayStandIn(for: fetched, cached) {
                return cached
            }
            return .unavailable(fetched.account, reason: .noLimitsReported)
        }
        let current = valid ?? fetched

        if case .live = current.state, current.reportsSomething {
            // **`.live` is not the same as "newest".** The status-line route
            // calls its capture live for ten minutes after it was taken, and
            // that capture can be older than a reading the endpoint route
            // banked a minute ago — so an unconditional store let the older of
            // two live readings overwrite the newer, and the next launch
            // opened on it. Which was taken later is the only question that
            // matters here, and both of them say.
            // Half of this was wrong the first time: refusing to *store* the
            // older reading still handed it back, so the panel went backwards
            // anyway and only the next launch was spared. What is banked is a
            // real reading with a later timestamp — it is shown, marked stale
            // so it carries its own date, exactly as a refusal's fallback is.
            if let banked = reading(for: current.account), Self.mayStandIn(for: current, banked),
               let bankedAt = banked.observedAt,
               let takenAt = current.observedAt,
               takenAt < bankedAt {
                return banked
            }
            store(current)
            return current
        }

        // **A saved plan is worth banking even when it is not current.** It
        // comes out of the app's own persistent store rather than a request
        // that can be repeated, and `--json` — which never fetches — reads
        // only what is banked here. It is date-stamped, so nothing is passed
        // off as current.
        //
        // **And it never goes backwards**, which the first version of this
        // missed: an older snapshot was stored over a newer banked reading on
        // every pass. Same account and organization only — a different route's
        // figures are not a newer version of this one.
        if case .stale = current.state, current.origin == .appCache, current.reportsSomething {
            if let banked = reading(for: current.account), Self.mayStandIn(for: current, banked),
               let bankedAt = banked.observedAt,
               let takenAt = current.observedAt,
               takenAt < bankedAt {
                return banked
            }
            store(current)
            return current
        }

        // **A missing credential is not a stumble to be papered over.** The
        // cache exists because the endpoints refuse sometimes — rate limits,
        // expired tokens, a VPN dropping a connection — and a number from an
        // hour ago beats an error. But when the key has been deleted there is
        // nothing to come back to: showing yesterday's percentages for up to a
        // day, while Settings holds an empty field, hides the one thing the
        // user needs told. Reported as it is.
        // A gateway with no usable address is the same case: there is no
        // server to have a reading from. So is a Qoder session discarded
        // because the site changed: what is banked is the other site's.
        // The three shared by every profiled provider belong here too — no
        // session read, no saved login, no app — or Zed's deleted session and
        // Gemini's vanished login file showed the last percentage, stale,
        // instead of asking to sign in.
        if case .unavailable(let reason) = fetched.state,
           [.apiKeyMissing, .ollamaSessionMissing, .qoderSessionMissing, .stepFunSessionMissing,
            .xiaomiSessionMissing, .signedOut, .notSignedIn,
            .claudeDesktopNotSignedIn, .claudeDesktopKeyRefused, .cursorKeyRefused,
            .serverAddressMissing, .serverAddressRefused,
            .sessionMissing, .localLoginMissing, .localAppMissing,
            // An IDE that stopped writing its quota would otherwise keep the
            // last one it wrote on screen, stale, for good.
            .localQuotaUnsaved].contains(reason) {
            return fetched
        }

        guard let cached = reading(for: fetched.account) else { return current }

        // **Do not hand one route's figures to another route's failure.**
        // Devin can be read from its endpoint or from the row its app saved,
        // and the two need not be the same account *or the same organization*:
        // a pasted token can be somebody else's, and even a browser session's
        // user id says nothing about which organization its quota belongs to.
        // The banked figures stand in only when both sides carry the same
        // scope; an unconfirmed one is never a match.
        if !Self.mayStandIn(for: fetched, cached) {
            return current
        }

        // A fetch that came back with something no older than the cache wins;
        // this only fills gaps, it never overrules a real answer.
        if let fetchedAt = current.observedAt,
           let cachedAt = cached.observedAt,
           fetchedAt >= cachedAt,
           current.reportsSomething {
            return current
        }

        return cached
    }

    /// A complete answer that there is nothing to show — not a failure, so the
    /// banked figures are not a newer version of it.
    static func confirmsNoPlan(_ reason: ProviderUsage.Unavailability) -> Bool {
        [.qoderNoCredits, .stepFunNoPlan, .zaiNoCodingPlan, .xiaomiNoCodingPlan,
         .grokBotNotIncluded, .noPlan].contains(reason)
    }

    /// Whether `b`'s figures may stand in for `a`'s — a fallback, a newer
    /// reading, or a banked save.
    ///
    /// True for every provider whose routes all read the one login its own tool
    /// stored. **Devin is the exception, and the check is made here rather than
    /// trusted to a flag**: its endpoint is organization-scoped while its saved
    /// row is only user-keyed, so a shared user id is not enough. Only scopes
    /// that agree on route, organization and identity match, and a missing
    /// scope — a pasted token names nobody, an old cache entry has none — is
    /// never a match.
    private static func mayStandIn(for a: ProviderUsage, _ b: ProviderUsage) -> Bool {
        guard a.requiresScopeMatch else { return true }
        return UsageScope.match(a.sourceScope, b.sourceScope)
    }

    /// Drops an account's kept reading: its site changed, and the reading is
    /// another account's (`UsageStore.settingsChanged`).
    func forget(_ account: AccountKey) {
        discard(for: account)
    }

    private func discard(for account: AccountKey) {
        var all = load()
        guard all.removeValue(forKey: account.id) != nil else { return }
        readings = all
        write(all)
    }

    private func store(_ usage: ProviderUsage) {
        var all = load()
        let next = Stored(
            windows: usage.windows,
            observedAt: usage.observedAt ?? ProviderInputs.current.now(),
            plan: usage.plan,
            creditBalance: usage.creditBalance,
            unitBalance: usage.unitBalance,
            creditRemaining: usage.creditRemaining.map {
                CreditAmountStored(amount: $0.amount, currency: $0.currency)
            },
            metrics: usage.metrics.isEmpty ? nil : usage.metrics,
            productShare: usage.productShare,
            origin: usage.origin,
            scope: usage.sourceScope
        )
        // Push and app-cache routes can return the very same observation.
        guard !Task.isCancelled, all[usage.account.id] != next || retryWrite else { return }
        all[usage.account.id] = next
        readings = all
        write(all)
    }

    /// The last good reading for an account, if there is one worth showing.
    ///
    /// Used to put something on the rail the moment Pulse opens, rather than
    /// leaving every ring blank through the first round trip. It comes back
    /// `.stale`, so the card says when it was taken — the same honesty that
    /// applies when a fetch fails.
    func lastReading(for account: AccountKey, rust: Bool = RustMode.enabled) -> ProviderUsage? {
        if rust, let answer = rustReading(account, input: nil) { return answer }
        return reading(for: account)
    }

    private func rustReading(_ account: AccountKey, input: Data?) -> ProviderUsage? {
        var all = load()
        var one = [String: Stored]()
        one[account.id] = all[account.id]
        guard let stored = try? JSONEncoder().encode(one),
              let change = cacheUpdate(id: account.id, stored: stored, reading: input,
                                       now: ProviderInputs.current.now().timeIntervalSince1970),
              let result = RustReading.decode(change.result, for: account),
              let rows = try? JSONDecoder().decode([String: Stored].self, from: change.stored) else { return nil }
        if input != nil, !Task.isCancelled, rows != one || retryWrite {
            all[account.id] = rows[account.id]
            readings = all
            write(all)
        }
        return result
    }

    private func reading(for account: AccountKey) -> ProviderUsage? {
        guard let stored = load()[account.id] else { return nil }

        var restored = ProviderUsage(
            account: account,
            windows: stored.windows,
            observedAt: stored.observedAt,
            state: .stale,
            plan: stored.plan,
            creditBalance: stored.creditBalance,
            unitBalance: stored.unitBalance
        )
        restored.creditRemaining = stored.creditRemaining.map {
            .init(amount: $0.amount, currency: $0.currency)
        }
        restored.metrics = stored.metrics ?? []
        restored.productShare = stored.productShare
        restored.origin = stored.origin
        restored.sourceScope = stored.scope
        restored.isCached = true
        // Direct and restored readings share the age/reset rules, including
        // a balance with no windows being a complete answer until it expires.
        return restored.current(at: ProviderInputs.current.now())
    }

    private func load() -> [String: Stored] {
        if let readings { return readings }

        guard
            let data = try? Data(contentsOf: file),
            let decoded = try? JSONDecoder().decode([String: Stored].self, from: data)
        else {
            readings = [:]
            return [:]
        }

        // Entries for accounts that no longer exist are simply never asked for.
        readings = decoded
        return decoded
    }

    private var retryWrite = false

    private func write(_ all: [String: Stored]) {
        prepare()
        do {
            try JSONEncoder().encode(all).write(to: file, options: .atomic)
            retryWrite = false
        } catch { retryWrite = true }
    }
}
