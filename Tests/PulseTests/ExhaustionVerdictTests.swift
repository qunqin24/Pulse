import Foundation
import Testing
@testable import Pulse

/// A limit at 100% that the provider says is still usable is drawn and
/// announced as full, never as spent. Where the provider says nothing either
/// way, 100% still reads as spent, as it always has.
/// See [Docs/refresh-and-data.md](../../Docs/refresh-and-data.md#spent-is-the-providers-word).
@Suite("Exhaustion verdict")
struct ExhaustionVerdictTests {
    private static let now = Date(timeIntervalSince1970: 1_800_000_000)

    private static func alerts(for reading: ProviderUsage) -> [UsageAlert.Kind] {
        var memory = AlertMemory()
        return memory.alerts(
            for: reading, raw: reading.state, as: reading.account, threshold: .ninety,
            announcesReset: false, announcesFailure: false, lowBalance: nil,
            staleMeansFailure: false, now: now
        ).map(\.kind)
    }

    private static func live(_ windows: [UsageWindow], account: AccountKey) -> ProviderUsage {
        ProviderUsage(account: account, windows: windows, observedAt: now, state: .live,
                      plan: nil, creditBalance: nil)
    }

    // MARK: - The readers that know

    @Test("TrustedRouter: an alert-only limit at zero is full, not spent, on the ring and in notifications")
    func trustedRouterAlertOnly() throws {
        let context = ProfileContext(provider: .trustedRouter, credential: "key", serverAddress: nil)
        let json = #"{"data":{"limit_microdollars":10000000,"limit_remaining_microdollars":0,"budget_alert_only":true}}"#
        let usage = TrustedRouterUsageService.reading(from: Data(json.utf8), context: context)
        let window = try #require(usage.windows.first)
        #expect(window.usedFraction == 1)
        #expect(window.percentValue() == 100)
        #expect(!UsageTint.isSpent(window))
        let said = Self.alerts(for: Self.live(usage.windows, account: usage.account))
        #expect(said == [.approaching(percent: 90)])
    }

    @Test("TrustedRouter: an enforced limit at zero is still spent")
    func trustedRouterEnforced() throws {
        let context = ProfileContext(provider: .trustedRouter, credential: "key", serverAddress: nil)
        let json = #"{"data":{"limit_microdollars":10000000,"limit_remaining_microdollars":0,"budget_alert_only":false}}"#
        let usage = TrustedRouterUsageService.reading(from: Data(json.utf8), context: context)
        let window = try #require(usage.windows.first)
        #expect(UsageTint.isSpent(window))
        #expect(Self.alerts(for: Self.live(usage.windows, account: usage.account)) == [.spent])
    }

    @Test("Helmcode: the plan used up with a bought pack left is full, not spent; with no remainder stated, 100% is spent as before")
    func helmcodePacks() throws {
        let context = ProfileContext(provider: .helmcode, credential: "x", serverAddress: nil)
        func reading(_ json: String) throws -> ProviderUsage {
            guard case .metered(let credits) = HelmcodeUsageService.Credits.read(Data(json.utf8)) else {
                throw CancellationError()
            }
            return HelmcodeUsageService.reading(credits, context: context, now: Self.now)
        }
        let pack = try reading(#"{"enabled":true,"allowanceCredits":100,"usedCredits":100,"remainingCredits":0,"packCredits":5}"#)
        let packWindow = try #require(pack.windows.first)
        #expect(!UsageTint.isSpent(packWindow))
        #expect(Self.alerts(for: pack) == [.approaching(percent: 90)])

        let spent = try reading(#"{"enabled":true,"allowanceCredits":100,"usedCredits":100,"remainingCredits":0}"#)
        #expect(UsageTint.isSpent(spent.windows.first))
        #expect(Self.alerts(for: spent) == [.spent])

        // Helmcode said nothing about what is left: unchanged, 100% is spent.
        let silent = try reading(#"{"enabled":true,"allowanceCredits":100,"usedCredits":100}"#)
        #expect(UsageTint.isSpent(silent.windows.first))
        #expect(Self.alerts(for: silent) == [.spent])
    }

    @Test("WorkBuddy: the reward credits used up while the allowance has room is full, not spent")
    func workBuddyRewards() throws {
        let context = ProfileContext(provider: .workBuddy, credential: "x=1", serverAddress: nil)
        let summary = try #require(WorkBuddyUsageService.Summary.read(Data(#"""
        {"Packages":[{"CycleTotalCapacity":"500","CycleRemainCapacity":"200","CapacityUnit":"credits"}],
         "CreditGroups":[{"Kind":"benefit","CapacityUnit":"credits","CycleTotalCapacity":"100","CycleRemainCapacity":"0"}]}
        """#.utf8)))
        let usage = WorkBuddyUsageService.reading(summary, reset: nil, rewardGrants: [], context: context, now: Self.now)
        let rewards = try #require(usage.windows.first { $0.id == "workbuddy.rewards" })
        #expect(rewards.usedFraction == 1)
        #expect(!UsageTint.isSpent(rewards))
        #expect(!Self.alerts(for: usage).contains(.spent))
    }

    // MARK: - Everyone else

    @Test("A provider that states no verdict: 100% is spent, as it always was")
    func silentProviderUnchanged() {
        let window = UsageWindow(id: "weekly", kind: .weekly, scope: nil, usedFraction: 1,
                                 windowSeconds: 604_800, resetsAt: nil)
        #expect(UsageTint.isSpent(window))
        #expect(Self.alerts(for: Self.live([window], account: AccountKey(.claudeCode))) == [.spent])
    }
}
