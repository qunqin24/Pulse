import Foundation
import Testing
@testable import Pulse

/// Burn-rate forecast rules: the pace is measured at the moment the figures
/// were observed, a stale cache says nothing, and a projection whose window
/// has reset or whose exhaustion moment has passed is not carried forward.
@Suite("Burn rate forecast")
struct BurnRateTests {
    private let t0 = Date(timeIntervalSince1970: 1_000_000)

    private func makeWindow(used: Double, resetsAfter: TimeInterval) -> UsageWindow {
        UsageWindow(
            id: "window",
            kind: .fiveHour,
            scope: nil,
            usedFraction: used,
            windowSeconds: 5 * 3600,
            resetsAt: t0.addingTimeInterval(resetsAfter),
            reportsLength: true
        )
    }

    @Test("The pace uses the observation time, not the later wall clock")
    func usesObservationMoment() throws {
        // 25% used one hour into a five-hour window: a quarter of the window
        // per hour, so it runs out in three hours — before the reset four
        // hours away, but beyond the two-hour horizon.
        let window = makeWindow(used: 0.25, resetsAfter: 4 * 3600)
        let later = t0.addingTimeInterval(1800)

        let reading = try #require(BurnRate.reading(for: window, observedAt: t0, now: later))
        #expect(reading.exhaustsBeforeReset)
        #expect(reading.timeToExhaustion == nil)
        let closer = BurnRate.reading(for: window, observedAt: t0, now: t0.addingTimeInterval(4200))
        #expect(closer?.timeToExhaustion == 6600)

        // Recomputing the same figures against the later clock would call it
        // comfortable instead, which is the drift this anchors.
        let drifted = BurnRate.reading(for: window, now: later)
        #expect(drifted?.exhaustsBeforeReset == false)
    }

    @Test("Time to exhaustion counts down from now and disappears once past")
    func expiresWhenPredictedMomentPasses() throws {
        // 50% used one hour into a five-hour window: 0.5 per hour, so the
        // remaining half runs out one hour after the observation.
        let window = makeWindow(used: 0.5, resetsAfter: 4 * 3600)
        let afterTenMinutes = try #require(
            BurnRate.reading(for: window, observedAt: t0, now: t0.addingTimeInterval(600))
        )
        #expect(afterTenMinutes.timeToExhaustion == 3000)
        #expect(afterTenMinutes.exhaustsBeforeReset)

        let afterFiftyNineMinutes = try #require(
            BurnRate.reading(for: window, observedAt: t0, now: t0.addingTimeInterval(59 * 60))
        )
        #expect(afterFiftyNineMinutes.timeToExhaustion == 60)

        #expect(BurnRate.reading(for: window, observedAt: t0, now: t0.addingTimeInterval(3600)) == nil)
        #expect(BurnRate.reading(for: window, observedAt: t0, now: t0.addingTimeInterval(2 * 3600)) == nil)
    }

    @Test("A window that reset since the observation says nothing")
    func windowResetExpiresPrediction() {
        let window = makeWindow(used: 0.25, resetsAfter: 4 * 3600)
        #expect(BurnRate.reading(for: window, observedAt: t0, now: t0.addingTimeInterval(4 * 3600 + 1)) == nil)
        #expect(BurnRate.reading(for: window, observedAt: t0, now: t0.addingTimeInterval(4 * 3600)) == nil)
    }

    @Test("Stale cache readings provide no forecast; live ones still do")
    func staleCacheWithheld() throws {
        let window = makeWindow(used: 0.5, resetsAfter: 4 * 3600)
        let now = t0.addingTimeInterval(600)
        func usage(_ state: ProviderUsage.State) -> ProviderUsage {
            ProviderUsage(
                account: AccountKey(.claudeCode),
                windows: [window],
                observedAt: t0,
                state: state,
                plan: nil,
                creditBalance: nil
            )
        }
        let live = try #require(BurnRate.reading(for: usage(.live), window: window, now: now))
        #expect(live.timeToExhaustion == 3000)
        #expect(BurnRate.reading(for: usage(.stale), window: window, now: now) == nil)
        #expect(BurnRate.reading(for: usage(.unavailable(.unreachable)), window: window, now: now) == nil)
    }

    @Test("A live reading observed now keeps the existing result")
    func liveAtObservationUnchanged() {
        let window = makeWindow(used: 0.25, resetsAfter: 4 * 3600)
        #expect(BurnRate.reading(for: window, observedAt: t0, now: t0) == BurnRate.reading(for: window, now: t0))
    }
}
