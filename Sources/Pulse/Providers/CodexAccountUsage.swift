// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// Codex's account-level history: how many tokens went through, day by day,
/// plus the one-off credits that reset a rate limit early.
///
/// Background, not at-a-glance: fetched when the settings pane opens, not on
/// the refresh loop. Codex reports tokens, never money; cost comes from
/// `UsageLedger` (local transcripts priced by `ModelPrices`). What stays here
/// is only Codex's: the lifetime total and the reset credits.
struct CodexAccountUsage: Equatable, Sendable, Decodable {
    struct Day: Identifiable, Equatable, Sendable, Decodable {
        let date: Date
        let tokens: Int

        var id: Date { date }
    }

    struct ResetCredit: Equatable, Sendable, Decodable {
        let title: String
        let expiresAt: Date?
    }

    let days: [Day]
    let lifetimeTokens: Int
    let peakDailyTokens: Int
    let currentStreakDays: Int
    let longestStreakDays: Int
    let availableResetCredits: Int
    let nextExpiringCredit: ResetCredit?

    var todayTokens: Int { days.last?.tokens ?? 0 }

    func tokens(overLast days: Int) -> Int {
        self.days.suffix(days).reduce(0) { $0 + $1.tokens }
    }

    func recent(_ count: Int) -> [Day] { Array(days.suffix(count)) }
}

/// **What Codex said, or that it said nothing.** `unreported` (no reset-credit
/// block, or no app server) is shown as "Not available", not a count Pulse
/// worked out.
enum CodexResetCredits: Equatable, Sendable {
    case available(count: Int, nextExpiry: Date?)
    case unreported
    /// Nothing was asked. Apart from `unreported` because the remedy differs
    /// (issue #67: one "Not available" for both left two Macs guessing).
    case codexMissing
}

/// What the expiry reminder works from (`ResetReminderRule.creditDeadlines`):
/// only `available` credits **with** an `expiresAt`.
struct CodexResetCredit: Equatable, Sendable, Decodable {
    /// Codex's `id`; else title and expiry, which tell credits apart on the page.
    let id: String
    let expiresAt: Date
}

struct CodexResetCreditsReading: Equatable, Sendable {
    let summary: CodexResetCredits
    /// Nil (no reset-credit block) is not the same as an answer listing none.
    let expiring: [CodexResetCredit]?
}

/// Only the app server offers these (the usage endpoint carries limits, not
/// history), so this is unavailable when `codex` cannot be found.
struct CodexAccountUsageService: Sendable {
    let server: CodexAppServer

    func fetch() async -> CodexAccountUsage? {
        async let usage = server.accountUsage()
        async let limits = server.rateLimits()

        guard
            let usageData = try? await usage,
            let usageRoot = try? JSONSerialization.jsonObject(with: usageData) as? [String: Any]
        else { return nil }

        let limitData = try? await limits
        if RustMode.enabled {
            let decoder = JSONDecoder()
            decoder.dateDecodingStrategy = .secondsSince1970
            guard let data = RustBridge.core.codexDetails(usage: usageData, limits: limitData ?? Data("{}".utf8))
            else { return nil }
            return try? decoder.decode(CodexAccountUsage.self, from: data)
        }
        let limitsRoot = limitData
            .flatMap { try? JSONSerialization.jsonObject(with: $0) as? [String: Any] } ?? [:]

        return parse(usage: usageRoot, limits: limitsRoot)
    }

    /// One call (not the history's two), asked on every Codex refresh while the
    /// card's switch is on.
    func resetCredits() async -> CodexResetCreditsReading {
        let data: Data
        do {
            data = try await server.rateLimits()
        } catch CodexAppServer.Failure.executableNotFound {
            return CodexResetCreditsReading(summary: .codexMissing, expiring: nil)
        } catch {
            return CodexResetCreditsReading(summary: .unreported, expiring: nil)
        }
        if RustMode.enabled {
            struct Summary: Decodable {
                let count: Int?
                let expiry: Date?
                let expiring: [CodexResetCredit]?
            }
            let decoder = JSONDecoder()
            decoder.dateDecodingStrategy = .secondsSince1970
            if let bytes = RustBridge.core.codexDetails(usage: nil, limits: data),
               let result = try? decoder.decode(Summary.self, from: bytes) {
                return .init(summary: result.count.map { .available(count: $0, nextExpiry: result.expiry) } ?? .unreported,
                             expiring: result.expiring)
            }
        }
        guard let root = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else {
            return CodexResetCreditsReading(summary: .unreported, expiring: nil)
        }
        return CodexResetCreditsReading(summary: Self.resetCredits(in: root), expiring: Self.expiringCredits(in: root))
    }

    /// Static so it is testable without a server.
    static func expiringCredits(in limits: [String: Any]) -> [CodexResetCredit]? {
        guard limits["rateLimitResetCredits"] is [String: Any] else { return nil }
        return availableCredits(in: limits).compactMap { credit in
            guard let seconds = number(credit["expiresAt"]), seconds.isFinite else { return nil }
            let stated = (credit["id"] as? String) ?? (credit["id"] as? NSNumber)?.stringValue
            let id = stated.flatMap { $0.isEmpty ? nil : $0 }
                ?? "\(credit["title"] as? String ?? "")@\(Int(exactly: seconds.rounded()) ?? 0)"
            return CodexResetCredit(id: id, expiresAt: Date(timeIntervalSince1970: seconds))
        }
    }

    static func resetCredits(in limits: [String: Any]) -> CodexResetCredits {
        guard let credits = limits["rateLimitResetCredits"] as? [String: Any] else { return .unreported }
        let available = availableCredits(in: limits)
        // `Int(_:)` traps past its range and JSON is unbounded.
        let stated = number(credits["availableCount"]).flatMap { $0.isFinite && $0 >= 0 && $0 < 1_000_000 ? Int($0) : nil }
        guard let count = stated ?? (credits["credits"] != nil ? available.count : nil)
        else { return .unreported }
        let soonest = available.compactMap { number($0["expiresAt"]).map { Date(timeIntervalSince1970: $0) } }.min()
        return .available(count: count, nextExpiry: soonest)
    }

    private static func availableCredits(in limits: [String: Any]) -> [[String: Any]] {
        ((limits["rateLimitResetCredits"] as? [String: Any])?["credits"] as? [[String: Any]] ?? [])
            .filter { ($0["status"] as? String) == "available" }
    }

    private func parse(usage: [String: Any], limits: [String: Any]) -> CodexAccountUsage {
        let summary = usage["summary"] as? [String: Any] ?? [:]

        let days = (usage["dailyUsageBuckets"] as? [[String: Any]] ?? []).compactMap { bucket -> CodexAccountUsage.Day? in
            guard
                let text = bucket["startDate"] as? String,
                let date = Self.dayFormatter.date(from: text),
                let tokens = Self.number(bucket["tokens"])
            else { return nil }
            return CodexAccountUsage.Day(date: date, tokens: Int(tokens))
        }

        // The count shares the card's reading so they cannot disagree; Settings
        // hides the row at zero.
        let count: Int = switch Self.resetCredits(in: limits) {
        case .available(let count, _): count
        case .unreported, .codexMissing: 0
        }

        let soonest = Self.availableCredits(in: limits)
            .compactMap { credit -> CodexAccountUsage.ResetCredit? in
                guard let title = credit["title"] as? String else { return nil }
                return CodexAccountUsage.ResetCredit(
                    title: title,
                    expiresAt: Self.number(credit["expiresAt"]).map { Date(timeIntervalSince1970: $0) }
                )
            }
            .min { lhs, rhs in
                (lhs.expiresAt ?? .distantFuture) < (rhs.expiresAt ?? .distantFuture)
            }

        return CodexAccountUsage(
            days: days,
            lifetimeTokens: Int(Self.number(summary["lifetimeTokens"]) ?? 0),
            peakDailyTokens: Int(Self.number(summary["peakDailyTokens"]) ?? 0),
            currentStreakDays: Int(Self.number(summary["currentStreakDays"]) ?? 0),
            longestStreakDays: Int(Self.number(summary["longestStreakDays"]) ?? 0),
            availableResetCredits: count,
            nextExpiringCredit: soonest
        )
    }

    private static let dayFormatter: DateFormatter = {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "yyyy-MM-dd"
        return formatter
    }()

    private static func number(_ value: Any?) -> Double? {
        (value as? Double) ?? (value as? Int).map(Double.init) ?? (value as? NSNumber)?.doubleValue
    }
}
