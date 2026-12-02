// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// Carries settings over the first time Pulse runs as an app bundle.
///
/// Without a bundle, `UserDefaults.standard` uses a domain named after the
/// process (`Pulse`), so a `swift run` build's settings are invisible to
/// `Pulse.app`, which would look like a fresh install and turn login-at-start
/// back on for a user who had turned it off. This copies the old domain once,
/// taking only keys the bundle's domain lacks; afterwards the two diverge on
/// purpose.
enum LegacyDefaults {
    /// What `UserDefaults.standard` resolves to for a bare executable.
    private static let looseBinaryDomain = "Pulse"
    private static let flag = "settings.adoptedLooseBinaryDefaults"

    static func migrateIfNeeded() {
        guard Bundle.main.bundleIdentifier != nil else { return }

        let defaults = UserDefaults.standard
        guard !defaults.bool(forKey: flag) else { return }
        defaults.set(true, forKey: flag)

        guard let legacy = defaults.persistentDomain(forName: looseBinaryDomain) else { return }

        for (key, value) in legacy where defaults.object(forKey: key) == nil {
            defaults.set(value, forKey: key)
        }
    }
}
