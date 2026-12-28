// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

// The monthly recap's settings. Its notification is a rule in
// `AppSettings+Notifications`; `recapMonthlyPrice`'s normalising observer is
// in the main file.

extension AppSettings.Key {
    static let recapAnnouncedMonth = "settings.recapAnnouncedMonth"
    static let recapMonthlyPrice = "settings.recapMonthlyPrice"
    static let recapHidesProjects = "settings.recapHidesProjects"
    static let yearRecapBannerClosed = "settings.yearRecapBannerClosed"
    static func yearRecapLine(_ year: Int) -> String { "settings.yearRecapLine.\(year)" }
}

extension AppSettings {
    func recapAnnouncedMonthChanged(from old: String?) {
        guard recapAnnouncedMonth != old else { return }
        defaults.set(recapAnnouncedMonth, forKey: Key.recapAnnouncedMonth)
    }

    func recapHidesProjectsChanged(from old: Bool) {
        guard recapHidesProjects != old else { return }
        defaults.set(recapHidesProjects, forKey: Key.recapHidesProjects)
    }

    /// The line the reader wrote to themselves at the end of a year's letter, kept for the next year's (`YearRecapPage`). Never sent anywhere.
    func yearRecapLine(for year: Int) -> String? { defaults.string(forKey: Key.yearRecapLine(year)) }

    func keepYearRecapLine(_ line: String, for year: Int) {
        let line = String(line.trimmingCharacters(in: .whitespacesAndNewlines).prefix(200))
        if !line.isEmpty { defaults.set(line, forKey: Key.yearRecapLine(year)) }
    }

    /// The year whose review was taken off the settings panes. Next year's is shown again.
    var yearRecapBannerClosed: Int {
        get { defaults.integer(forKey: Key.yearRecapBannerClosed) }
        set { defaults.set(newValue, forKey: Key.yearRecapBannerClosed) }
    }

    /// The settings `init` has no parameter for.
    func restoreRecap(from defaults: UserDefaults) {
        recapAnnouncedMonth = defaults.string(forKey: Key.recapAnnouncedMonth)
        recapMonthlyPrice = RecapPrice.normalized(defaults.object(forKey: Key.recapMonthlyPrice) as? Double)
        recapHidesProjects = defaults.bool(forKey: Key.recapHidesProjects)
    }
}
