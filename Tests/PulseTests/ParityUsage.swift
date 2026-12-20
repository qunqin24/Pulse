import Foundation
@testable import Pulse

typealias ParityObject = [String: Any]

/// The parity representation is independent of the cache and localized report.
enum ParityUsage {
    static func timestamp(_ date: Date) -> String {
        let formatter = ISO8601DateFormatter()
        formatter.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        return formatter.string(from: date)
    }

    static func parse(_ text: String) -> Date? {
        let formatter = ISO8601DateFormatter()
        formatter.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        return formatter.date(from: text)
    }

    private static func nullable<T>(_ value: T?) -> Any {
        if let value { return value }
        return NSNull()
    }

    private static func state(_ state: ProviderUsage.State) -> ParityObject {
        switch state {
        case .live: ["case": "live"]
        case .stale: ["case": "stale"]
        case .unavailable(let reason): ["case": "unavailable", "reason": reason.rawValue]
        }
    }

    private static func kind(_ kind: UsageWindow.Kind) -> ParityObject {
        switch kind {
        case .fiveHour: ["case": "fiveHour"]
        case .weekly: ["case": "weekly"]
        case .spend: ["case": "spend"]
        case .balance: ["case": "balance"]
        case .daily: ["case": "daily"]
        case .messages: ["case": "messages"]
        case .monthly: ["case": "monthly"]
        case .topUp: ["case": "topUp"]
        case .credits: ["case": "credits"]
        case .sharedCredits: ["case": "sharedCredits"]
        case .planCredits: ["case": "planCredits"]
        case .dedicatedCredits: ["case": "dedicatedCredits"]
        case .rewardCredits: ["case": "rewardCredits"]
        case .other(let seconds): ["case": "other", "seconds": seconds]
        }
    }

    private static func window(_ w: UsageWindow) -> ParityObject {
        [
            "id": w.id, "cycleID": nullable(w.cycleID), "kind": kind(w.kind), "scope": nullable(w.scope),
            "usedFraction": w.usedFraction, "windowSeconds": w.windowSeconds,
            "resetsAt": nullable(w.resetsAt.map(timestamp)), "reportsLength": w.reportsLength,
            "isExhausted": w.isExhausted, "reportsExhaustion": w.reportsExhaustion,
            "estimate": nullable(w.estimate?.rawValue), "label": nullable(w.label),
            "balanceDenominator": nullable(w.balanceDenominator.map { d -> ParityObject in
                ["amount": d.amount, "currency": d.currency]
            }),
            "nextExpiry": nullable(w.nextExpiry.map { e -> ParityObject in
                ["amount": e.amount, "at": timestamp(e.at), "coversRemainder": nullable(e.coversRemainder),
                 "lots": nullable(e.lots), "totalAmount": nullable(e.totalAmount)]
            }),
            "amounts": nullable(w.amounts.map { a -> ParityObject in
                ["used": a.used, "remaining": nullable(a.remaining), "limit": a.limit, "currency": nullable(a.currency)]
            }),
        ]
    }

    static func encode(_ u: ProviderUsage) -> ParityObject {
        [
            "account": ["provider": u.provider.rawValue, "slot": u.account.slot],
            "windows": u.windows.map(window), "observedAt": nullable(u.observedAt.map(timestamp)),
            "state": state(u.state), "plan": nullable(u.plan), "hasBalance": u.creditBalance != nil,
            "unitBalance": nullable(u.unitBalance.map { b -> ParityObject in
                ["amount": b.amount, "unit": b.unit, "reserved": nullable(b.reserved)]
            }),
            "creditRemaining": nullable(u.creditRemaining.map { b -> ParityObject in
                ["amount": b.amount, "currency": b.currency]
            }),
            "balanceExhausted": u.balanceExhausted,
            "metrics": u.metrics.map { m -> ParityObject in
                ["id": m.id, "label": m.label, "value": m.value, "unit": nullable(m.unit),
                 "history": m.history.map { p -> ParityObject in ["at": timestamp(p.at), "value": p.value] }]
            },
            "productShare": nullable(u.productShare.map { s -> ParityObject in
                ["rows": s.rows.map { r -> ParityObject in ["name": r.name, "percent": r.percent] },
                 "asOf": nullable(s.asOf.map(timestamp))]
            }),
            "responses": u.responses.map { r -> ParityObject in
                ["at": timestamp(r.at), "method": r.method, "address": r.address, "status": nullable(r.status),
                 "contentType": nullable(r.contentType), "body": r.body, "byteCount": r.byteCount]
            },
            "origin": nullable(u.origin?.rawValue), "isCached": u.isCached,
            "sourceScope": nullable(u.sourceScope.map { s -> ParityObject in
                ["route": s.route.rawValue, "organization": nullable(s.organization), "identity": nullable(s.identity)]
            }),
            "attempts": u.attempts.map { a -> ParityObject in
                ["route": a.route.rawValue, "state": state(a.state),
                 "discardedForAccountMismatch": a.discardedForAccountMismatch]
            },
        ]
    }
}
