// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation
import Testing
@testable import Pulse

/// Forgetting one account after its identity changes or it is removed:
/// `UsageAlerts.forget(_:)`, `AlertMemory.forget(_:)`,
/// `ResetReminderMemory.forget(_:)` and `HeldResetCredits.forget(_:)`.
/// See [Docs/notifications.md](../../Docs/notifications.md#memory).
@Suite("Alert account invalidation")
@MainActor
struct AlertAccountInvalidationTests {
    private static let now = Date(timeIntervalSince1970: 1_800_000_000)
    private static let hour: TimeInterval = 3_600
    private static let day: TimeInterval = 86_400
    private static let windowID = "codex.secondary_window"

    private static let primary = AccountKey(.codex)
    private static let work = AccountKey(.codex, slot: "work")

    private struct Scratch {
        let folder: URL
        let alerts: URL
        let outages: URL
        let reminders: URL

        init() {
            folder = FileManager.default.temporaryDirectory
                .appendingPathComponent("PulseAlertInvalidation-\(UUID().uuidString)", isDirectory: true)
            try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            alerts = folder.appendingPathComponent("alerts.json")
            outages = folder.appendingPathComponent("status-alerts.json")
            reminders = folder.appendingPathComponent("reset-reminders.json")
        }

        func cleanUp() {
            try? FileManager.default.removeItem(at: folder)
        }
    }

    private static func weekly(used: Double = 0.65, resetsAt: Date?, cycleID: String? = nil) -> UsageWindow {
        UsageWindow(id: windowID, kind: .weekly, scope: nil, usedFraction: used,
                     windowSeconds: 7 * Int(day), resetsAt: resetsAt, isExhausted: false,
                    cycleID: cycleID)
    }

    private static func reading(_ window: UsageWindow, account: AccountKey) -> ProviderUsage {
        ProviderUsage(account: account, windows: [window], observedAt: now, state: .live,
                      plan: nil, creditBalance: nil)
    }

    private static func seededMemory() -> AlertMemory {
        var memory = AlertMemory()
        memory.accounts[primary.id] = AlertMemory.Account(
            windows: [windowID: AlertMemory.Window(
                announced: 90, fraction: 0.93, resetsAt: now.addingTimeInterval(day), cycleID: "primary"
            )],
            failures: AlertMemory.failuresBeforeSaying,
            reportedFailure: true,
            lowBalanceWarnedFor: 20
        )
        memory.accounts[work.id] = AlertMemory.Account(
            windows: [windowID: AlertMemory.Window(
                announced: 80, fraction: 0.82, resetsAt: now.addingTimeInterval(2 * day), cycleID: "work"
            )],
            failures: 1,
            reportedFailure: false,
            lowBalanceWarnedFor: 5
        )
        return memory
    }

    private static func seededReminders() -> ResetReminderMemory {
        var reminders = ResetReminderMemory()
        let weeklyAt = now.addingTimeInterval(5 * hour)
        let creditAt = now.addingTimeInterval(day + hour)
        let primaryWeekly = ResetDeadline(
            account: primary, subject: .weeklyReset(weekly(resetsAt: weeklyAt)), at: weeklyAt
        )
        let primaryCredit = ResetDeadline(
            account: primary, subject: .creditExpiry(id: "credit-a"), at: creditAt
        )
        let workWeekly = ResetDeadline(
            account: work, subject: .weeklyReset(weekly(resetsAt: weeklyAt)), at: weeklyAt
        )
        let workCredit = ResetDeadline(
            account: work, subject: .creditExpiry(id: "credit-a"), at: creditAt
        )
        reminders.said[primaryWeekly.key] = ResetReminderMemory.Said(at: weeklyAt, stages: [86_400, 3_600])
        reminders.said[primaryCredit.key] = ResetReminderMemory.Said(at: creditAt, stages: [86_400])
        reminders.said[workWeekly.key] = ResetReminderMemory.Said(at: weeklyAt, stages: [86_400, 3_600])
        reminders.said[workCredit.key] = ResetReminderMemory.Said(at: creditAt, stages: [3_600])
        return reminders
    }

    private static func write<Value: Encodable>(_ value: Value, to url: URL) throws {
        try JSONEncoder().encode(value).write(to: url, options: .atomic)
    }

    private static func waitFor(_ url: URL, until matches: @escaping (Data) throws -> Bool) async throws -> Data {
        for _ in 0..<300 {
            if let data = try? Data(contentsOf: url), (try? matches(data)) == true { return data }
            try await Task.sleep(for: .milliseconds(10))
        }
        Issue.record("Timed out waiting for \(url.lastPathComponent)")
        return try Data(contentsOf: url)
    }

    @Test("Forgetting one account clears only its reminder records")
    func reminderMemoryForgetIsScoped() {
        let seeded = Self.seededReminders()
        var memory = seeded
        memory.forget(Self.primary)
        #expect(memory.said.keys.allSatisfy { key in
            !key.hasPrefix("weekly|\(Self.primary.id)|") && !key.hasPrefix("credit|\(Self.primary.id)|")
        })
        let kept = seeded.said.filter { entry in
            entry.key.hasPrefix("weekly|\(Self.work.id)|") || entry.key.hasPrefix("credit|\(Self.work.id)|")
        }
        #expect(memory.said == kept)
        #expect(memory.said.count == 2)

        // A slot that merely shares a prefix is another account and stays.
        let longer = AccountKey(.codex, slot: "work-extra")
        let at = Self.now.addingTimeInterval(Self.hour)
        var other = ResetReminderMemory()
        let longerKey = ResetDeadline(account: longer, subject: .creditExpiry(id: "c"), at: at).key
        other.said[longerKey] = ResetReminderMemory.Said(at: at, stages: [])
        other.forget(AccountKey(.codex, slot: "work"))
        #expect(other.said.count == 1)

        // Idempotent.
        memory.forget(Self.primary)
        #expect(memory.said == kept)
    }

    @Test("Forgetting one account drops only its held Codex reset-credit answer")
    func heldCreditsForgetIsScoped() {
        var held = HeldResetCredits()
        let primaryCredit = CodexResetCredit(id: "primary", expiresAt: Self.now.addingTimeInterval(Self.day))
        let workCredit = CodexResetCredit(id: "work", expiresAt: Self.now.addingTimeInterval(2 * Self.day))
        held.reminder(isOn: true, at: Self.now)
        held.record([primaryCredit], for: Self.primary, at: Self.now)
        held.record([workCredit], for: Self.work, at: Self.now)

        held.forget(Self.primary)
        #expect(held.deadlines(shown: [Self.primary.id], now: Self.now).isEmpty)
        #expect(held.deadlines(shown: [Self.work.id], now: Self.now).map(\.subject)
            == [.creditExpiry(id: "work")])

        // The on-time belongs to the switch, not the account: a fresh answer
        // for the same slot after the forget is judged again.
        let fresh = CodexResetCredit(id: "fresh", expiresAt: Self.now.addingTimeInterval(Self.day))
        let readAt = Self.now.addingTimeInterval(60)
        held.record([fresh], for: Self.primary, at: readAt)
        #expect(held.deadlines(shown: [Self.primary.id], now: readAt).map(\.subject)
            == [.creditExpiry(id: "fresh")])
    }

    @Test("Forgetting an account rewrites both memories without touching another account, settings, or permission")
    func forgetPersistsAndStaysScoped() async throws {
        let scratch = Self.Scratch()
        defer { scratch.cleanUp() }
        let (defaults, cleanup) = TestDefaults.make("AlertInvalidationPersistence")
        defer { cleanup() }
        let settings = AppSettings(defaults: defaults)
        let seededMemory = Self.seededMemory()
        let seededReminders = Self.seededReminders()
        try Self.write(seededMemory, to: scratch.alerts)
        try Self.write(seededReminders, to: scratch.reminders)

        let alerts = UsageAlerts(settings: settings, file: scratch.alerts,
                                 outageFile: scratch.outages, reminderFile: scratch.reminders)
        #expect(alerts.memory == seededMemory)
        #expect(alerts.reminders == seededReminders)
        #expect(alerts.authorization == .notDetermined)

        alerts.forget(Self.primary)

        #expect(alerts.memory.accounts[Self.primary.id] == nil)
        #expect(alerts.memory.accounts[Self.work.id] == seededMemory.accounts[Self.work.id])
        #expect(alerts.reminders.said.keys.allSatisfy { key in
            !key.hasPrefix("weekly|\(Self.primary.id)|") && !key.hasPrefix("credit|\(Self.primary.id)|")
        })
        #expect(alerts.reminders.said.count == 2)

        // Notification switches stay at their shipped defaults and no
        // permission was asked for or recorded.
        #expect(settings.alertThreshold == .off)
        #expect(!settings.alertsOnReset && !settings.alertsOnFailure)
        #expect(!settings.alertsBeforeWeeklyReset && !settings.alertsBeforeCreditExpiry)
        #expect(settings.lowBalanceAlerts.isEmpty)
        #expect(alerts.authorization == .notDetermined)

        let expectedMemory = alerts.memory
        let expectedReminders = alerts.reminders
        // Idempotent: a second forget changes nothing and wakes no clock.
        alerts.forget(Self.primary)
        #expect(alerts.memory == expectedMemory)
        #expect(alerts.reminders == expectedReminders)

        let memoryData = try await Self.waitFor(scratch.alerts) { data in
            (try? JSONDecoder().decode(AlertMemory.self, from: data)) == expectedMemory
        }
        #expect(try JSONDecoder().decode(AlertMemory.self, from: memoryData) == expectedMemory)
        let reminderData = try await Self.waitFor(scratch.reminders) { data in
            (try? JSONDecoder().decode(ResetReminderMemory.self, from: data)) == expectedReminders
        }
        #expect(try JSONDecoder().decode(ResetReminderMemory.self, from: reminderData) == expectedReminders)

        // Relaunch from the same files carries the removal, not the old account.
        let relaunched = UsageAlerts(settings: settings, file: scratch.alerts,
                                     outageFile: scratch.outages, reminderFile: scratch.reminders)
        #expect(relaunched.memory == expectedMemory)
        #expect(relaunched.reminders == expectedReminders)
        #expect(relaunched.memory.accounts[Self.work.id] != nil)
        #expect(relaunched.reminders.said.count == 2)
    }

    @Test("Forgetting an account drops its held weekly reading and Codex reset-credit answer only")
    func forgetDropsHeldReminderInputs() async {
        let scratch = Self.Scratch()
        defer { scratch.cleanUp() }
        let (defaults, cleanup) = TestDefaults.make("AlertInvalidationHeld")
        defer { cleanup() }
        let settings = AppSettings(defaults: defaults)
        let alerts = UsageAlerts(settings: settings, file: scratch.alerts,
                                 outageFile: scratch.outages, reminderFile: scratch.reminders)

        // Held whatever the switches say.
        let resets = Self.now.addingTimeInterval(5 * Self.hour)
        let primaryReading = Self.reading(Self.weekly(resetsAt: resets), account: Self.primary)
        let workReading = Self.reading(Self.weekly(resetsAt: resets), account: Self.work)
        alerts.observe(primaryReading, raw: primaryReading, as: Self.primary)
        alerts.observe(workReading, raw: workReading, as: Self.work)
        #expect(alerts.weeklyReadings[Self.primary.id] == primaryReading)
        #expect(alerts.weeklyReadings[Self.work.id] == workReading)

        // The credit reminder must be switched on for a fresh answer to be
        // held, but a pending permission keeps `considerReminders` from
        // scheduling or judging while this test seeds answers.
        settings.alertsBeforeCreditExpiry = true
        var release: CheckedContinuation<Bool, Never>?
        let pending = Task {
            await alerts.requestAuthorizationIfNeeded {
                await withCheckedContinuation { release = $0 }
            }
        }
        while release == nil { await Task.yield() }
        alerts.observeResetCredits(
            [CodexResetCredit(id: "primary", expiresAt: Self.now.addingTimeInterval(Self.day))],
            for: Self.primary, at: Self.now
        )
        alerts.observeResetCredits(
            [CodexResetCredit(id: "work", expiresAt: Self.now.addingTimeInterval(2 * Self.day))],
            for: Self.work, at: Self.now
        )
        #expect(alerts.heldCredits.deadlines(shown: [Self.primary.id], now: Self.now).map(\.subject)
            == [.creditExpiry(id: "primary")])

        release?.resume(returning: true)
        _ = await pending.value

        alerts.forget(Self.primary)

        #expect(alerts.weeklyReadings[Self.primary.id] == nil)
        #expect(alerts.weeklyReadings[Self.work.id] == workReading)
        #expect(alerts.heldCredits.deadlines(shown: [Self.primary.id], now: Self.now).isEmpty)
        #expect(alerts.heldCredits.deadlines(shown: [Self.work.id], now: Self.now).map(\.subject)
            == [.creditExpiry(id: "work")])
        #expect(!settings.alertsBeforeWeeklyReset && settings.alertsBeforeCreditExpiry)
        #expect(alerts.memory.accounts.isEmpty)
        #expect(alerts.reminders.said.isEmpty)
        #expect(alerts.authorization == .notDetermined)
    }

    @Test("A forgotten account warns again like a first sighting while another stays silent")
    func forgottenAccountStartsClean() {
        let window = Self.weekly(used: 0.95, resetsAt: Self.now.addingTimeInterval(Self.day))
        let account = Self.primary
        let now = Self.now
        let reading = Self.reading(window, account: account)
        var memory = Self.seededMemory()
        func announce(_ memory: inout AlertMemory) -> [UsageAlert] {
            memory.alerts(for: reading, raw: .live, as: account,
                          threshold: .ninety, announcesReset: true, announcesFailure: true,
                          lowBalance: 20, staleMeansFailure: false, now: now)
        }
        #expect(announce(&memory).isEmpty)

        memory.forget(account)
        #expect(memory.accounts[account.id] == nil)
        #expect(memory.accounts[Self.work.id] == Self.seededMemory().accounts[Self.work.id])
        #expect(announce(&memory).map(\.kind) == [.approaching(percent: 90)])
        #expect(memory.accounts[Self.work.id] == Self.seededMemory().accounts[Self.work.id])
    }
}
