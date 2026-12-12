import Foundation
import Testing
@testable import Pulse

/// Meshy's `GET /openapi/v2/balance`: the credits the key can spend.
///
/// **The success fixture is synthetic**, shaped like the example in Meshy's
/// API reference (Balance API, v2); the refusal is the body
/// `api.meshy.ai` sends with HTTP 401 to a request with no key (checked with
/// curl, 2026-12-11). A live account answered the same shape that day; its
/// figures are not in the repository.
@Suite("Meshy")
struct MeshyTests {
    private let context = ProfileContext(provider: .meshy, credential: "key", serverAddress: nil)

    private func fixture(_ name: String) throws -> Data {
        let url = try #require(Bundle.module.url(forResource: name, withExtension: "json", subdirectory: "Fixtures"))
        return try Data(contentsOf: url)
    }

    @Test("The balance is read in credits, and there is no ring")
    func balance() throws {
        let usage = MeshyUsageService.reading(from: try fixture("meshy-balance"), context: context)
        #expect(usage.state == .live)
        #expect(usage.account == AccountKey(.meshy))
        #expect(usage.windows.isEmpty)
        // Credits are not money: nothing for BalanceRing or a low-balance alert.
        #expect(usage.creditRemaining == nil)
        #expect(usage.creditBalance == MeshyUsageService.text(9_800))
    }

    @Test("The spendable balance is shown, not the pool's parts")
    func cappedMember() {
        // A member under a credit limit: balance is below monthly + permanent.
        let json = #"{"balance":50,"monthly_credits":600,"permanent_credits":400,"monthly_resets_at":null}"#
        let usage = MeshyUsageService.reading(from: Data(json.utf8), context: context)
        #expect(usage.creditBalance == MeshyUsageService.text(50))
    }

    @Test("A zero balance is a reading of zero, not a failure")
    func zero() {
        let json = #"{"balance":0,"monthly_credits":0,"permanent_credits":0,"monthly_resets_at":null}"#
        let usage = MeshyUsageService.reading(from: Data(json.utf8), context: context)
        #expect(usage.state == .live)
        #expect(usage.creditBalance == MeshyUsageService.text(0))
    }

    @Test("The figure is written in the reader's language")
    func wording() {
        #expect(MeshyUsageService.text(9_800).contains("800"))
    }

    @Test("A reply that can't be read", arguments: [
        "not json", "{}",
        #"{"monthly_credits":600}"#,
        #"{"balance":"100"}"#,
        #"{"balance":-1}"#,
    ])
    func unreadable(json: String) {
        let usage = MeshyUsageService.reading(from: Data(json.utf8), context: context)
        #expect(usage.state == .unavailable(.unreadableReply))
    }

    @Test("The key goes to Meshy's balance route, and a 401 is a refused key")
    func refused() async throws {
        let key = "bad-\(UUID().uuidString)"
        KeyedReplyProtocol.file(401, try fixture("meshy-unauthorized"), for: key)
        let usage = await MeshyUsageService.fetch(
            ProfileContext(provider: .meshy, credential: key, serverAddress: nil), session: KeyedReplyProtocol.session
        )
        #expect(usage.state == .unavailable(.apiKeyRefused))
        #expect(KeyedReplyProtocol.urls(for: key) == [URL(string: "https://api.meshy.ai/openapi/v2/balance")!])
    }

    @Test("A key that answers is read end to end")
    func answered() async throws {
        let key = "ok-\(UUID().uuidString)"
        KeyedReplyProtocol.file(200, try fixture("meshy-balance"), for: key)
        let usage = await MeshyUsageService.fetch(
            ProfileContext(provider: .meshy, credential: key, serverAddress: nil), session: KeyedReplyProtocol.session
        )
        #expect(usage.state == .live)
    }

    @Test("No key is asked for, not sent")
    func missingKey() async {
        let empty = ProfileContext(provider: .meshy, credential: nil, serverAddress: nil)
        #expect(await MeshyUsageService.fetch(empty).state == .unavailable(.apiKeyMissing))
    }
}
