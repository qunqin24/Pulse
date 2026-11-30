// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// The `User-Agent` a browser on this Mac sends, worked out from the version
/// of the copy installed — for a site that turns its own session away unless
/// it comes with the browser it was signed in with (WorkBuddy).
///
/// **Rebuilt, not read.** No browser writes its User-Agent anywhere Pulse
/// could look, but every one of these sends a fixed shape with only its
/// version in it: Chrome and Edge reduced theirs to the major version and
/// `0.0.0`, Safari names its own version beside a frozen WebKit, Firefox its
/// major version beside a frozen `rv:`. The macOS version in all four is
/// frozen too (`10_15_7`, `10.15`), whatever the Mac runs.
///
/// Brave, Vivaldi, Arc and ego lite send Chrome's shape with the Chromium
/// version they are built on, which their own version number does not give;
/// they answer nil rather than a guess.
enum BrowserUserAgent {
    /// The User-Agents to try for `browser`, the likeliest first: Chrome and
    /// Edge also offer the previous major version, the one still running
    /// after an update was installed and before the browser was restarted.
    /// Empty when the browser or its version cannot be found.
    static func candidates(
        for browser: BrowserCookies.Browser,
        version read: (BrowserCookies.Browser) -> String? = installedVersion
    ) -> [String] {
        // Digits and dots only: it goes into a header.
        guard let version = read(browser), version.allSatisfy({ $0.isASCII && ($0.isNumber || $0 == ".") })
        else { return [] }
        let major = version.split(separator: ".").first.flatMap { Int($0) }
        switch browser {
        case .chrome:
            guard let major, major > 1 else { return [] }
            return [chrome(major), chrome(major - 1)]
        case .edge:
            guard let major, major > 1 else { return [] }
            return [edge(major), edge(major - 1)]
        case .safari:
            guard major != nil else { return [] }
            return ["Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/\(version) Safari/605.1.15"]
        case .firefox:
            guard let major else { return [] }
            return ["Mozilla/5.0 (Macintosh; Intel Mac OS X 10.15; rv:\(major).0) Gecko/20100101 Firefox/\(major).0"]
        case .brave, .vivaldi, .arc, .egoLite:
            return []
        }
    }

    private static func chrome(_ major: Int) -> String {
        "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/\(major).0.0.0 Safari/537.36"
    }

    private static func edge(_ major: Int) -> String {
        chrome(major) + " Edg/\(major).0.0.0"
    }

    /// The installed copy's `CFBundleShortVersionString`, from its
    /// `Info.plist` — a file every app ships readable, so no permission is
    /// asked. The system folder first, then the user's own.
    static func installedVersion(of browser: BrowserCookies.Browser) -> String? {
        let bundle: String
        switch browser {
        case .chrome: bundle = "Google Chrome.app"
        case .edge: bundle = "Microsoft Edge.app"
        case .safari: bundle = "Safari.app"
        case .firefox: bundle = "Firefox.app"
        case .brave, .vivaldi, .arc, .egoLite: return nil
        }
        let folders = ["/Applications", NSHomeDirectory() + "/Applications"]
        for folder in folders {
            let plist = URL(fileURLWithPath: folder).appending(path: bundle).appending(path: "Contents/Info.plist")
            guard
                let data = try? Data(contentsOf: plist),
                let info = try? PropertyListSerialization.propertyList(from: data, format: nil) as? [String: Any],
                let version = info["CFBundleShortVersionString"] as? String,
                !version.isEmpty
            else { continue }
            return version
        }
        return nil
    }
}
