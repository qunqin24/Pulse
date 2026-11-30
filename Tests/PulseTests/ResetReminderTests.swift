import Foundation
import Testing
@testable import Pulse

/// The reminders before a weekly reset and before a reset credit expires
/// (`ResetReminderRule`, `ResetReminderMemory`). Pure: the clock is passed in.
/// See [Docs/notifications.md](../../Docs/notifications.md#before-a-deadline).
@Suite("Reset reminders")
struct ResetReminderTests {
    private static let now = Date(timeIntervalSince1970: 1_800_000_000)
    private static let hour: TimeInterval = 3_600
    private static let day: TimeInterval = 86_400

    private static func weekly(used: Double = 0.65, resetsAt: Date?, exhausted: Bool = false,
                               scope: String? = nil, id: String = "codex.secondary_window") -> UsageWindow {
        UsageWindow(id: id, kind: .weekly, scope: scope, usedFraction: used, windowSeconds: 604_800,
                    resetsAt: resetsAt, isExhausted: exhausted)
    }

    private static func reading(
        _ windows: UsageWindow..., account: AccountKey = AccountKey(.codex),
        state: ProviderUsage.State = .live, observedAt: Date? = now
    ) -> ProviderUsage {
        ProviderUsage(account: account, windows: windows, observedAt: observedAt, state: state,
                      plan: nil, creditBalance: nil)
    }

    private static func deadline(at: Date, account: AccountKey = AccountKey(.codex)) -> ResetDeadline {
        ResetDeadline(account: account, subject: .weeklyReset(weekly(resetsAt: at)), at: at)
    }

    // MARK: - Which readings count

    @Test("A live Codex weekly limit with some left and a stated reset is a deadline")
    func liveWeeklyIsADeadline() {
        let resets = Self.now.addingTimeInterval(5 * Self.hour)
        let found = ResetReminderRule.weeklyDeadline(in: Self.reading(Self.weekly(resetsAt: resets)), now: Self.now)
        #expect(found?.at == resets)
        #expect(found?.account == AccountKey(.codex))

        // An added account is reminded about on its own.
        let work = AccountKey(.codex, slot: "work")
        let other = ResetReminderRule.weeklyDeadline(
            in: Self.reading(Self.weekly(resetsAt: resets), account: work), now: Self.now)
        #expect(other?.account == work)
        #expect(other?.key != found?.key)
    }

    @Test("Spent, full, unknown or past resets, and other providers say nothing")
    func nothingToSay() {
        let soon = Self.now.addingTimeInterval(Self.hour / 2)
        let cases: [ProviderUsage] = [
            Self.reading(Self.weekly(resetsAt: soon, exhausted: true)),
            Self.reading(Self.weekly(used: 1, resetsAt: soon)),
            Self.reading(Self.weekly(resetsAt: nil)),
            Self.reading(Self.weekly(resetsAt: Self.now.addingTimeInterval(-60))),
            Self.reading(Self.weekly(resetsAt: soon, scope: "GPT-5.3-Codex-Spark")),
            Self.reading(Self.weekly(resetsAt: soon), account: AccountKey(.claudeCode)),
        ]
        for reading in cases {
            #expect(ResetReminderRule.weeklyDeadline(in: reading, now: Self.now) == nil)
        }
    }

    @Test("Only live, dated readings no older than the cache keeps")
    func onlyLiveReadings() {
        let resets = Self.now.addingTimeInterval(Self.hour / 2)
        let window = Self.weekly(resetsAt: resets)
        #expect(ResetReminderRule.weeklyDeadline(in: Self.reading(window, state: .stale), now: Self.now) == nil)
        #expect(ResetReminderRule.weeklyDeadline(in: Self.reading(window, observedAt: nil), now: Self.now) == nil)
        let old = Self.now.addingTimeInterval(-UsageCache.maximumAge - 1)
        #expect(ResetReminderRule.weeklyDeadline(in: Self.reading(window, observedAt: old), now: Self.now) == nil)
        let recent = Self.now.addingTimeInterval(-UsageCache.maximumAge + 60)
        #expect(ResetReminderRule.weeklyDeadline(in: Self.reading(window, observedAt: recent), now: Self.now) != nil)
    }

    // MARK: - What is held between readings

    /// The held reading is cleared only by an answer that there is no account
    /// or no limit to remind about. "System proxy only" holding back when the
    /// proxy app is quit is neither: one skipped request must not cancel a
    /// reminder for a weekly reading that is still valid.
    @Test("A skipped or failed request keeps the held weekly reading; sign-out or no plan drops it")
    func heldWeeklyReading() throws {
        let resets = Self.now.addingTimeInterval(5 * Self.hour)
        let held = Self.reading(Self.weekly(resetsAt: resets))
        let cached = Self.reading(Self.weekly(resetsAt: resets), state: .stale)
        let account = AccountKey(.codex)

        let keeps: [ProviderUsage.Unavailability] = [
            .systemProxyOff, .loading, .awaitingResponse, .codexNotInstalled,
            .unreachable, .serverError, .rateLimited, .codexServerFailed, .unreadableReply,
        ]
        for reason in keeps {
            let raw = ProviderUsage.unavailable(account, reason: reason)
            let kept = ResetReminderRule.heldWeekly(held, after: cached, raw: raw)
            #expect(kept == held, "\(reason)")
            let reading = try #require(kept)
            #expect(ResetReminderRule.weeklyDeadline(in: reading, now: Self.now)?.at == resets)
        }

        let drops: [ProviderUsage.Unavailability] = [
            .signInRequired, .signedOut, .notSignedIn, .noLimitsReported, .noPlan,
        ]
        for reason in drops {
            let raw = ProviderUsage.unavailable(account, reason: reason)
            #expect(ResetReminderRule.heldWeekly(held, after: raw, raw: raw) == nil, "\(reason)")
        }

        // A live reading replaces whatever was held.
        let newer = Self.reading(Self.weekly(used: 0.8, resetsAt: resets))
        #expect(ResetReminderRule.heldWeekly(held, after: newer, raw: newer) == newer)
    }

    // MARK: - Stages

    @Test("1 day before, then 1 hour before, each once")
    func stagesOnceEach() {
        let resets = Self.now.addingTimeInterval(3 * Self.day)
        let deadline = Self.deadline(at: resets)
        var memory = ResetReminderMemory()

        var clock = resets.addingTimeInterval(-25 * Self.hour)
        #expect(memory.reminders(for: [deadline], now: clock).isEmpty)
        #expect(memory.nextCheck(for: [deadline], now: clock) == resets.addingTimeInterval(-Self.day))

        clock = resets.addingTimeInterval(-Self.day + 1)
        #expect(memory.reminders(for: [deadline], now: clock).map(\.stage) == [Self.day])
        #expect(memory.reminders(for: [deadline], now: clock.addingTimeInterval(600)).isEmpty)
        #expect(memory.nextCheck(for: [deadline], now: clock) == resets.addingTimeInterval(-Self.hour))

        clock = resets.addingTimeInterval(-Self.hour + 1)
        #expect(memory.reminders(for: [deadline], now: clock).map(\.stage) == [Self.hour])
        #expect(memory.reminders(for: [deadline], now: clock.addingTimeInterval(60)).isEmpty)
        #expect(memory.nextCheck(for: [deadline], now: clock) == nil)
    }

    @Test("Seen first inside the last hour: the 1-hour reminder alone, and the day's never follows")
    func lateFirstSighting() {
        let resets = Self.now.addingTimeInterval(30 * 60)
        let deadline = Self.deadline(at: resets)
        var memory = ResetReminderMemory()
        #expect(memory.reminders(for: [deadline], now: Self.now).map(\.stage) == [Self.hour])
        #expect(memory.reminders(for: [deadline], now: Self.now.addingTimeInterval(60)).isEmpty)
        #expect(memory.nextCheck(for: [deadline], now: Self.now) == nil)
    }

    @Test("A past deadline says nothing and is forgotten")
    func pastDeadline() {
        let resets = Self.now.addingTimeInterval(Self.hour / 2)
        var memory = ResetReminderMemory()
        _ = memory.reminders(for: [Self.deadline(at: resets)], now: Self.now)
        #expect(!memory.said.isEmpty)
        let after = resets.addingTimeInterval(1)
        #expect(memory.reminders(for: [Self.deadline(at: resets)], now: after).isEmpty)
        #expect(memory.said.isEmpty)
    }

    @Test("A reset seconds apart is the same week; a new week is said again")
    func newCycle() {
        let resets = Self.now.addingTimeInterval(Self.hour / 2)
        var memory = ResetReminderMemory()
        #expect(memory.reminders(for: [Self.deadline(at: resets)], now: Self.now).count == 1)
        // The provider's reset time wobbles by a few seconds between readings.
        #expect(memory.reminders(for: [Self.deadline(at: resets.addingTimeInterval(30))], now: Self.now).isEmpty)

        // A reset credit spent: the week starts over, a week from now.
        let next = Self.now.addingTimeInterval(7 * Self.day)
        let clock = next.addingTimeInterval(-Self.day + 1)
        #expect(memory.reminders(for: [Self.deadline(at: next)], now: clock).map(\.stage) == [Self.day])
    }

    @Test("Remembered across a relaunch, and an unknown or missing field does not throw it away")
    func persists() throws {
        let resets = Self.now.addingTimeInterval(Self.hour / 2)
        var memory = ResetReminderMemory()
        _ = memory.reminders(for: [Self.deadline(at: resets)], now: Self.now)
        var back = try JSONDecoder().decode(ResetReminderMemory.self, from: JSONEncoder().encode(memory))
        #expect(back == memory)
        #expect(back.reminders(for: [Self.deadline(at: resets)], now: Self.now.addingTimeInterval(60)).isEmpty)

        #expect(try JSONDecoder().decode(ResetReminderMemory.self, from: Data("{}".utf8)) == ResetReminderMemory())
        var object = try #require(JSONSerialization.jsonObject(with: JSONEncoder().encode(memory)) as? [String: Any])
        object["addedLater"] = ["anything": 1]
        let widened = try JSONSerialization.data(withJSONObject: object)
        #expect(try JSONDecoder().decode(ResetReminderMemory.self, from: widened) == memory)
    }

    // MARK: - Reset credits

    @Test("Only available, dated credits are read, each by its own id")
    func parsesCredits() {
        let limits: [String: Any] = ["rateLimitResetCredits": [
            "availableCount": 2,
            "credits": [
                ["id": "a", "status": "available", "expiresAt": 1_800_003_600],
                ["id": "b", "status": "used", "expiresAt": 1_800_003_600],
                ["id": "c", "status": "available"],
                ["status": "available", "title": "Bonus", "expiresAt": 1_800_090_000],
            ] as [[String: Any]],
        ] as [String: Any]]
        let credits = CodexAccountUsageService.expiringCredits(in: limits)
        #expect(credits == [
            CodexResetCredit(id: "a", expiresAt: Date(timeIntervalSince1970: 1_800_003_600)),
            CodexResetCredit(id: "Bonus@1800090000", expiresAt: Date(timeIntervalSince1970: 1_800_090_000)),
        ])
        #expect(CodexAccountUsageService.expiringCredits(in: [:]) == nil)
        #expect(CodexAccountUsageService.expiringCredits(in: ["rateLimitResetCredits": ["credits": []]]) == [])
    }

    @Test("Each credit 1 day and 1 hour before it expires, once each; an old answer says nothing")
    func creditStages() {
        let account = AccountKey(.codex)
        let first = CodexResetCredit(id: "a", expiresAt: Self.now.addingTimeInterval(Self.day - 60))
        let second = CodexResetCredit(id: "b", expiresAt: Self.now.addingTimeInterval(5 * Self.day))
        var memory = ResetReminderMemory()
        let deadlines = ResetReminderRule.creditDeadlines([first, second], for: account, readAt: Self.now, now: Self.now)
        #expect(deadlines.count == 2)

        let due = memory.reminders(for: deadlines, now: Self.now)
        #expect(due.map(\.deadline.subject) == [.creditExpiry(id: "a")])
        #expect(due.map(\.stage) == [Self.day])
        #expect(memory.reminders(for: deadlines, now: Self.now.addingTimeInterval(60)).isEmpty)
        #expect(memory.nextCheck(for: deadlines, now: Self.now) == first.expiresAt.addingTimeInterval(-Self.hour))

        let later = first.expiresAt.addingTimeInterval(-Self.hour + 1)
        let fresh = ResetReminderRule.creditDeadlines([first, second], for: account, readAt: later, now: later)
        #expect(memory.reminders(for: fresh, now: later).map(\.stage) == [Self.hour])

        // Expired already, or read longer ago than the cache keeps.
        #expect(ResetReminderRule.creditDeadlines([first], for: account, readAt: Self.now,
                                                  now: first.expiresAt.addingTimeInterval(1)).isEmpty)
        let stale = Self.now.addingTimeInterval(UsageCache.maximumAge + 1)
        #expect(ResetReminderRule.creditDeadlines([second], for: account, readAt: Self.now, now: stale).isEmpty)
    }

    /// The credit-expiry reminder switched off, then on again within the old
    /// answer's 24 hours: the credit in that answer may have been used since
    /// (the card already shows none), so nothing is judged until an answer
    /// that came after the switch went on.
    @Test("Switched back on, an answer from before says nothing; the next one is judged")
    func heldCreditsWaitForAFreshAnswer() {
        let account = AccountKey(.codex)
        let shown: Set<String> = [account.id]
        let credit = CodexResetCredit(id: "a", expiresAt: Self.now.addingTimeInterval(Self.day - 60))
        var held = HeldResetCredits()

        held.reminder(isOn: true, at: Self.now)
        held.record([credit], for: account, at: Self.now)
        #expect(held.deadlines(shown: shown, now: Self.now).count == 1)

        // Off, and the credit used meanwhile; on again two hours later.
        held.reminder(isOn: false, at: Self.now.addingTimeInterval(60))
        let back = Self.now.addingTimeInterval(2 * Self.hour)
        held.reminder(isOn: true, at: back)
        #expect(held.deadlines(shown: shown, now: back).isEmpty)

        // The fresh answer lists none, and none is said.
        held.record([], for: account, at: back.addingTimeInterval(5))
        #expect(held.deadlines(shown: shown, now: back.addingTimeInterval(5)).isEmpty)

        // A later answer listing one is judged, for a shown account only.
        let later = CodexResetCredit(id: "b", expiresAt: back.addingTimeInterval(Self.day))
        held.record([later], for: account, at: back.addingTimeInterval(10))
        #expect(held.deadlines(shown: shown, now: back.addingTimeInterval(10)).map(\.subject)
            == [.creditExpiry(id: "b")])
        #expect(held.deadlines(shown: [], now: back.addingTimeInterval(10)).isEmpty)
    }

    // MARK: - Copy

    @Test("A mark checked a few seconds late still reads as the mark")
    func timeLeftRounds() {
        #expect(UsageAlerts.timeLeft(Self.hour - 5) == UsageAlerts.timeLeft(Self.hour))
        #expect(UsageAlerts.timeLeft(Self.day - 5) == UsageAlerts.timeLeft(Self.day))
        #expect(UsageAlerts.timeLeft(25 * 60) != UsageAlerts.timeLeft(Self.hour))
        #expect(!UsageAlerts.timeLeft(10).isEmpty)
    }

    @Test("The weekly body says what is left, not what is used")
    @MainActor
    func weeklyBodySaysWhatIsLeft() {
        let window = Self.weekly(used: 0.65, resetsAt: Self.now.addingTimeInterval(Self.hour))
        let body = UsageAlerts.weeklyReminderBody(window: window, at: Self.now.addingTimeInterval(Self.hour), now: Self.now)
        #expect(body.contains("35%"))
    }

    // MARK: - Settings

    @Test("Off by default; on, they want permission but track no reading as a usage alert")
    @MainActor
    func settings() {
        let (defaults, cleanup) = TestDefaults.make("ResetReminders")
        defer { cleanup() }
        let settings = AppSettings(defaults: defaults)
        #expect(!settings.alertsBeforeWeeklyReset && !settings.alertsBeforeCreditExpiry)
        #expect(!settings.wantsAlerts)

        settings.alertsBeforeWeeklyReset = true
        #expect(settings.wantsAlerts)
        #expect(!settings.wantsUsageAlerts)
        settings.alertsBeforeWeeklyReset = false
        settings.alertsBeforeCreditExpiry = true
        #expect(settings.wantsAlerts)

        let back = AppSettings.restoredSettings(from: defaults, detected: [], scan: ExtensionCatalog.Scan())
        #expect(back.alertsBeforeCreditExpiry)
        #expect(!back.alertsBeforeWeeklyReset)
    }

    @Test("The credits are read for the card's row or for the reminder, and never for Codex switched off")
    @MainActor
    func creditReadGate() {
        let (defaults, cleanup) = TestDefaults.make("ResetReminderGate")
        defer { cleanup() }
        let settings = AppSettings(enabledAccounts: ["codex", "claudeCode"], defaults: defaults)
        #expect(!settings.cardParts(for: AccountKey(.codex)).contains(.resetCredits))
        #expect(!settings.readsCodexResetCredits)

        settings.alertsBeforeCreditExpiry = true
        #expect(settings.readsCodexResetCredits, "the reminder alone is reason enough")

        settings.alertsBeforeCreditExpiry = false
        settings.showsCodexResetCredits = true
        #expect(settings.readsCodexResetCredits, "and so is the card's row")

        settings.alertsBeforeCreditExpiry = true
        settings.setEnabled(false, for: AccountKey(.codex))
        #expect(!settings.readsCodexResetCredits)
    }
}
