// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// The one-time card that says Pulse also runs on Windows
/// (`WindowsNoticeWindowController`).
///
/// **Once for each Mac, and only for somebody who already used Pulse.** An
/// existing user sees it on the first launch that can show it; a fresh install
/// has a first setup to go through and is never shown it. It counts as seen the
/// moment it is on screen, so closing it any way at all is the end of it.
/// Nothing is fetched: the card and its words are in the app.
/// See `Docs/update-message.md`.
enum WindowsNotice {
    /// Whether it is still to be shown. Absent until the first launch that
    /// knows of it.
    static let key = "settings.windowsNoticeWaits"

    /// The Windows previews, newest first, with how to install them. Only they
    /// are marked as prereleases, so the address outlives each one of them.
    static let page = URL(string: "https://github.com/qunqin24/Pulse/releases?q=prerelease%3Atrue")!

    /// **Called before settings are restored**, as `UpdateMessage.noteLaunch`
    /// is and for the same reason. Nothing is recorded outside a bundle.
    static func noteLaunch(current: String? = UpdateMessage.bundleVersion, defaults: UserDefaults = .standard) {
        guard current != nil, defaults.object(forKey: key) == nil else { return }
        defaults.set(defaults.object(forKey: ProviderSelection.hasRunKey) != nil, forKey: key)
    }

    static func isDue(current: String? = UpdateMessage.bundleVersion, defaults: UserDefaults = .standard) -> Bool {
        current != nil && defaults.bool(forKey: key)
    }

    static func markSeen(defaults: UserDefaults = .standard) {
        defaults.set(false, forKey: key)
    }
}
