import Foundation
import Testing
@testable import Pulse

/// Extreme token counts in the recap and activity figures: a sum that would
/// overflow an `Int` keeps the count already established instead of trapping
/// the process, and the shares worked out from those counts stay finite.
@Suite("Activity overflow")
struct ActivityOverflowTests {
    private static let calendar: Calendar = {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(identifier: "UTC")!
        calendar.firstWeekday = 2
        calendar.minimumDaysInFirstWeek = 4
        return calendar
    }()

    private static let huge = Int.max

    private static func date(_ year: Int, _ month: Int, _ day: Int, hour: Int = 0) -> Date {
        calendar.date(from: DateComponents(year: year, month: month, day: day, hour: hour))!
    }

    private static func day(_ date: Date, _ tokens: Int) -> Recap.Day {
        Recap.Day(date: date, tokens: tokens, cost: nil)
    }

    private static func recap(
        days: [Recap.Day],
        hours: [Int]? = nil,
        tokens: Int? = nil,
        cost: Double? = nil
    ) -> Recap {
        Recap(
            period: .month(year: 2026, month: 9), start: date(2026, 9, 1), end: date(2026, 10, 1),
            isInProgress: false, tokens: tokens ?? days.map(\.tokens).max() ?? 0,
            cost: cost, unpricedTokens: 0, previousTokens: nil,
            activeDays: days.filter { $0.tokens > 0 }.count, elapsedDays: days.count, sessions: 1,
            days: days, months: [], hours: hours, peakHour: nil, lateShare: nil, latestMinute: nil,
            lateNights: 0, persona: nil, models: [], agents: [], projects: [], cacheHitRate: nil,
            cacheSavings: nil, currentStreak: 0, longestStreak: 0, busiestDay: nil, currency: "USD",
            isPartial: false, calendar: calendar
        )
    }

    private static func ledger(_ days: [(Date, Int)]) -> UsageLedger {
        UsageLedger(
            origin: .localTranscripts,
            days: days.map { LedgerDay(date: $0.0, tokens: $0.1, cost: 0, unpricedTokens: 0, models: [:]) },
            earliest: days.map(\.0).min(), unpricedModels: [], modelNames: [:], slots: []
        )
    }

    @Test("An unrepresentable hour total cannot produce a measured share")
    func recapHoursOverflow() {
        var hours = [Int](repeating: 0, count: 24)
        hours[0] = Self.huge
        hours[1] = 1
        #expect(Recap.busiestHours(in: hours) == nil)
        #expect(Recap.Persona.of(hours: hours) == nil)
    }

    @Test("Invalid averages and weekday shares are withheld")
    func insightsTotalsOverflow() {
        // Tue 1 and Tue 8 share a weekday; Sat 5 and Sat 12 share the weekend.
        let days = [
            Self.day(Self.date(2026, 9, 1), Self.huge),
            Self.day(Self.date(2026, 9, 5), Self.huge),
            Self.day(Self.date(2026, 9, 8), 10),
            Self.day(Self.date(2026, 9, 12), 5),
        ]
        let recap = Self.recap(days: days, tokens: Self.huge, cost: 3)
        let insights = RecapInsights(recap)

        let averages = insights.weekdayAverages
        #expect(averages[1] == nil)
        #expect(averages[5] == nil)
        #expect(insights.tokensPerActiveDay == Self.huge / 4)

        #expect(insights.workSplit == nil)
        #expect(insights.costPerMillion?.isFinite == true)
        #expect(insights.costPerActiveDay?.isFinite == true)
    }

    @Test("Week and quarter totals keep the count before overflow and their shares stay finite")
    func insightsWeekAndQuarterOverflow() throws {
        let days = [
            Self.day(Self.date(2026, 9, 1), Self.huge),
            Self.day(Self.date(2026, 9, 2), 10),
        ]
        var hours = [Int](repeating: 0, count: 24)
        hours[0] = Self.huge
        hours[1] = 1
        let insights = RecapInsights(Self.recap(days: days, hours: hours, tokens: Self.huge, cost: 2))

        let weeks = insights.weeks
        #expect(weeks.count == 1)
        #expect(weeks[0].tokens == Self.huge)
        #expect(insights.busiestWeek == 0)

        #expect(insights.quarters == nil)
        #expect(insights.leadingQuarter == nil)
    }

    @Test("Token activity day, week, running and total sums keep the count before overflow")
    func tokenActivityOverflow() throws {
        let now = Self.date(2026, 10, 5, hour: 15)
        let day = Self.date(2026, 9, 1)
        // Both agents carry the same overflowing value, so either ledger order
        // keeps that value as the day's total.
        let half = Self.huge / 2 + 1
        let sameDay = TokenActivity.of(
            [
                .claudeCode: Self.ledger([(day, half)]),
                .codex: Self.ledger([(day, half)]),
            ],
            now: now, calendar: Self.calendar
        )
        #expect(sameDay.weeks.flatMap(\.drawn).first { $0.date == day }?.tokens == half)
        #expect(sameDay.weeks.first { $0.days.contains { $0?.date == day } }?.tokens == half)
        #expect(sameDay.total == half)
        #expect(sameDay.hasPartialCounts)
        #expect(sameDay.points.last?.running == half)

        let next = Self.date(2026, 9, 2)
        let spread = TokenActivity.of(
            [.claudeCode: Self.ledger([(day, Self.huge), (next, 10)])],
            now: now, calendar: Self.calendar
        )
        // The week, running line and total all count the same admitted days.
        #expect(spread.weeks.first { $0.days.contains { $0?.date == day } }?.tokens == Self.huge)
        #expect(spread.points.first { $0.date == next }?.running == Self.huge)
        #expect(spread.total == Self.huge)
        #expect(spread.hasPartialCounts)
        #expect(spread.points.last?.running == Self.huge)
    }
}
