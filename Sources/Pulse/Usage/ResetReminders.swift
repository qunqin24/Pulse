// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// Something with a clock on it that Pulse may remind about before it runs
/// out: a weekly limit that still has some left, or a limit reset credit that
/// has not been used. See [notifications.md](../../Docs/notifications.md#before-a-deadline).
struct ResetDeadline: Equatable, Sendable {
    enum Subject: Equatable, Sendable {
        /// The window as last read, for its name and what is left of it.
        case weeklyReset(UsageWindow)
        case creditExpiry(id: String)
    }

    let account: AccountKey
    let subject: Subject
    /// When the window resets or the credit lapses, as the provider stated it.
    let at: Date

    /// What the memory files it under: one account, one limit or one credit.
    var key: String {
        switch subject {
        case .weeklyReset(let window): "weekly|\(account.id)|\(window.id)"
        case .creditExpiry(let id): "credit|\(account.id)|\(id)"
        }
    }
}

/// One reminder due now: the deadline and the stage (`ResetReminderRule.stages`)
/// it is for.
struct ResetReminder: Equatable, Sendable {
    let deadline: ResetDeadline
    let stage: TimeInterval
}

/// Which readings can produce a deadline at all. Pure: the clock is passed in.
enum ResetReminderRule {
    /// How long before a deadline to say something: 1 day, then 1 hour.
    /// Longest first.
    static let stages: [TimeInterval] = [86_400, 3_600]

    /// The providers whose weekly limit is reminded about. Codex only for now;
    /// another provider opts in by being added here, as long as its weekly
    /// window is `.weekly`, account-wide (`scope == nil`) and states its reset.
    static let weeklyProviders: Set<Provider> = [.codex]

    /// The weekly limit's reset, when the reading is one the limit rules would
    /// act on and there is something left to lose.
    ///
    /// **Nothing** when the reading is not live, undated or older than the
    /// cache keeps (`ProviderUsage.current(at:)`); when the reset is unknown or
    /// past; when the provider marks the window spent (`isExhausted`) or the
    /// figure has reached 100%.
    static func weeklyDeadline(in reading: ProviderUsage, now: Date) -> ResetDeadline? {
        guard weeklyProviders.contains(reading.account.provider),
              case .live = reading.state, reading.observedAt != nil,
              let current = reading.current(at: now),
              let window = current.windows.first(where: { $0.kind == .weekly && $0.scope == nil }),
              let resetsAt = window.resetsAt, resetsAt > now,
              !window.isExhausted, window.usedFraction < 1
        else { return nil }
        return ResetDeadline(account: reading.account, subject: .weeklyReset(window), at: resetsAt)
    }

    /// Every credit's expiry, from an answer no older than the cache keeps.
    /// The list holds only credits Codex called available and dated
    /// (`CodexAccountUsageService.expiringCredits`).
    static func creditDeadlines(
        _ credits: [CodexResetCredit], for account: AccountKey, readAt: Date, now: Date
    ) -> [ResetDeadline] {
        guard now.timeIntervalSince(readAt) <= UsageCache.maximumAge else { return [] }
        return credits
            .filter { $0.expiresAt > now }
            .map { ResetDeadline(account: account, subject: .creditExpiry(id: $0.id), at: $0.expiresAt) }
    }
}

/// What has been said about each deadline, so each stage is said once.
///
/// **Its own file**, `reset-reminders.json`, not a field on `AlertMemory`:
/// that type decodes as a whole, and a key old files lack would discard every
/// limit already warned about. The decoder here reads each field on its own
/// for the same reason, so a field added later cannot throw this one away.
struct ResetReminderMemory: Codable, Sendable, Equatable {
    struct Said: Codable, Sendable, Equatable {
        /// The deadline the stages were said about.
        var at: Date
        /// Stages said, in seconds before `at`.
        var stages: [Int]
    }

    /// By `ResetDeadline.key`.
    var said: [String: Said] = [:]

    /// Within this, a reported deadline is the same one. Reset times come back
    /// a few seconds apart from one reading to the next; a new week is days
    /// away, and a deadline moved by more than an hour is a different one
    /// (a reset credit spent, for one), so its stages are said again.
    static let sameDeadline: TimeInterval = 3_600

    init() {}

    init(from decoder: any Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        said = (try? container.decodeIfPresent([String: Said].self, forKey: .said)) ?? [:]
    }

    /// What is due now among `deadlines`, and the record of having said it.
    ///
    /// The stage due is the **shortest one already reached**: first seen 30
    /// minutes before a reset, only the 1-hour reminder is said, and the
    /// 1-day one is counted as said, so it cannot follow it. A deadline already
    /// past says nothing, and what was said about past ones is forgotten.
    /// Pure apart from `self`.
    mutating func reminders(for deadlines: [ResetDeadline], now: Date) -> [ResetReminder] {
        said = said.filter { $0.value.at > now }
        var due: [ResetReminder] = []
        for deadline in deadlines where deadline.at > now {
            var record = said[deadline.key]
            if let known = record, abs(known.at.timeIntervalSince(deadline.at)) <= Self.sameDeadline {
                record?.at = deadline.at
            } else {
                record = Said(at: deadline.at, stages: [])
            }
            guard var record else { continue }
            let left = deadline.at.timeIntervalSince(now)
            if let stage = ResetReminderRule.stages.filter({ left <= $0 }).min(),
               !record.stages.contains(Int(stage)) {
                due.append(ResetReminder(deadline: deadline, stage: stage))
                let reached = ResetReminderRule.stages.filter { $0 >= stage }.map { Int($0) }
                record.stages = Array(Set(record.stages).union(reached)).sorted(by: >)
            }
            said[deadline.key] = record
        }
        return due
    }

    /// The next moment a stage falls due among `deadlines`, if any: what the
    /// reminder clock sleeps until.
    func nextCheck(for deadlines: [ResetDeadline], now: Date) -> Date? {
        deadlines.flatMap { deadline -> [Date] in
            let record = said[deadline.key].flatMap {
                abs($0.at.timeIntervalSince(deadline.at)) <= Self.sameDeadline ? $0 : nil
            }
            return ResetReminderRule.stages
                .filter { !(record?.stages.contains(Int($0)) ?? false) }
                .map { deadline.at.addingTimeInterval(-$0) }
                .filter { $0 > now }
        }.min()
    }
}
