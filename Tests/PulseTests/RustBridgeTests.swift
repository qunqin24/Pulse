import Foundation
import Testing
@testable import Pulse

struct RustBridgeTests {
    @Test @MainActor func editorLoginIsDistinctFromPulseLogin() async {
        let (defaults, cleanup) = TestDefaults.make("RustEditorLogin")
        defer { cleanup() }
        let settings = AppSettings(enabledAccounts: ["cursor", "grokBot"], defaults: defaults)
        let services = LiveUsageServices(settings: settings, appServer: CodexAppServer())
        let cursor = AccountKey(.cursor), bot = AccountKey(.grokBot)
        settings.setSource(.savedLogin, for: bot)
        let missing = await services.rustFetch(for: cursor, key: nil, editorLogin: { .absent })()
        let absent = await services.rustFetch(for: bot, key: nil, editorLogin: { .absent })()
        let expired = await services.rustFetch(for: bot, key: nil, editorLogin: { .token("invalid") })()
        #expect(missing.state == .unavailable(.cursorSignInRequired))
        #expect(absent.state == .unavailable(.notSignedIn))
        #expect(expired.state == .unavailable(.cursorLoginExpired))
    }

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

    @Test(arguments: ["12.30", "2500.125"], ["en_US", "ru_RU"])
    func additionalAccountAndCredits(balance: String, language: String) async throws {
        let account = AccountKey(.codex, slot: "fixture")
        let key = UUID().uuidString
        let body = Data(#"{"credits":{"balance":"\#(balance)"},"rate_limit":{"primary_window":{"used_percent":14,"limit_window_seconds":18000}}}"#.utf8)
        KeyedReplyProtocol.file(200, body, for: key)
        var inputs = ProviderInputs()
        inputs.session = KeyedReplyProtocol.session
        inputs.home = { "/nonexistent" }
        inputs.readOnly = true
        inputs.creditLocale = Locale(identifier: language)
        let (result, expected) = await ProviderInputs.$current.withValue(inputs) {
            let reading = await RustBridge.read(RustBridge.request(account, source: .endpoint), for: account) { key }
            return (reading, CodexUsageService.creditBalance(["balance": balance]))
        }
        #expect(result.account == account)
        #expect(result.comparisonCredits == Double(balance))
        #expect(result.creditBalance == expected)
        if balance == "12.30" {
            #expect(result.creditBalance == (language == "en_US" ? "12.3" : "12,3"))
        }
        #expect(result.windows.first?.usedFraction == 0.14)
        let data = Data(#"{"rateLimitResetCredits":{"availableCount":3}}"#.utf8)
        let bytes = try #require(RustBridge.core.codexDetails(usage: nil, limits: data))
        let object = try JSONSerialization.jsonObject(with: bytes) as? [String: Any]
        #expect(object?["count"] as? Int == 3)
    }
}
