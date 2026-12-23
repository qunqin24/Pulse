// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation
import PulseRust
import Observation

/// Which span the Settings quota-usage curve draws.
enum QuotaCurveSpan: String, CaseIterable, Identifiable, Sendable {
    case currentWindow
    case day
    case week

    static let `default` = QuotaCurveSpan.currentWindow

    var id: String { rawValue }

    var duration: TimeInterval? {
        switch self {
        case .currentWindow: nil
        case .day: 24 * 3_600
        case .week: 7 * 86_400
        }
    }

    var title: String {
        switch self {
        case .currentWindow: .localized("Current window")
        case .day: .localized("24 hours")
        case .week: .localized("7 days")
        }
    }
}

/// Time-series samples of provider-reported quota percentages (#138).
///
/// **Only what Pulse actually observed.** Seeded placeholders, launch cache
/// restorations and fallback cache replacements (`isCached`) never enter this
/// table, and gaps between polls are never filled with guessed points. When a
/// window turns over (`UsageWindow.hasTurnedOver`, a passed `resetsAt`, or a
/// changed `cycleID`), the next reading starts a new `cycle` so `.currentWindow`
/// shows only the active cycle and the multi-day views break the line cleanly
/// across resets rather than drawing a diagonal drop.
@MainActor
@Observable
final class QuotaHistory {
    /// Kept slightly longer than the 7-day chart so points near the left edge
    /// stay available until they age off the plot.
    nonisolated static let retention: TimeInterval = 8 * 86_400
    /// Consecutive identical readings within a minute coalesce their middle
    /// sample so rapid manual refreshes yield two points for a flat line
    /// immediately without piling up duplicates.
    nonisolated static let coalesceInterval: TimeInterval = 60
    nonisolated static let compactionThreshold = 4_096

    struct Point: Equatable, Codable, Sendable {
        let at: Date
        let usedFraction: Double
        let resetsAt: Date?
        var cycleID: String? = nil
        var estimate: UsageWindow.Estimate? = nil
        var balanceDenominator: UsageWindow.BalanceDenominator? = nil
        let cycle: Int

        /// Clamped 0...1 fraction in the display direction (`showsRemaining`).
        func displayFraction(remaining: Bool) -> Double {
            guard usedFraction.isFinite else { return 0 }
            let clamped = min(max(usedFraction, 0), 1)
            return remaining ? 1 - clamped : clamped
        }

        func percentText(remaining: Bool) -> String {
            UsageWindow.percentText(usedFraction: usedFraction, remaining: remaining)
        }
    }

    struct Series: Equatable, Sendable {
        /// Runs of points grouped by `cycle`, oldest first.
        let segments: [[Point]]
        /// Horizontal plot domain `[start, end]` when there is enough span to place points.
        let domain: ClosedRange<Date>?

        var points: [Point] { segments.flatMap { $0 } }
        var first: Point? { segments.first?.first }
        var latest: Point? { segments.last?.last }

        /// At least one cycle segment contains two distinct timestamps that can
        /// form a line. Two lone points on opposite sides of a reset are dots,
        /// not a curve.
        var isDrawable: Bool {
            guard let domain, domain.upperBound > domain.lowerBound else { return false }
            return segments.contains { segment in
                guard let first = segment.first, let last = segment.last else { return false }
                return segment.count >= 2 && last.at > first.at
            }
        }
    }

    private struct StoredAccount: Equatable, Codable, Sendable {
        var scope: UsageScope?
        var windows: [String: [Point]] = [:]
    }

    static let shared = QuotaHistory(file: PulseStorage.directory.appending(path: "quota-history.json"))

    private var accounts: [String: StoredAccount] = [:]
    @ObservationIgnored private let file: URL?

    @ObservationIgnored private var writeScheduled = false
    private let disk = DispatchQueue(label: "Pulse.quota-history", qos: .utility)

    init(file: URL?) {
        self.file = file
        if let file,
           let data = try? Data(contentsOf: file),
           let decoded = try? JSONDecoder().decode([String: StoredAccount].self, from: data) {
            accounts = decoded
        }
    }

    /// Records a newly fetched reading for `account`.
    func observe(_ reading: ProviderUsage, as account: AccountKey, now: Date = Date(), rust: Bool = RustMode.enabled) {
        if rust, reading.account == account, let bytes = RustReading.encode(reading) {
            var one = [String: StoredAccount]()
            one[account.id] = accounts[account.id]
            if let stored = try? JSONEncoder().encode(one),
               let change = historyUpdate(stored: stored, reading: bytes, now: now.timeIntervalSince1970),
               let next = try? JSONDecoder().decode([String: StoredAccount].self, from: change) {
                if next != one {
                    accounts[account.id] = next[account.id]
                    persist()
                }
                return
            }
        }
        if case .unavailable(let reason) = reading.state, UsageCache.confirmsNoPlan(reason) {
            forget(account)
            return
        }

        guard !reading.isCached,
              let observedAt = reading.observedAt,
              now.timeIntervalSince(observedAt) <= UsageCache.maximumAge else { return }

        switch reading.state {
        case .live:
            break
        case .stale where reading.origin == .appCache:
            break
        default:
            return
        }

        var entry = accounts[account.id] ?? StoredAccount()
        var changed = false

        if reading.requiresScopeMatch {
            guard reading.sourceScope != nil else { return }
            if entry.scope != nil, !UsageScope.match(reading.sourceScope, entry.scope) {
                entry = StoredAccount(scope: reading.sourceScope)
                changed = true
            } else if entry.scope != reading.sourceScope {
                entry.scope = reading.sourceScope
                changed = true
            }
        }

        let cutoff = min(now, observedAt).addingTimeInterval(-Self.retention)

        for window in reading.windows where window.usedFraction.isFinite {
            if let resets = window.resetsAt, resets <= observedAt { continue }

            var samples = entry.windows[window.id] ?? []
            if let oldest = samples.first, oldest.at < cutoff {
                samples.removeAll { $0.at < cutoff }
            }
            if samples.count != (entry.windows[window.id]?.count ?? 0) {
                changed = true
            }

            if let last = samples.last {
                // Switching a balance ring's denominator (`sinceTopUp` vs
                // `yourBudget`) changes what the percentage is out of, so old
                // points cannot share the same curve.
                guard observedAt >= last.at else { continue }
                if last.estimate != window.estimate || last.balanceDenominator != window.balanceDenominator {
                    samples = []
                    changed = true
                } else if observedAt == last.at {
                    if abs(last.usedFraction - window.usedFraction) < 0.0001,
                       last.resetsAt == window.resetsAt, last.cycleID == window.cycleID {
                        if changed { entry.windows[window.id] = samples }
                        continue
                    }
                    let turned = Self.didTurnOver(window: window, observedAt: observedAt, since: last)
                    samples[samples.count - 1] = Point(
                        at: observedAt,
                        usedFraction: window.usedFraction,
                        resetsAt: window.resetsAt,
                        cycleID: window.cycleID,
                        estimate: window.estimate,
                        balanceDenominator: window.balanceDenominator,
                        cycle: turned ? last.cycle + 1 : last.cycle
                    )
                    entry.windows[window.id] = samples
                    changed = true
                    continue
                }
            }

            let nextCycle: Int
            if let last = samples.last {
                let turned = Self.didTurnOver(window: window, observedAt: observedAt, since: last)
                nextCycle = turned ? last.cycle + 1 : last.cycle
            } else {
                nextCycle = 0
            }

            let candidate = Point(
                at: observedAt,
                usedFraction: window.usedFraction,
                resetsAt: window.resetsAt,
                cycleID: window.cycleID,
                estimate: window.estimate,
                balanceDenominator: window.balanceDenominator,
                cycle: nextCycle
            )

            // Keep the first and second equal readings so a manual refresh can
            // form a flat two-point line right away, then fold rapid repeats
            // within a minute into the trailing point.
            if samples.count >= 2 {
                let penult = samples[samples.count - 2]
                let last = samples[samples.count - 1]
                if penult.cycle == candidate.cycle,
                   last.cycle == candidate.cycle,
                   abs(penult.usedFraction - last.usedFraction) < 0.0001,
                   abs(last.usedFraction - candidate.usedFraction) < 0.0001,
                   candidate.at.timeIntervalSince(penult.at) <= Self.coalesceInterval {
                    samples[samples.count - 1] = candidate
                } else {
                    samples.append(candidate)
                }
            } else {
                samples.append(candidate)
            }

            if samples.count > Self.compactionThreshold {
                samples = Self.compacted(samples)
            }

            entry.windows[window.id] = samples
            changed = true
        }

        guard changed else { return }
        if entry.windows.isEmpty, entry.scope == nil {
            accounts.removeValue(forKey: account.id)
        } else {
            accounts[account.id] = entry
        }
        pruneExpiredAccounts(before: cutoff)
        persist()
    }

    /// Drops every stored sample for `account` when credentials, site or the
    /// account itself are removed.
    func forget(_ account: AccountKey) {
        guard accounts.removeValue(forKey: account.id) != nil else { return }
        persist()
    }

    /// Returns the plotted series for `window` over `span`.
    func series(
        for account: AccountKey,
        window: UsageWindow,
        span: QuotaCurveSpan,
        scope: UsageScope? = nil,
        requiresScopeMatch: Bool = false,
        now: Date = Date()
    ) -> Series {
        guard let entry = accounts[account.id] else {
            return Series(segments: [], domain: nil)
        }
        if requiresScopeMatch, !UsageScope.match(scope, entry.scope) {
            return Series(segments: [], domain: nil)
        }
        let stored = (entry.windows[window.id] ?? []).filter { $0.estimate == window.estimate && $0.balanceDenominator == window.balanceDenominator }
        guard let latest = stored.last else {
            return Series(segments: [], domain: nil)
        }

        if RustMode.enabled, let series = RustRules.series(stored, window: window, span: span, now: now) {
            return series
        }

        switch span {
        case .currentWindow:
            // Do not carry an expired cycle's curve onto a freshly turned-over
            // window before the new cycle has been sampled.
            if Self.didTurnOver(window: window, observedAt: max(now, latest.at), since: latest) {
                return Series(segments: [], domain: nil)
            }
            let current = stored.filter { $0.cycle == latest.cycle }
            guard let first = current.first, let last = current.last else {
                return Series(segments: [], domain: nil)
            }
            let domain = current.count >= 2 && last.at > first.at ? (first.at...last.at) : nil
            return Series(segments: [current], domain: domain)

        case .day, .week:
            let length = span.duration ?? 86_400
            let end = max(now, latest.at)
            let start = end.addingTimeInterval(-length)
            let inRange = stored.filter { $0.at >= start && $0.at <= end }
            let grouped = Self.groupByCycle(inRange)
            return Series(segments: grouped, domain: start...end)
        }
    }

    /// Whether `window` observed at `observedAt` belongs to a new cycle after `previous`.
    nonisolated static func didTurnOver(window: UsageWindow, observedAt: Date, since previous: Point) -> Bool {
        if window.hasTurnedOver(since: previous.usedFraction, resetsAt: previous.resetsAt) {
            return true
        }
        guard window.kind != .balance, window.kind != .topUp else { return false }
        if let previousReset = previous.resetsAt, observedAt.timeIntervalSince(previousReset) > 60 {
            return true
        }
        if let previousID = previous.cycleID, let currentID = window.cycleID, previousID != currentID {
            return true
        }
        return false
    }

    nonisolated private static func groupByCycle(_ points: [Point]) -> [[Point]] {
        var segments: [[Point]] = []
        for point in points {
            if let lastCycle = segments.last?.last?.cycle, lastCycle == point.cycle {
                segments[segments.count - 1].append(point)
            } else {
                segments.append([point])
            }
        }
        return segments
    }

    /// Keep the endpoints and extrema of each 15-minute bucket within each
    /// cycle. Every retained point is an observation, including both sides of
    /// a reset. Dense polling can therefore cover the full retention period.
    nonisolated static func compacted(_ points: [Point]) -> [Point] {
        var result: [Point] = []
        var start = points.startIndex
        while start < points.endIndex {
            let first = points[start]
            let endTime = (floor(first.at.timeIntervalSinceReferenceDate / 900) + 1) * 900
            var end = start + 1
            var low = start
            var high = start
            while end < points.endIndex, points[end].cycle == first.cycle,
                  points[end].at.timeIntervalSinceReferenceDate < endTime {
                if points[end].usedFraction < points[low].usedFraction { low = end }
                if points[end].usedFraction > points[high].usedFraction { high = end }
                end += 1
            }
            for index in Set([start, low, high, end - 1]).sorted() {
                result.append(points[index])
            }
            start = end
        }
        return result
    }

    private func pruneExpiredAccounts(before cutoff: Date) {
        for (accountID, var stored) in accounts {
            var changed = false
            for (windowID, list) in stored.windows where list.first.map({ $0.at < cutoff }) == true {
                let kept = list.drop(while: { $0.at < cutoff })
                stored.windows[windowID] = kept.isEmpty ? nil : Array(kept)
                changed = true
            }
            if changed || stored.windows.isEmpty {
                accounts[accountID] = stored.windows.isEmpty ? nil : stored
            }
        }
    }

    /// Results from one refresh arrive on different turns. Batch them for
    /// up to a second without delaying the graph or an explicit flush.
    private func persist() {
        guard file != nil, !writeScheduled else { return }
        writeScheduled = true
        Task { [weak self] in
            try? await Task.sleep(for: .seconds(1))
            self?.enqueuePendingWrite()
        }
    }

    private func enqueuePendingWrite() {
        guard writeScheduled, let file else { return }
        writeScheduled = false
        disk.async { [accounts] in
            guard let data = try? JSONEncoder().encode(accounts) else { return }
            try? FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
            try? data.write(to: file, options: .atomic)
        }
    }

    /// Enqueue a marker behind each serial writer. All writers share a single
    /// deadline so a stalled volume cannot hold shutdown indefinitely.
    @discardableResult
    func flush(alongside writers: [DispatchQueue] = [], until deadline: DispatchTime = .distantFuture) -> Bool {
        enqueuePendingWrite()
        let group = DispatchGroup()
        for queue in [disk] + writers { queue.async(group: group) {} }
        return group.wait(timeout: deadline) == .success
    }
}
