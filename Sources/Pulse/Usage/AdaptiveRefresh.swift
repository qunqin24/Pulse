// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// How long to wait before asking again, when the interval is left on
/// automatic.
///
/// The strongest signal is local: the agents write their transcripts to this
/// Mac, so Pulse can see whether one is running right now without asking any
/// server. Every signal is a reason to wait *longer* than the floor, so a new
/// signal can only ever save requests, never spend more of them.
enum AdaptiveRefresh {
    static let floor: TimeInterval = 120
    static let ceiling: TimeInterval = 1800

    /// The longest to leave a provider whose spending this Mac cannot see.
    ///
    /// A provider spent through its own API (DeepSeek's balance drains on
    /// DeepSeek's servers) never fires a local signal, so without this it would
    /// always land on the ceiling: it waits because nothing changed, and nothing
    /// appears to change because it waited. Five minutes rather than the floor,
    /// since the absence of a signal is not evidence of activity. A constrained
    /// Mac or a hidden panel still wins, being facts about this machine.
    static let unwatchedCeiling: TimeInterval = 300

    struct Signals: Sendable, Equatable {
        var lastAgentActivity: Date?
        var lastChange: Date?
        /// When the user last hovered the rail to read a card.
        var lastLooked: Date?
        var isPanelVisible: Bool = true
        /// Low power mode, a hot machine, or the display asleep.
        var isConstrained: Bool = false
    }

    /// - Parameter isWatched: whether this Mac can see the thing being spent.
    ///   False for a provider billed entirely on its own servers, which the
    ///   signals below are blind to.
    static func interval(for signals: Signals, isWatched: Bool = true, now: Date = Date()) -> TimeInterval {
        if signals.isConstrained { return ceiling }

        // The panel coming back triggers a refresh of its own.
        if !signals.isPanelVisible { return ceiling }

        let cap = isWatched ? ceiling : unwatchedCeiling

        let ages = [signals.lastAgentActivity, signals.lastChange, signals.lastLooked]
            .compactMap { $0.map { now.timeIntervalSince($0) } }
            .filter { $0 >= 0 }

        guard let quiet = ages.min() else { return cap }

        let wait: TimeInterval = switch quiet {
        case ..<(5 * 60): floor
        case ..<(60 * 60): 300
        case ..<(4 * 60 * 60): 900
        default: ceiling
        }
        return min(wait, cap)
    }
}
