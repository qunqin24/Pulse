import Foundation
import Testing
@testable import Pulse

/// The stored format of three per-account preferences that arrived later than
/// the first settings: their literal keys are the contract, so renaming one
/// would silently lose everyone's card parts and usage-curve choices. Every
/// case runs against a throwaway `TestDefaults` suite — never the app's own —
/// and restores through `restoredSettings(from:detected:scan:)`, which touches
/// no files or globals that `AppSettings.restored()` would.
@Suite("Preference contracts")
@MainActor
struct PreferenceContractTests {
    @Test("Card parts and curve choices restore from their persisted literal keys")
    func restoresLiteralKeys() {
        let (defaults, cleanup) = TestDefaults.make("PreferenceContract.restore")
        defer { cleanup() }

        let claude = AccountKey(.claudeCode)
        let codex = AccountKey(.codex)
        defaults.set(
            [claude.id: ["plan", "updated", "forecast", "usageCurve"]],
            forKey: "settings.cardParts"
        )
        defaults.set([claude.id: "fiveHour"], forKey: "settings.quotaCurveWindows")
        defaults.set([claude.id: "day"], forKey: "settings.quotaCurveSpans")

        let restored = AppSettings.restoredSettings(
            from: defaults, detected: [], scan: ExtensionCatalog.Scan()
        )
        #expect(restored.cardParts[claude.id] == ["plan", "updated", "forecast", "usageCurve"])
        #expect(restored.cardParts(for: claude) == [.plan, .updated, .forecast, .usageCurve])
        #expect(restored.quotaCurveWindow(for: claude) == "fiveHour")
        #expect(restored.quotaCurveSpan(for: claude) == .day)

        // Another account that was never written keeps the defaults.
        #expect(restored.cardParts[codex.id] == nil)
        #expect(restored.quotaCurveWindow(for: codex) == nil)
        #expect(restored.quotaCurveSpan(for: codex) == .currentWindow)
    }

    @Test("Removing a restored legacy account clears its stores from memory and the literal keys")
    func removesLegacyAccountStores() throws {
        let (defaults, cleanup) = TestDefaults.make("PreferenceContract.remove")
        defer { cleanup() }

        let removed = AccountKey(.claudeCode, slot: "legacy")
        let kept = AccountKey(.codex)
        let extra = ExtraAccount(provider: .claudeCode, slot: "legacy", label: "Old account")
        defaults.set(try JSONEncoder().encode([extra]), forKey: "settings.extraAccounts")
        defaults.set(
            [
                removed.id: ["plan", "updated", "forecast", "usageCurve"],
                kept.id: ["plan", "updated"],
            ],
            forKey: "settings.cardParts"
        )
        defaults.set(
            [removed.id: "fiveHour", kept.id: "weekly"],
            forKey: "settings.quotaCurveWindows"
        )
        defaults.set(
            [removed.id: "day", kept.id: "week"],
            forKey: "settings.quotaCurveSpans"
        )

        let settings = AppSettings.restoredSettings(
            from: defaults, detected: [], scan: ExtensionCatalog.Scan()
        )
        #expect(settings.extraAccounts.map(\.key) == [removed])
        #expect(settings.cardParts[removed.id] == ["plan", "updated", "forecast", "usageCurve"])
        #expect(settings.quotaCurveWindow(for: removed) == "fiveHour")
        #expect(settings.quotaCurveSpan(for: removed) == .day)
        #expect(settings.cardParts[kept.id] == ["plan", "updated"])
        #expect(settings.quotaCurveWindow(for: kept) == "weekly")
        #expect(settings.quotaCurveSpan(for: kept) == .week)

        settings.removeAccount(removed)

        #expect(settings.extraAccounts.isEmpty)
        #expect(settings.cardParts[removed.id] == nil)
        #expect(settings.quotaCurveWindows[removed.id] == nil)
        #expect(settings.quotaCurveSpans[removed.id] == nil)
        #expect(settings.cardParts[kept.id] == ["plan", "updated"])
        #expect(settings.quotaCurveWindow(for: kept) == "weekly")
        #expect(settings.quotaCurveSpan(for: kept) == .week)

        let storedCardParts = defaults.dictionary(forKey: "settings.cardParts") as? [String: [String]]
        let storedWindows = defaults.dictionary(forKey: "settings.quotaCurveWindows") as? [String: String]
        let storedSpans = defaults.dictionary(forKey: "settings.quotaCurveSpans") as? [String: String]
        #expect(storedCardParts == [kept.id: ["plan", "updated"]])
        #expect(storedWindows == [kept.id: "weekly"])
        #expect(storedSpans == [kept.id: "week"])
    }

    @Test("The three per-account stores write under the same literal keys")
    func writesLiteralKeys() {
        let (defaults, cleanup) = TestDefaults.make("PreferenceContract.write")
        defer { cleanup() }
        let settings = AppSettings(defaults: defaults)
        let account = AccountKey(.claudeCode)

        settings.setCardPart(.forecast, shown: true, for: account)
        settings.setQuotaCurveWindow("fiveHour", for: account)
        settings.setQuotaCurveSpan(.day, for: account)
        #expect((defaults.dictionary(forKey: "settings.cardParts") as? [String: [String]])?[account.id]
                == ["plan", "updated", "forecast"])
        #expect((defaults.dictionary(forKey: "settings.quotaCurveWindows") as? [String: String])?[account.id]
                == "fiveHour")
        #expect((defaults.dictionary(forKey: "settings.quotaCurveSpans") as? [String: String])?[account.id]
                == "day")

        // The default span is stored as absence, not as a literal raw value.
        settings.setQuotaCurveSpan(.currentWindow, for: account)
        #expect((defaults.dictionary(forKey: "settings.quotaCurveSpans") as? [String: String])?[account.id]
                == nil)
    }
}

/// Answers every request with an unavailable status before it can leave the
/// process, so a fetch that stamps its `sourceScope` is exercised offline.
private final class RefusingGatewayProtocol: URLProtocol, @unchecked Sendable {
    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }

    override func startLoading() {
        let response = HTTPURLResponse(
            url: request.url!, statusCode: 503, httpVersion: nil, headerFields: nil
        )!
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        client?.urlProtocolDidFinishLoading(self)
    }

    override func stopLoading() {}
}

/// The shared contract of every `ProviderProfile` that names the self-hosted
/// gateway credential: it must require a source-scoped cache match, stamp
/// every reading with the address and key fingerprint, use the address field
/// from Settings, and offer no route other than its automatic one.
@Suite("Key-and-address profile contract")
struct ProviderProfileContractTests {
    private static let providers = Provider.builtIn.filter {
        $0.profile?.credential == .keyAndAddress
    }

    private static func session() -> URLSession {
        let configuration = URLSessionConfiguration.ephemeral
        configuration.protocolClasses = [RefusingGatewayProtocol.self]
        return URLSession(configuration: configuration)
    }

    private static func fetch(
        _ provider: Provider, _ context: ProfileContext, session: URLSession
    ) async -> ProviderUsage {
        switch provider {
        case .llmProxy:
            return await LLMProxyUsageService.fetch(context, session: session)
        case .bifrost:
            return await BifrostUsageService.fetch(context, session: session)
        case .liteLLM:
            return await LiteLLMUsageService.fetch(context, session: session)
        default:
            Issue.record("No key-and-address fetch harness for \(provider.rawValue)")
            return .unavailable(context.account, reason: .loading)
        }
    }

    @Test("Every key-and-address profile requires a source match and offers only Automatic")
    func profileContract() {
        #expect(!Self.providers.isEmpty)
        for provider in Self.providers {
            let account = AccountKey(provider)
            #expect(provider.profile?.requiresScopeMatch == true, "\(provider.rawValue)")
            #expect(provider.usesServerAddress, "\(provider.rawValue)")
            #expect(provider.usesAPIKey, "\(provider.rawValue)")
            #expect(provider.keepsOwnCredential, "\(provider.rawValue)")
            #expect(UsageSource.options(for: account) == [.automatic], "\(provider.rawValue)")
            #expect(!provider.hasSourceChoice, "\(provider.rawValue)")
            #expect(UsageRoute.soleRoute(for: account) == .endpoint, "\(provider.rawValue)")

            let reading = ProviderUsage.unavailable(account, reason: .loading)
            #expect(reading.requiresScopeMatch, "\(provider.rawValue)")
        }
    }

    @Test("A stored non-automatic route is ignored for a key-and-address profile")
    @MainActor
    func storedRouteIsIgnored() {
        let (defaults, cleanup) = TestDefaults.make("ProviderProfileContract.routes")
        defer { cleanup() }
        let settings = AppSettings(defaults: defaults)

        for provider in Self.providers {
            let account = AccountKey(provider)
            for route in UsageSource.allCases where route != .automatic {
                settings.setSource(route, for: account)
                #expect(settings.source(for: account) == .automatic,
                        "\(provider.rawValue) stored \(route.rawValue)")
            }
            settings.setSource(.automatic, for: account)
            #expect(settings.sources[account.id] == nil)
        }
    }

    @Test("Every key-and-address fetch stamps the reading with the gateway and key")
    func stampsSourceScope() async {
        let session = Self.session()
        defer { session.invalidateAndCancel() }
        for provider in Self.providers {
            let address = "gateway.example.com/v1"
            let key = "sk-contract"
            let context = ProfileContext(provider: provider, credential: key, serverAddress: address)
            let usage = await Self.fetch(provider, context, session: session)
            #expect(usage.state == .unavailable(.serverError), "\(provider.rawValue): \(usage.state)")
            #expect(usage.sourceScope == GatewayAddress.scope(of: address, key: key),
                    "\(provider.rawValue)")
            #expect(usage.sourceScope != nil, "\(provider.rawValue)")
        }
    }

    @Test("A key-and-address reading is banked only for the same gateway and key")
    func cacheScopedToGatewayAndKey() async {
        for provider in Self.providers {
            let account = AccountKey(provider)
            let file = FileManager.default.temporaryDirectory
                .appending(path: "pulse-key-address-\(UUID().uuidString).json")
            defer { try? FileManager.default.removeItem(at: file) }
            let cache = UsageCache(file: file)
            var reading = ProviderUsage(
                account: account,
                windows: [UsageWindow(
                    id: "budget",
                    kind: .credits,
                    scope: nil,
                    usedFraction: 0.25,
                    windowSeconds: 86_400,
                    resetsAt: Date().addingTimeInterval(3_600)
                )],
                observedAt: Date().addingTimeInterval(-300),
                state: .live,
                plan: nil,
                creditBalance: nil
            )
            reading.sourceScope = GatewayAddress.scope(
                of: "https://gateway-a.example.com/v1", key: "sk-a"
            )
            _ = await cache.reconciled(reading)

            var same = ProviderUsage.unavailable(account, reason: .unreachable)
            same.sourceScope = GatewayAddress.scope(of: "gateway-a.example.com/", key: "sk-a")
            #expect(await cache.reconciled(same).state == .stale, "\(provider.rawValue)")

            var otherServer = ProviderUsage.unavailable(account, reason: .unreachable)
            otherServer.sourceScope = GatewayAddress.scope(of: "gateway-b.example.com", key: "sk-a")
            #expect(await cache.reconciled(otherServer).state == .unavailable(.unreachable),
                    "\(provider.rawValue)")

            var otherKey = ProviderUsage.unavailable(account, reason: .unreachable)
            otherKey.sourceScope = GatewayAddress.scope(of: "gateway-a.example.com/", key: "sk-b")
            #expect(await cache.reconciled(otherKey).state == .unavailable(.unreachable),
                    "\(provider.rawValue)")
        }
    }
}
