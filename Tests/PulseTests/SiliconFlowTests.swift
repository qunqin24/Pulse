import Foundation
import Testing
@testable import Pulse

/// SiliconFlow's international `GET /v1/user/info`: the prepaid balance.
///
/// **The fixtures are second-hand**: the success body is the example in
/// SiliconFlow's API reference ("Retrieve user info"), and the refusal is the
/// body `api.siliconflow.com` sends with HTTP 401 to a request with no valid
/// token (checked with curl, no key, 2026-11-30). Neither comes from a live
/// account. They pin the shape Pulse reads; they do not prove it is right.
@Suite("SiliconFlow")
struct SiliconFlowTests {
    private let context = ProfileContext(provider: .siliconFlow, credential: "key", serverAddress: nil)

    private func fixture(_ name: String) throws -> Data {
        let url = try #require(Bundle.module.url(forResource: name, withExtension: "json", subdirectory: "Fixtures"))
        return try Data(contentsOf: url)
    }

    @Test("The total balance is read in US dollars, as money and nothing else")
    func balance() throws {
        let usage = SiliconFlowUsageService.reading(from: try fixture("siliconflow-user-info"), context: context)
        #expect(usage.state == .live)
        #expect(usage.account == AccountKey(.siliconFlow))
        // No allowance: the ring, if any, is BalanceRing's.
        #expect(usage.windows.isEmpty)
        #expect(usage.creditRemaining == ProviderUsage.CreditAmount(amount: 88.88, currency: "USD"))
        #expect(usage.creditBalance == Money.reported(88.88, code: "USD"))
    }

    @Test("A zero balance is zero, and a balance below zero is kept as reported")
    func zeroAndOverdue() {
        let zero = #"{"code":20000,"message":"OK","status":true,"data":{"balance":"0","chargeBalance":"0","totalBalance":"0.00"}}"#
        #expect(SiliconFlowUsageService.reading(from: Data(zero.utf8), context: context).creditRemaining
            == ProviderUsage.CreditAmount(amount: 0, currency: "USD"))
        let overdue = #"{"code":20000,"message":"OK","status":true,"data":{"totalBalance":"-1.25"}}"#
        #expect(SiliconFlowUsageService.reading(from: Data(overdue.utf8), context: context).creditRemaining?.amount == -1.25)
    }

    @Test("A balance written as a number is read too")
    func numericBalance() {
        let json = #"{"code":20000,"status":true,"data":{"totalBalance":12.5}}"#
        #expect(SiliconFlowUsageService.reading(from: Data(json.utf8), context: context).creditRemaining?.amount == 12.5)
    }

    @Test("SiliconFlow's invalid-token code is a refused key, even in a 200")
    func invalidToken() throws {
        let usage = SiliconFlowUsageService.reading(from: try fixture("siliconflow-invalid-token"), context: context)
        #expect(usage.state == .unavailable(.apiKeyRefused))
    }

    @Test("A reply that says it failed is the service's error")
    func failedReply() {
        let json = #"{"code":20092,"message":"refused","status":false,"data":null}"#
        #expect(SiliconFlowUsageService.reading(from: Data(json.utf8), context: context).state == .unavailable(.serverError))
    }

    @Test("A reply that can't be read", arguments: [
        "not json", "{}", #"{"code":20000,"status":true}"#,
        #"{"code":20000,"status":true,"data":{"totalBalance":"lots"}}"#,
        #"{"code":20000,"status":true,"data":{"balance":"0.88"}}"#,
        #"{"code":"20000","status":true,"data":{"totalBalance":"1"}}"#,
    ])
    func unreadable(json: String) {
        let usage = SiliconFlowUsageService.reading(from: Data(json.utf8), context: context)
        #expect(usage.state == .unavailable(.unreadableReply))
    }

    @Test("The key goes to the international host only, and a 401 is a refused key")
    func refused() async throws {
        let key = "bad-\(UUID().uuidString)"
        KeyedReplyProtocol.file(401, try fixture("siliconflow-invalid-token"), for: key)
        let usage = await SiliconFlowUsageService.fetch(
            ProfileContext(provider: .siliconFlow, credential: key, serverAddress: nil), session: KeyedReplyProtocol.session
        )
        #expect(usage.state == .unavailable(.apiKeyRefused))
        #expect(KeyedReplyProtocol.urls(for: key) == [URL(string: "https://api.siliconflow.com/v1/user/info")!])
    }

    @Test("A key that answers is read end to end")
    func answered() async throws {
        let key = "ok-\(UUID().uuidString)"
        KeyedReplyProtocol.file(200, try fixture("siliconflow-user-info"), for: key)
        let usage = await SiliconFlowUsageService.fetch(
            ProfileContext(provider: .siliconFlow, credential: key, serverAddress: nil), session: KeyedReplyProtocol.session
        )
        #expect(usage.creditRemaining?.amount == 88.88)
    }

    @Test("No key is asked for, not sent")
    func missingKey() async {
        let empty = ProfileContext(provider: .siliconFlow, credential: "", serverAddress: nil)
        #expect(await SiliconFlowUsageService.fetch(empty).state == .unavailable(.apiKeyMissing))
    }
}
