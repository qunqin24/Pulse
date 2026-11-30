import Foundation
import Testing
@testable import Pulse

/// Tripo's `GET /v3/account/balance`: available and reserved credits.
///
/// **The fixtures are second-hand**: the success body is the example in
/// Tripo's API reference (Account Management, Billing), and the refusal is
/// the body `openapi.tripo3d.ai` sends with HTTP 401 to a request with no key
/// (checked with curl, 2026-11-30). Neither comes from a live account.
@Suite("Tripo")
struct TripoTests {
    private let context = ProfileContext(provider: .tripo, credential: "key", serverAddress: nil)

    private func fixture(_ name: String) throws -> Data {
        let url = try #require(Bundle.module.url(forResource: name, withExtension: "json", subdirectory: "Fixtures"))
        return try Data(contentsOf: url)
    }

    @Test("The balance is read in credits, with the reserved credits beside it, and no ring")
    func balance() throws {
        let usage = TripoUsageService.reading(from: try fixture("tripo-balance"), context: context)
        #expect(usage.state == .live)
        #expect(usage.account == AccountKey(.tripo))
        #expect(usage.windows.isEmpty)
        // Credits are not money: nothing for BalanceRing or a low-balance alert.
        #expect(usage.creditRemaining == nil)
        #expect(usage.creditBalance == TripoUsageService.text(10_000, reserved: 200))
    }

    @Test("Nothing reserved is not mentioned")
    func nothingReserved() {
        let json = #"{"code":0,"data":{"balance":41465.00,"frozen":0.00}}"#
        let usage = TripoUsageService.reading(from: Data(json.utf8), context: context)
        #expect(usage.creditBalance == TripoUsageService.text(41_465, reserved: nil))
    }

    @Test("A zero balance is a reading of zero, not a failure")
    func zero() {
        let json = #"{"code":0,"data":{"balance":0,"frozen":0}}"#
        let usage = TripoUsageService.reading(from: Data(json.utf8), context: context)
        #expect(usage.state == .live)
        #expect(usage.creditBalance == TripoUsageService.text(0, reserved: nil))
    }

    @Test("The figures are written in the reader's language")
    func wording() {
        let text = TripoUsageService.text(9_800, reserved: 200)
        #expect(text.contains("200"))
        #expect(TripoUsageService.text(0.5, reserved: nil).contains("5"))
    }

    @Test("A reply with a non-zero code is the service's error")
    func failedReply() {
        let json = #"{"code":1000,"status":"error","message":"Unknown error on server side"}"#
        #expect(TripoUsageService.reading(from: Data(json.utf8), context: context).state == .unavailable(.serverError))
    }

    @Test("A reply that can't be read", arguments: [
        "not json", "{}", #"{"code":0}"#,
        #"{"code":0,"data":{"frozen":1}}"#,
        #"{"code":0,"data":{"balance":"100"}}"#,
        #"{"code":0,"data":{"balance":-1}}"#,
    ])
    func unreadable(json: String) {
        let usage = TripoUsageService.reading(from: Data(json.utf8), context: context)
        #expect(usage.state == .unavailable(.unreadableReply))
    }

    @Test("The key goes to Tripo's balance route, and a 401 is a refused key")
    func refused() async throws {
        let key = "bad-\(UUID().uuidString)"
        KeyedReplyProtocol.file(401, try fixture("tripo-unauthorized"), for: key)
        let usage = await TripoUsageService.fetch(
            ProfileContext(provider: .tripo, credential: key, serverAddress: nil), session: KeyedReplyProtocol.session
        )
        #expect(usage.state == .unavailable(.apiKeyRefused))
        #expect(KeyedReplyProtocol.urls(for: key) == [URL(string: "https://openapi.tripo3d.ai/v3/account/balance")!])
    }

    @Test("A key that answers is read end to end")
    func answered() async throws {
        let key = "ok-\(UUID().uuidString)"
        KeyedReplyProtocol.file(200, try fixture("tripo-balance"), for: key)
        let usage = await TripoUsageService.fetch(
            ProfileContext(provider: .tripo, credential: key, serverAddress: nil), session: KeyedReplyProtocol.session
        )
        #expect(usage.state == .live)
    }

    @Test("No key is asked for, not sent")
    func missingKey() async {
        let empty = ProfileContext(provider: .tripo, credential: nil, serverAddress: nil)
        #expect(await TripoUsageService.fetch(empty).state == .unavailable(.apiKeyMissing))
    }
}
