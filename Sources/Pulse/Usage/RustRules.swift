// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation
import PulseRust

/// The judgements around the card from the Rust core: reminders, outages, the
/// window starter, the recap notice, diagnostics, `--json` and the curve.
/// Swift keeps the state and the files. Nil means Swift answers instead.
enum RustRules {
    private static func seconds(_ date: Date) -> Double { date.timeIntervalSinceReferenceDate }
    private static func date(_ seconds: Double) -> Date { Date(timeIntervalSinceReferenceDate: seconds) }

    // MARK: Reset reminders

    /// The outer optional is whether the core answered.
    static func weeklyDeadline(in reading: ProviderUsage, now: Date) -> ResetDeadline?? {
        guard let data = RustReading.encode(reading),
              let answer = PulseRust.weeklyDeadline(reading: data, now: seconds(now)) else { return nil }
        RustMode.used("weeklyDeadline")
        guard let id = answer.windowId,
              let window = reading.windows.first(where: { $0.id == id && $0.kind == .weekly && $0.scope == nil })
        else { return .some(nil) }
        return ResetDeadline(account: reading.account, subject: .weeklyReset(window), at: date(answer.at))
    }

    static func dropsHeldWeekly(_ reason: ProviderUsage.Unavailability) -> Bool? {
        guard let drops = PulseRust.dropsHeldWeekly(reason: reason.rawValue) else { return nil }
        RustMode.used("dropsHeldWeekly")
        return drops
    }

    static func creditDeadlines(
        _ credits: [CodexResetCredit], for account: AccountKey, readAt: Date, now: Date
    ) -> [ResetDeadline]? {
        guard let kept = PulseRust.creditDeadlines(
            expiries: credits.map { seconds($0.expiresAt) }, readAt: seconds(readAt), now: seconds(now))
        else { return nil }
        RustMode.used("creditDeadlines")
        return kept.map { credits[Int($0)] }.map {
            ResetDeadline(account: account, subject: .creditExpiry(id: $0.id), at: $0.expiresAt)
        }
    }

    private static func records(_ deadlines: [ResetDeadline]) -> [DeadlineRecord] {
        deadlines.map { DeadlineRecord(key: $0.key, at: seconds($0.at)) }
    }

    static func reminders(
        _ memory: inout ResetReminderMemory, for deadlines: [ResetDeadline], now: Date
    ) -> [ResetReminder]? {
        guard let data = try? JSONEncoder().encode(memory),
              let answer = resetReminders(memory: data, records: records(deadlines), now: seconds(now)),
              let next = try? JSONDecoder().decode(ResetReminderMemory.self, from: answer.memory)
        else { return nil }
        RustMode.used("resetReminders")
        memory = next
        return answer.due.map {
            ResetReminder(deadline: deadlines[Int($0.index)], stage: TimeInterval($0.stage))
        }
    }

    static func nextReminder(_ memory: ResetReminderMemory, for deadlines: [ResetDeadline], now: Date) -> Date?? {
        guard let data = try? JSONEncoder().encode(memory),
              let answer = PulseRust.nextReminder(memory: data, records: records(deadlines), now: seconds(now))
        else { return nil }
        RustMode.used("nextReminder")
        return .some(answer.at.map(date))
    }

    // MARK: Outages

    static func changes(
        _ memory: inout OutageMemory, in components: [ServiceStatus.Component], on page: StatusPage
    ) -> OutageMemory.Change? {
        guard let data = try? JSONEncoder().encode(memory),
              let answer = outageChanges(
                memory: data,
                components: components.map { ComponentRecord(id: $0.id, state: $0.state.rawValue) },
                page: page.provider.rawValue),
              let next = try? JSONDecoder().decode(OutageMemory.self, from: answer.memory)
        else { return nil }
        RustMode.used("outageChanges")
        memory = next
        var change = OutageMemory.Change()
        change.worse = answer.worse.map { components[Int($0)] }
        change.recovered = answer.recovered.map { components[Int($0)] }
        return change
    }

    static func keepOnly(_ memory: inout OutageMemory, _ pages: Set<StatusPage>) -> Bool {
        guard let data = try? JSONEncoder().encode(memory),
              let answer = outageKeepOnly(memory: data, pages: pages.map(\.provider.rawValue)),
              let next = try? JSONDecoder().decode(OutageMemory.self, from: answer)
        else { return false }
        RustMode.used("outageKeepOnly")
        memory = next
        return true
    }

    // MARK: The window starter

    static func hours(_ hours: PrimerHours) -> HoursRecord {
        HoursRecord(start: Int32(clamping: hours.start), end: Int32(clamping: hours.end))
    }

    static func run(_ run: WindowPrimer.Run?) -> RunRecord? {
        run.map {
            let outcome = switch $0.outcome {
            case .sent: "sent"
            case .toolMissing: "toolMissing"
            case .failed: "failed"
            case .timedOut: "timedOut"
            }
            return RunRecord(date: seconds($0.date), outcome: outcome)
        }
    }

    static func contains(_ moment: Date, _ allowed: PrimerHours, _ calendar: Calendar) -> Bool? {
        let answer = primerContains(date: seconds(moment), allowed: hours(allowed),
                                    timezone: calendar.timeZone.identifier)
        if answer != nil { RustMode.used("primerContains") }
        return answer
    }

    static func nextAllowed(_ moment: Date, _ allowed: PrimerHours, _ calendar: Calendar) -> Date? {
        let answer = primerNextAllowed(date: seconds(moment), allowed: hours(allowed),
                                       timezone: calendar.timeZone.identifier)
        if answer != nil { RustMode.used("primerNext") }
        return answer.map(date)
    }

    static func needsFreshReading(dueByClock: Bool, receivedAt: Date?, now: Date) -> Bool? {
        let answer = primerNeedsFresh(dueByClock: dueByClock, receivedAt: receivedAt.map(seconds), now: seconds(now))
        if answer != nil { RustMode.used("primerNeedsFresh") }
        return answer
    }

    static func eligible(_ window: UsageWindow, of provider: Provider) -> Bool? {
        let answer = primerEligible(record: RustCalc.window(window), estimated: window.estimate != nil,
                                    provider: provider.rawValue)
        if answer != nil { RustMode.used("primerEligible") }
        return answer
    }

    static func isDue(
        reset: Date?, current: UsageWindow?, now: Date, hours allowed: PrimerHours, calendar: Calendar
    ) -> Bool? {
        let answer = primerIsDue(reset: reset.map(seconds), current: current.map(RustCalc.window),
                                 now: seconds(now), allowed: hours(allowed),
                                 timezone: calendar.timeZone.identifier)
        if answer != nil { RustMode.used("primerIsDue") }
        return answer
    }

    static func primer(
        reset: WindowPrimer.Reset?, clockArmed: Bool, current: UsageWindow?, nilSince: Date?
    ) -> PrimerRecord {
        PrimerRecord(
            reset: reset.map { ResetSeenRecord(date: seconds($0.date), seenAt: seconds($0.seenAt)) },
            clockArmed: clockArmed, current: current.map(RustCalc.window), nilSince: nilSince.map(seconds)
        )
    }

    static func record(
        _ held: PrimerRecord, window: UsageWindow?, receivedAt: Date, now: Date, last: WindowPrimer.Run?
    ) -> (reset: WindowPrimer.Reset?, clockArmed: Bool, nilSince: Date?)? {
        guard let next = primerRecord(held: held, seen: window.map(RustCalc.window), receivedAt: seconds(receivedAt),
                                      now: seconds(now), last: run(last)) else { return nil }
        RustMode.used("primerRecord")
        return (next.reset.map { WindowPrimer.Reset(date: date($0.date), seenAt: date($0.seenAt)) },
                next.clockArmed, next.nilSince.map(date))
    }

    static func nextStart(
        _ held: PrimerRecord, last: WindowPrimer.Run?, now: Date, hours allowed: PrimerHours, calendar: Calendar
    ) -> Date?? {
        guard let answer = primerNextStart(held: held, last: run(last), now: seconds(now), allowed: hours(allowed),
                                           timezone: calendar.timeZone.identifier) else { return nil }
        RustMode.used("primerNextStart")
        return .some(answer.at.map(date))
    }

    static func dueByClock(
        _ held: PrimerRecord, last: WindowPrimer.Run?, now: Date, hours allowed: PrimerHours, calendar: Calendar
    ) -> Bool? {
        let answer = primerDueByClock(held: held, last: run(last), now: seconds(now), allowed: hours(allowed),
                                      timezone: calendar.timeZone.identifier)
        if answer != nil { RustMode.used("primerDueByClock") }
        return answer
    }

    // MARK: The recap notice

    static func recapCandidate(now: Date, calendar: Calendar) -> Recap.Period?? {
        guard calendar.identifier == .gregorian || calendar.identifier == .iso8601,
              let key = PulseRust.recapCandidate(
                now: seconds(now), offsetSeconds: Int32(calendar.timeZone.secondsFromGMT(for: now)))
        else { return nil }
        RustMode.used("recapCandidate")
        return .some(Recap.Period(key: key))
    }

    static func recapIdentifier(_ period: Recap.Period) -> String? {
        let answer = PulseRust.recapIdentifier(key: period.key)
        if answer != nil { RustMode.used("recapIdentifier") }
        return answer
    }

    // MARK: Diagnostics

    static func diagnosticReport(
        account: AccountKey, preference: UsageSource, displayed: ProviderUsage,
        diagnostic: ConnectionDiagnostic?, version: String, now: Date
    ) -> String? {
        guard let shown = RustReading.encode(displayed) else { return nil }
        let checked = diagnostic.map { held in
            var reading = ProviderUsage(account: account, windows: [], observedAt: nil, state: held.state,
                                        plan: nil, creditBalance: nil)
            reading.attempts = held.attempts
            return RustReading.encode(reading)
        }
        if let checked, checked == nil { return nil }
        let report = PulseRust.diagnosticReport(
            account: account.id, preference: preference.rawValue, displayed: shown, checked: checked ?? nil,
            checkedAt: diagnostic.map { seconds($0.checkedAt) },
            lastSuccess: diagnostic?.lastSuccessfulReadingAt.map(seconds), version: version, now: seconds(now))
        if report != nil { RustMode.used("diagnosticReport") }
        return report
    }

    static func redacted(_ text: String) -> String? {
        // The core matches by character, Swift by grapheme; the two agree only
        // where every grapheme is one scalar.
        guard text.unicodeScalars.count == text.count else { return nil }
        RustMode.used("redacted")
        return redactedText(text: text)
    }

    static func isSecretName(_ name: String) -> Bool? {
        guard name.unicodeScalars.count == name.count else { return nil }
        RustMode.used("isSecretName")
        return PulseRust.isSecretName(name: name)
    }

    // MARK: `Pulse --json`

    static func report(
        rail: AppSettings.StoredRail, readings: [String: ProviderUsage], generatedAt: Date
    ) -> Data? {
        var accounts: [ReportAccount] = []
        for account in rail.accounts {
            let reading = readings[account.id]
            let encoded = reading.flatMap(RustReading.encode)
            if reading != nil, encoded == nil { return nil }
            accounts.append(ReportAccount(
                id: account.id, name: account.provider.displayName,
                label: rail.labels[account.id] ?? account.provider.displayName,
                pinned: rail.pinnedWindows[account.id], balance: reading?.creditBalance, reading: encoded))
        }
        guard let text = usageReport(accounts: accounts, generatedAt: seconds(generatedAt)) else { return nil }
        RustMode.used("usageReport")
        return Data(text.utf8)
    }

    // MARK: The quota curve

    static func series(
        _ points: [QuotaHistory.Point], window: UsageWindow, span: QuotaCurveSpan, now: Date
    ) -> QuotaHistory.Series? {
        let records = points.map {
            PointRecord(at: seconds($0.at), usedFraction: $0.usedFraction, resetsAt: $0.resetsAt.map(seconds),
                        cycleId: $0.cycleID, cycle: Int32(clamping: $0.cycle))
        }
        guard let answer = quotaSeries(record: RustCalc.window(window), cycleId: window.cycleID, points: records,
                                       span: span.rawValue, now: seconds(now)) else { return nil }
        RustMode.used("quotaSeries")
        let segments = answer.segments.map {
            $0.map {
                QuotaHistory.Point(
                    at: date($0.at), usedFraction: $0.usedFraction, resetsAt: $0.resetsAt.map(date),
                    cycleID: $0.cycleId, estimate: window.estimate, balanceDenominator: window.balanceDenominator,
                    cycle: Int($0.cycle))
            }
        }
        let domain: ClosedRange<Date>? = if let start = answer.start, let end = answer.end {
            date(start)...date(end)
        } else {
            nil
        }
        return QuotaHistory.Series(segments: segments, domain: domain)
    }
}
