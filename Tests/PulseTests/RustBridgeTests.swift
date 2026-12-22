import Foundation
import Testing
@testable import Pulse

struct RustBridgeTests {
    @Test func accountScopedRequest() async throws {
        let account = AccountKey(.openCodeGo)
        let key = UUID().uuidString
        let body = Data(#"{"usage":{"rolling":{"status":"ok","percent":42.5,"resetsAt":"2030-01-01T00:00:00Z"}}}"#.utf8)
        KeyedReplyProtocol.file(200, body, for: key)
        var inputs = ProviderInputs()
        inputs.session = KeyedReplyProtocol.session
        inputs.home = { "/nonexistent" }
        let result = await ProviderInputs.$current.withValue(inputs) {
            await ResponseLog.capture {
                await RustBridge.read(RustBridge.request(account, source: .apiKey), for: account) { key }
            }
        }
        #expect(result.state == .live)
        #expect(result.windows.first?.usedFraction == 0.425)
        #expect(result.responses.count == 1)
        #expect(KeyedReplyProtocol.urls(for: key).count == 1)
        let bytes = try #require(RustReading.encode(result))
        #expect(RustReading.decode(bytes, for: AccountKey(.codex)) == nil)
    }

    @Test func notifyOnce() {
        let window = UsageWindow(id: "5h", kind: .fiveHour, scope: nil, usedFraction: 0.81,
                                 windowSeconds: 18000, resetsAt: Date().addingTimeInterval(60))
        let usage = ProviderUsage(account: AccountKey(.claudeCode), windows: [window], observedAt: Date(),
                                  state: .live, plan: nil, creditBalance: nil)
        var memory = AlertMemory()
        func observe() -> [UsageAlert]? {
            RustBridge.alerts(memory: &memory, reading: usage, raw: usage, threshold: .eighty,
                              reset: false, failure: false, low: nil, stale: false, now: Date())
        }
        #expect(observe()?.first?.kind == .approaching(percent: 80))
        #expect(observe() == [])
    }
}
