import Foundation
import Testing
@testable import Pulse

/// omp pass's usage (issue #147).
///
/// **The fixture is second-hand**: the body omp's own tests read
/// (can1357/oh-my-pi, `stencil-usage.test.ts`, MIT), not a captured reply.
@Suite("omp pass")
struct OmpPassTests {
    private let context = ProfileContext(provider: .ompPass, credential: "key", serverAddress: nil)

    private func reading(_ json: String) -> ProviderUsage {
        OmpPassUsageService.reading(from: Data(json.utf8), context: context)
    }

    @Test("Both windows are read as reported, with the plan's name")
    func limits() throws {
        let url = try #require(Bundle.module.url(forResource: "omp-pass-usage", withExtension: "json", subdirectory: "Fixtures"))
        let usage = OmpPassUsageService.reading(from: try Data(contentsOf: url), context: context)
        #expect(usage.state == .live)
        #expect(usage.account == AccountKey(.ompPass))
        #expect(usage.plan == "omp pass Pro")
        #expect(usage.windows.map(\.kind) == [.fiveHour, .weekly])
        #expect(usage.windows.map(\.usedFraction) == [0.42, 0.93])
        #expect(usage.windows.map(\.resetsAt) == [1_900_000_000, 1_900_500_000].map { Date(timeIntervalSince1970: $0) })
        #expect(usage.windows.map(\.isExhausted) == [false, false])
    }

    @Test("The service's word that a window is spent counts, and so does a full one")
    func spent() {
        let usage = reading(#"{"windows":{"rolling5h":{"usedFraction":0.998,"state":"exhausted"},"weekly7d":{"usedFraction":1,"resetsAt":1900000000000}}}"#)
        #expect(usage.windows.map(\.isExhausted) == [true, true])
        #expect(usage.windows[0].resetsAt == nil)
        #expect(usage.windows[1].resetsAt == Date(timeIntervalSince1970: 1_900_000_000), "milliseconds")
        #expect(usage.plan == nil)
    }

    @Test("An account without a pass has no plan", arguments: ["none", "canceled"])
    func noPass(status: String) {
        let usage = reading(#"{"plan":{"status":"\#(status)"},"windows":{"rolling5h":{"usedFraction":0}}}"#)
        #expect(usage.state == .unavailable(.noPlan))
    }

    @Test("A figure that isn't one is left off, and nothing left is no limits", arguments: [
        #"{"windows":{"rolling5h":{"usedFraction":-1},"weekly7d":{"state":"ok"}}}"#,
        #"{"plan":{"status":"active"}}"#,
        #"{"plan":{"status":"active","exempt":false}}"#,
        #"{"plan":{"status":"active","exempt":"later"}}"#,
    ])
    func noFigures(json: String) {
        #expect(reading(json).state == .unavailable(.noLimitsReported))
    }

    @Test("An unmetered account has no limits, and the ones kept from before go, for good")
    func exempt() async throws {
        let file = FileManager.default.temporaryDirectory.appendingPathComponent("omp-exempt-\(UUID().uuidString).json")
        defer { try? FileManager.default.removeItem(at: file) }
        let cache = UsageCache(file: file)
        let spent = OmpPassUsageService.reading(
            from: Data(#"{"windows":{"weekly7d":{"usedFraction":1,"state":"exhausted"}}}"#.utf8), context: context, now: Date())
        #expect(await cache.reconciled(spent, rust: false).windows.map(\.usedFraction) == [1])
        // A reply with nothing in it says nothing about the limits: the kept ones stay.
        #expect(await cache.reconciled(reading(#"{"plan":{"status":"active"}}"#), rust: false).windows.count == 1)

        let exempt = reading(#"{"plan":{"status":"active","exempt":true},"windows":{}}"#)
        #expect(exempt.state == .unavailable(.noPlan))
        #expect(await cache.reconciled(exempt, rust: false).windows.isEmpty)
        #expect(await UsageCache(file: file).lastReading(for: AccountKey(.ompPass), rust: false) == nil)
        // One with windows all the same shows them.
        #expect(reading(#"{"plan":{"exempt":true},"windows":{"weekly7d":{"usedFraction":0.2}}}"#).windows.count == 1)
    }

    @Test("A reply of another shape can't be read", arguments: ["not json", "{}", #"{"windows":{"rolling5h":{"usedFraction":"0.4"}}}"#])
    func unreadable(json: String) {
        #expect(reading(json).state == .unavailable(.unreadableReply))
    }

    @Test("No key is asked for, not sent")
    func missingKey() async {
        let empty = ProfileContext(provider: .ompPass, credential: "  ", serverAddress: nil)
        #expect(await OmpPassUsageService.fetch(empty).state == .unavailable(.apiKeyMissing))
    }
}
