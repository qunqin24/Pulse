import Foundation
import Testing
@testable import Pulse

/// TrustedRouter's `GET /v1/key`: the key's limits and what is left of each.
///
/// **The fixtures are second-hand**: written from TrustedRouter's own
/// open-source serializer (`key_shape` in Lore-Hex/quill-router) and
/// CodexBar's plugin, not captured from a live account. They pin the shape
/// Pulse reads; they do not prove the shape is right. The figures are made up.
@Suite("TrustedRouter")
struct TrustedRouterTests {
    private let context = ProfileContext(provider: .trustedRouter, credential: "key", serverAddress: nil)

    private func fixture(_ name: String) throws -> Data {
        let url = try #require(Bundle.module.url(forResource: name, withExtension: "json", subdirectory: "Fixtures"))
        return try Data(contentsOf: url)
    }

    private var stubbed: URLSession { KeyedReplyProtocol.session }

    @Test("Each limit the key carries is a row, from the limit and what is left")
    func limits() throws {
        let usage = TrustedRouterUsageService.reading(from: try fixture("trustedrouter-key"), context: context)
        #expect(usage.state == .live)
        #expect(usage.account == AccountKey(.trustedRouter))
        // Limits, not a balance: no money figure, so no balance ring either.
        #expect(usage.creditBalance == nil)
        #expect(usage.creditRemaining == nil)
        // No weekly limit on this key, so no weekly row.
        #expect(usage.windows.map(\.id) == ["trustedRouter.limit", "trustedRouter.daily", "trustedRouter.monthly"])

        let overall = try #require(usage.windows.first { $0.id == "trustedRouter.limit" })
        #expect(overall.kind == .spend)
        #expect(abs(overall.usedFraction - 0.25) < 0.000_001)
        #expect(!overall.reportsLength)
        #expect(overall.resetsAt == nil)
        #expect(!overall.isExhausted)
        #expect(overall.amounts == .init(used: 12.5, remaining: 37.5, limit: 50, currency: "USD"))

        let daily = try #require(usage.windows.first { $0.id == "trustedRouter.daily" })
        #expect(daily.kind == .daily)
        #expect(abs(daily.usedFraction - 0.75) < 0.000_001)
        #expect(daily.reportsLength)
        #expect(daily.resetsAt == ProfileHTTP.date("2026-12-01T00:00:00Z"))
        #expect(daily.amounts == .init(used: 3.75, remaining: 1.25, limit: 5, currency: "USD"))

        let monthly = try #require(usage.windows.first { $0.id == "trustedRouter.monthly" })
        #expect(monthly.kind == .monthly)
        // A calendar month: thirty days only order the rows.
        #expect(!monthly.reportsLength)
        #expect(abs(monthly.usedFraction - 0.125) < 0.000_001)
    }

    @Test("A key with no limit is spend alone, which is no limits reported")
    func unlimited() throws {
        let usage = TrustedRouterUsageService.reading(from: try fixture("trustedrouter-key-unlimited"), context: context)
        #expect(usage.state == .unavailable(.noLimitsReported))
    }

    @Test("Nothing left of an enforced limit is a spent key, and a full ring")
    func zeroRemaining() throws {
        let json = #"{"data":{"limit_microdollars":10000000,"limit_remaining_microdollars":0,"budget_alert_only":false}}"#
        let usage = TrustedRouterUsageService.reading(from: Data(json.utf8), context: context)
        let window = try #require(usage.windows.first)
        #expect(window.usedFraction == 1)
        #expect(window.isExhausted)
        #expect(window.amounts == .init(used: 10, remaining: 0, limit: 10, currency: "USD"))
    }

    @Test("An alert-only limit at zero is full but not spent: it stops nothing")
    func alertOnly() throws {
        let json = #"{"data":{"limit_microdollars":10000000,"limit_remaining_microdollars":0,"budget_alert_only":true}}"#
        let window = try #require(TrustedRouterUsageService.reading(from: Data(json.utf8), context: context).windows.first)
        #expect(window.usedFraction == 1)
        #expect(!window.isExhausted)
    }

    @Test("A limit of zero, or a window limit with no remainder stated, draws no row")
    func leftOff() {
        let json = #"{"data":{"limit_microdollars":0,"limit_remaining_microdollars":0,"limit_weekly_microdollars":2000000,"limit_weekly_remaining_microdollars":null}}"#
        let usage = TrustedRouterUsageService.reading(from: Data(json.utf8), context: context)
        #expect(usage.state == .unavailable(.noLimitsReported))
    }

    @Test("A reply that can't be read", arguments: [
        "not json", "{}", #"{"data":null}"#,
        // Dollars as a fraction, or as a string, are not microdollars.
        #"{"data":{"limit_microdollars":1.5,"limit_remaining_microdollars":1}}"#,
        #"{"data":{"limit_microdollars":"10","limit_remaining_microdollars":1}}"#,
        // A negative amount, and a limit without its remainder.
        #"{"data":{"limit_microdollars":10,"limit_remaining_microdollars":-1}}"#,
        #"{"data":{"limit_microdollars":10}}"#,
    ])
    func unreadable(json: String) {
        let usage = TrustedRouterUsageService.reading(from: Data(json.utf8), context: context)
        #expect(usage.state == .unavailable(.unreadableReply))
    }

    @Test("The key goes to TrustedRouter's key route, and a refusal is a refused key")
    func refused() async throws {
        let key = "bad-\(UUID().uuidString)"
        KeyedReplyProtocol.file(401, try fixture("trustedrouter-unauthorized"), for: key)
        let usage = await TrustedRouterUsageService.fetch(
            ProfileContext(provider: .trustedRouter, credential: key, serverAddress: nil), session: stubbed
        )
        #expect(usage.state == .unavailable(.apiKeyRefused))
        #expect(KeyedReplyProtocol.urls(for: key) == [URL(string: "https://api.trustedrouter.com/v1/key")!])
    }

    @Test("A key that answers is read end to end")
    func answered() async throws {
        let key = "ok-\(UUID().uuidString)"
        KeyedReplyProtocol.file(200, try fixture("trustedrouter-key"), for: key)
        let usage = await TrustedRouterUsageService.fetch(
            ProfileContext(provider: .trustedRouter, credential: key, serverAddress: nil), session: stubbed
        )
        #expect(usage.windows.count == 3)
    }

    @Test("Too many requests and a server failure keep their own reasons", arguments: [
        (429, ProviderUsage.Unavailability.rateLimited), (503, .serverError),
    ])
    func failures(status: Int, reason: ProviderUsage.Unavailability) async {
        let key = "status-\(status)-\(UUID().uuidString)"
        KeyedReplyProtocol.file(status, Data("{}".utf8), for: key)
        let usage = await TrustedRouterUsageService.fetch(
            ProfileContext(provider: .trustedRouter, credential: key, serverAddress: nil), session: stubbed
        )
        #expect(usage.state == .unavailable(reason))
    }

    @Test("No key is asked for, not sent")
    func missingKey() async {
        let empty = ProfileContext(provider: .trustedRouter, credential: "  ", serverAddress: nil)
        #expect(await TrustedRouterUsageService.fetch(empty).state == .unavailable(.apiKeyMissing))
    }
}
