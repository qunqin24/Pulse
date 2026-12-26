// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// The day Pulse was first opened on this Mac, written once and never changed.
/// For the yearly recap; kept in the defaults like any setting and sent nowhere.
///
/// **A copy older than this record is dated by what it already left behind**:
/// the creation date of Pulse's own folder in Application Support, which an
/// update does not touch, and the day `StarRequest` began to count. The
/// earliest is taken. With neither, it is the day this version first ran:
/// late for an older copy, but never a guess. See `Docs/architecture.md`.
enum FirstOpening {
    static let key = "settings.firstOpened"

    /// 30 August 2026 where that day begins first. No copy can have been
    /// opened before Pulse was published, so an earlier trace is a wrong clock.
    static let published = Date(timeIntervalSince1970: 1_787_997_600)

    /// The earliest trace that can be true, or `now`.
    static func earliest(of traces: [Date?], now: Date) -> Date {
        traces.compactMap { $0 }.filter { $0 >= published && $0 <= now }.min() ?? now
    }

    /// Called at launch. Does nothing once the day is recorded.
    static func note(
        now: Date = Date(), folder: URL = PulseStorage.directory, defaults: UserDefaults = .standard
    ) {
        guard date(in: defaults) == nil else { return }
        let created = try? folder.resourceValues(forKeys: [.creationDateKey]).creationDate
        defaults.set(earliest(of: [created, StarRequest.record(in: defaults).since], now: now), forKey: key)
    }

    static func date(in defaults: UserDefaults = .standard) -> Date? {
        defaults.object(forKey: key) as? Date
    }
}
