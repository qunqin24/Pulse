// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// How often in a row the Rust core was started and Pulse did not last.
///
/// A fault inside the core ends the app, and the switch is remembered: one
/// caused by a file read at every launch would end every launch before Settings
/// could be reached to turn it off. After three such starts the core stays off.
/// One counts as good once Pulse quits in order, or has run on for `settling`
/// after its first refresh.
enum CoreStarts {
    static let allowed = 3
    static let settling: Duration = .seconds(20)

    /// False when the core should not be started again.
    static func begin(in defaults: UserDefaults) -> Bool {
        let starts = defaults.integer(forKey: AppSettings.Key.rustCoreStarts)
        guard starts < allowed else {
            clear(in: defaults)
            return false
        }
        defaults.set(starts + 1, forKey: AppSettings.Key.rustCoreStarts)
        return true
    }

    static func clear(in defaults: UserDefaults) {
        defaults.removeObject(forKey: AppSettings.Key.rustCoreStarts)
    }
}
