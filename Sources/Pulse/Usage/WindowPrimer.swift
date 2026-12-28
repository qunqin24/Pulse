// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation
import Observation
import PulseRust

/// Hours of the day the window starter may act in, by the Mac's clock. A
/// window started at 3 a.m. resets at 8, while the user sleeps; waking hours
/// also keep the account from looking like a machine that never sleeps.
struct PrimerHours: Equatable, Sendable {
    /// 0–23. Equal start and end means all day.
    var start: Int
    var end: Int

    static let `default` = PrimerHours(start: 7, end: 23)

    func contains(_ date: Date, calendar: Calendar = .current) -> Bool {
        if RustMode.enabled, let inside = RustRules.contains(date, self, calendar) { return inside }
        let hour = calendar.component(.hour, from: date)
        if start == end { return true }
        return start < end ? (start..<end).contains(hour) : (hour >= start || hour < end)
    }

    /// The next moment at or after `date` inside these hours.
    func next(after date: Date, calendar: Calendar = .current) -> Date {
        if RustMode.enabled, let next = RustRules.nextAllowed(date, self, calendar) { return next }
        if contains(date, calendar: calendar) { return date }
        let today = calendar.date(bySettingHour: start, minute: 0, second: 0, of: date) ?? date
        return today > date ? today : (calendar.date(byAdding: .day, value: 1, to: today) ?? today)
    }
}

/// Sends one message for an eligible account when a remembered reset comes
/// due or a live reading shows a window waiting for its first message.
@MainActor
final class WindowPrimer {
    typealias Launch = @MainActor (Provider) async -> WindowStarter.Outcome?
    typealias Run = (date: Date, outcome: WindowStarter.Outcome)

    private let store: UsageStore
    private let settings: AppSettings
    private let alerts: UsageAlerts
    private let launch: Launch
    private var timer: Timer?
    private var generation = 0
    /// Keep the slot occupied until even a cancelled launcher has returned.
    private var attempts: [Provider: Task<Void, Never>] = [:]
    /// When a fresh read was asked for, per provider (`idleFreshness`).
    private var refreshing: [Provider: Date] = [:]
    /// A message is on its way, which quitting would cut off.
    var isStarting: Bool { !attempts.isEmpty }
    private var windows: [String: WindowState]
    private var savedResets: [String: Reset]

    /// A reading can arrive a little after the reset it stated.
    nonisolated static let grace: TimeInterval = 60

    /// How old the reading behind an idle-only start may be when it fires;
    /// older, the account is read again first. A start held back to the
    /// allowed hours once sent "hi" at 7 a.m. on a reading from midnight,
    /// after the window had been started on another device.
    nonisolated static let idleFreshness: TimeInterval = 5 * 60
    /// How long to wait on a fresh read before asking again.
    nonisolated static let refreshRetry: TimeInterval = 60

    /// Whether a due start must wait for a fresh reading: only when no known
    /// reset makes it due and the reading it rests on is too old.
    nonisolated static func needsFreshReading(dueByClock: Bool, receivedAt: Date?, now: Date) -> Bool {
        if RustMode.enabled, let needs = RustRules.needsFreshReading(
            dueByClock: dueByClock, receivedAt: receivedAt, now: now) { return needs }
        guard !dueByClock else { return false }
        guard let receivedAt else { return true }
        return now.timeIntervalSince(receivedAt) > idleFreshness
    }
    /// Evidence that this window had a countdown. A reset date alone cannot
    /// tell us whether the countdown was seen before or after the last send.
    struct Reset: Equatable, Codable {
        let date: Date
        let seenAt: Date
    }

    struct WindowState {
        private(set) var reset: Reset?
        private var clockArmed = false
        private var current: UsageWindow?
        private var nilSince: Date?

        init(reset: Reset? = nil) { self.reset = reset }

        private var core: PrimerRecord {
            RustRules.primer(reset: reset, clockArmed: clockArmed, current: current, nilSince: nilSince)
        }

        mutating func record(_ window: UsageWindow?, receivedAt: Date, now: Date, last: Run?) {
            if RustMode.enabled, let next = RustRules.record(
                core, window: window, receivedAt: receivedAt, now: now, last: last) {
                (reset, clockArmed, current, nilSince) = (next.reset, next.clockArmed, window, next.nilSince)
                return
            }
            current = window
            guard let window else {
                nilSince = nil
                return
            }
            guard let date = window.resetsAt else {
                nilSince = nilSince ?? now
                return
            }
            nilSince = nil
            guard date > now else { return }
            clockArmed = true

            // Keep the first sighting after each attempt. Re-reading the same
            // store snapshot on a settings change cannot re-arm an idle start.
            if let reset, reset.date == date {
                guard let last, reset.seenAt <= last.date, receivedAt > last.date else { return }
            }
            reset = Reset(date: date, seenAt: receivedAt)
        }

        private func idleStart(last: Run?, now: Date) -> Date? {
            guard let current, (current.resetsAt ?? .distantPast) <= now,
                  let since = current.resetsAt ?? nilSince else { return nil }
            let idle = since.addingTimeInterval(WindowPrimer.grace)
            guard let last else { return idle }
            guard let reset, reset.date > last.date else { return nil }
            switch last.outcome {
            // A countdown seen after the send has to run out first, as after a
            // failure: a reading that contradicts it (no reset, from a fallback
            // route) is not the window going idle again.
            case .sent:
                return reset.seenAt > last.date ? max(idle, reset.date.addingTimeInterval(WindowPrimer.grace)) : nil
            case .toolMissing, .failed, .timedOut:
                return max(idle, reset.date.addingTimeInterval(WindowPrimer.grace))
            }
        }

        /// Whether a known reset, not an idle reading, makes this window due
        /// now. A reset is a fact about the clock and needs no fresh look; an
        /// idle reading is only as good as its age (`needsFreshReading`).
        func dueByClock(last: Run?, now: Date, hours: PrimerHours, calendar: Calendar = .current) -> Bool {
            if RustMode.enabled, let due = RustRules.dueByClock(
                core, last: last, now: now, hours: hours, calendar: calendar) { return due }
            guard clockArmed, let reset, reset.date > (last?.date ?? .distantPast) else { return false }
            return WindowPrimer.isDue(reset: reset.date, current: current, now: now, hours: hours, calendar: calendar)
        }

        /// Earliest permitted action for this window, shared by the timer and
        /// its callback. Restored evidence alone never arms the clock.
        func nextStart(last: Run?, now: Date, hours: PrimerHours, calendar: Calendar = .current) -> Date? {
            if RustMode.enabled, let next = RustRules.nextStart(
                core, last: last, now: now, hours: hours, calendar: calendar) { return next }
            func allowed(_ date: Date) -> Date { hours.next(after: max(now, date), calendar: calendar) }
            let idle = idleStart(last: last, now: now).map(allowed)
            guard clockArmed, let reset, reset.date > (last?.date ?? .distantPast) else { return idle }
            let clock = allowed(reset.date.addingTimeInterval(WindowPrimer.grace))
            guard WindowPrimer.isDue(reset: reset.date, current: current, now: clock, hours: hours, calendar: calendar)
            else { return idle }
            return min(clock, idle ?? clock)
        }
    }

    init(store: UsageStore, settings: AppSettings, alerts: UsageAlerts, launch: Launch? = nil) {
        self.store = store
        self.settings = settings
        self.alerts = alerts
        self.launch = launch ?? { provider in await WindowStarter.start(provider, hours: settings.primerHours) }
        let saved = settings.rememberedPrimerResets
        savedResets = saved
        windows = saved.mapValues { WindowState(reset: $0) }
    }

    func start() {
        settings.onPrimerDisarm = { [weak self] provider in
            guard let self else { return }
            self.attempts[provider]?.cancel()
            self.refreshing[provider] = nil
            if !self.starting.contains(provider) {
                self.windows = Self.kept(self.windows, starting: Set(self.starting))
                self.saveResets()
            }
        }
        observe()
    }

    /// The windows starting helps. Claude Code's week resets at a fixed hour
    /// whatever anybody does, so only its five hours; Codex's five hours and
    /// week both wait for a first message. Account-wide limits only.
    nonisolated static func eligible(_ window: UsageWindow, of provider: Provider) -> Bool {
        if RustMode.enabled, let eligible = RustRules.eligible(window, of: provider) { return eligible }
        guard window.scope == nil, window.estimate == nil else { return false }
        switch provider {
        case .claudeCode: return window.kind == .fiveHour
        case .codex: return window.kind == .fiveHour || window.kind == .weekly
        default: return false
        }
    }

    nonisolated static let providers: [Provider] = [.claudeCode, .codex]

    /// Whether a window whose last known reset was `reset` should be started
    /// now. `current` is the window as the latest reading has it.
    nonisolated static func isDue(
        reset: Date?, current: UsageWindow?, now: Date, hours: PrimerHours, calendar: Calendar = .current
    ) -> Bool {
        if RustMode.enabled, let due = RustRules.isDue(
            reset: reset, current: current, now: now, hours: hours, calendar: calendar) { return due }
        guard let reset, now >= reset.addingTimeInterval(grace), hours.contains(now, calendar: calendar) else { return false }
        // A later reset than the one that passed: somebody has used it since.
        if let next = current?.resetsAt, next > reset.addingTimeInterval(grace) { return false }
        return true
    }

    /// The noted resets of the providers that will still be started.
    ///
    /// **A reset nobody will act on is not something to wake for.** Kept after
    /// a provider was turned off, a passed reset made the timer come due every
    /// five seconds for as long as Pulse ran, only for `fire` to skip it.
    nonisolated static func kept<Value>(_ resets: [String: Value], starting providers: Set<Provider>) -> [String: Value] {
        let prefixes = providers.map { AccountKey($0).id + "|" }
        return resets.filter { key, _ in prefixes.contains { key.hasPrefix($0) } }
    }

    private func observe() {
        generation += 1
        let current = generation
        withObservationTracking {
            record()
        } onChange: { [weak self] in
            Task { @MainActor in
                guard let self, self.generation == current else { return }
                self.observe()
            }
        }
        schedule()
    }

    private var starting: [Provider] {
        Self.providers.filter { settings.primesWindows(for: $0) && settings.isEnabled(AccountKey($0)) }
    }

    /// Track raw readings, switches and hours together. An absent row breaks
    /// continuous nil-reset grace, but a clock already armed can still ring.
    private func record() {
        let now = Date()
        _ = settings.primerHours
        let providers = starting
        windows = Self.kept(windows, starting: Set(providers))
        for provider in providers {
            let reading = store.rawLiveWindows(for: provider)
            var current: [String: UsageWindow] = [:]
            for window in reading?.windows ?? [] where Self.eligible(window, of: provider) {
                current["\(provider.rawValue)|\(window.id)"] = window
            }
            let last = settings.governingPrimerRun(for: provider)
            let known = Self.kept(windows, starting: [provider])
            for key in Set(known.keys).union(current.keys) {
                windows[key, default: WindowState()].record(
                    current[key], receivedAt: reading?.receivedAt ?? now, now: now, last: last
                )
            }
        }
        saveResets()
    }

    private func saveResets() {
        let resets = windows.compactMapValues(\.reset)
        guard resets != savedResets else { return }
        settings.rememberedPrimerResets = resets
        savedResets = resets
    }

    private func starts(for provider: Provider, now: Date) -> [String: Date] {
        let last = settings.governingPrimerRun(for: provider)
        let hours = settings.primerHours
        return Self.kept(windows, starting: [provider]).compactMapValues {
            $0.nextStart(last: last, now: now, hours: hours)
        }
    }

    private func schedule() {
        timer?.invalidate()
        timer = nil
        let now = Date()
        let times = starting.filter { attempts[$0] == nil }.compactMap { provider -> Date? in
            guard let soonest = starts(for: provider, now: now).values.min() else { return nil }
            // Waiting on a fresh read: its answer re-runs this through the
            // observation; the timer only covers a read that never comes.
            if let asked = refreshing[provider] { return max(soonest, asked.addingTimeInterval(Self.refreshRetry)) }
            return soonest
        }
        guard let soonest = times.min() else { return }
        let delay = max(soonest.timeIntervalSince(now), 5)
        let timer = Timer(timeInterval: delay, repeats: false) { [weak self] _ in
            Task { @MainActor in self?.fire() }
        }
        RunLoop.main.add(timer, forMode: .common)
        self.timer = timer
    }

    /// One send consumes the due windows of this account together. A sibling
    /// with a later deadline keeps its clock and the evidence saved for relaunch.
    nonisolated static func takeDue(_ starts: [String: Date], at now: Date, from windows: inout [String: WindowState]) -> Bool {
        let due = starts.filter { $0.value <= now }
        for key in due.keys { windows[key] = nil }
        return !due.isEmpty
    }

    /// Internal rather than private so tests can stand in for the timer and
    /// drive the send path without waiting five seconds.
    func fire() {
        // A fetch or switch change can land before the observation task runs.
        record()
        let now = Date()
        for provider in starting where attempts[provider] == nil {
            let times = starts(for: provider, now: now)
            let due = times.filter { $0.value <= now }
            guard !due.isEmpty else { continue }
            let last = settings.governingPrimerRun(for: provider)
            let hours = settings.primerHours
            let byClock = due.keys.contains { windows[$0]?.dueByClock(last: last, now: now, hours: hours) == true }
            let reading = store.rawLiveWindows(for: provider)
            if Self.needsFreshReading(dueByClock: byClock, receivedAt: reading?.receivedAt, now: now) {
                if refreshing[provider].map({ now.timeIntervalSince($0) >= Self.refreshRetry }) ?? true {
                    refreshing[provider] = now
                    store.refresh(AccountKey(provider))
                }
                continue
            }
            refreshing[provider] = nil
            guard Self.takeDue(times, at: now, from: &windows) else { continue }
            attempts[provider] = Task { @MainActor in
                defer {
                    self.attempts[provider] = nil
                    self.record()
                    self.schedule()
                }
                let startedAt = Date()
                guard !Task.isCancelled, self.starting.contains(provider),
                      self.settings.primerHours.contains(startedAt),
                      let outcome = await self.launch(provider) else { return }
                // Use the start time so a sibling reset during the attempt
                // still gets its turn. A late reply covers the current window.
                self.settings.recordPrimerRun(for: provider, outcome: outcome, at: startedAt,
                                              coversCurrentAuthorization: true)
                guard !Task.isCancelled else { return }
                self.alerts.postWindowStarterFailure(for: provider, outcome: outcome)
                self.store.refresh(AccountKey(provider))
            }
        }
        saveResets()
        schedule()
    }

}
