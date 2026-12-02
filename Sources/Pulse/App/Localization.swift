// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation
import SwiftUI

/// The interface language: whatever the system is set to, or one the user has
/// picked explicitly.
enum AppLanguage: String, CaseIterable, Identifiable, Sendable {
    case system
    case english
    case chineseSimplified
    case chineseTraditional
    case japanese
    case korean
    case russian

    var id: String { rawValue }

    /// The locale to format dates, times and money in.
    ///
    /// Strings and numbers have to agree: English with a credit expiring "in
    /// 22天8小时" is a half-translated seam.
    var locale: Locale {
        switch self {
        case .system: .autoupdatingCurrent
        case .english: Locale(identifier: "en_US")
        case .chineseSimplified: Locale(identifier: "zh_Hans")
        case .chineseTraditional: Locale(identifier: "zh_Hant")
        case .japanese: Locale(identifier: "ja_JP")
        case .korean: Locale(identifier: "ko_KR")
        case .russian: Locale(identifier: "ru_RU")
        }
    }

    /// Name of the `.lproj` folder to read strings from, or `nil` to let the
    /// system choose. Lowercased because SwiftPM has lowercased these folder
    /// names when building the resource bundle; `loadTable` matches either.
    var bundleName: String? {
        switch self {
        case .system: nil
        case .english: "en"
        case .chineseSimplified: "zh-hans"
        case .chineseTraditional: "zh-hant"
        case .japanese: "ja"
        case .korean: "ko"
        case .russian: "ru"
        }
    }

    /// Languages are conventionally listed in their own language, so only the
    /// "follow the system" option gets translated.
    var title: String {
        switch self {
        case .system: .localized("System")
        case .english: "English"
        case .chineseSimplified: "简体中文"
        case .chineseTraditional: "繁體中文"
        case .japanese: "日本語"
        case .korean: "한국어"
        case .russian: "Русский"
        }
    }
}

/// Where `String.localized(_:)` reads from.
///
/// Normally the module's own bundle, which resolves against the system
/// language; a language picked in settings swaps in that `.lproj` sub-bundle so
/// the change applies without a relaunch.
enum LocalizationSource {
    private static let lock = NSLock()
    // Written only from the main thread when the setting changes, read from
    // anywhere a string is looked up; the lock covers the crossing.
    nonisolated(unsafe) private static var override: Bundle?
    nonisolated(unsafe) private static var chosen: AppLanguage = .system

    static var bundle: Bundle {
        lock.withLock { override } ?? .module
    }

    /// The module's bundle whatever the language, for tests reading the tables.
    static var moduleBundle: Bundle { .module }

    /// The language Pulse is set to, `.system` when it follows macOS.
    static var language: AppLanguage {
        lock.withLock { chosen }
    }

    /// The locale that goes with the language the strings are coming from.
    static var locale: Locale {
        lock.withLock { chosen }.locale
    }

    static func use(_ language: AppLanguage) {
        lock.withLock {
            chosen = language
            override = language.bundleName.flatMap(loadTable)
        }
    }

    /// Finds a language's `.lproj` bundle.
    ///
    /// Resolved against the names the bundle itself reports: SwiftPM lowercased
    /// `zh-Hans.lproj` on the way into the built bundle with no guarantee about
    /// the casing, and a hardcoded spelling silently leaves the app in the system
    /// language.
    private static func loadTable(named name: String) -> Bundle? {
        let match = Bundle.module.localizations.first {
            $0.caseInsensitiveCompare(name) == .orderedSame
        } ?? name

        if let path = Bundle.module.path(forResource: match, ofType: "lproj"),
           let bundle = Bundle(path: path) {
            return bundle
        }

        // By hand, in case the resource lookup above skips `.lproj` directories.
        return Bundle.module.resourceURL
            .map { $0.appendingPathComponent("\(match).lproj") }
            .flatMap { Bundle(url: $0) }
    }
}

extension LocalizationSource {
    /// The myriad units for a language that counts by 10⁴ and 10⁸ instead of
    /// by thousands, or nil where thousands are what a reader expects.
    ///
    /// None of these languages groups in thousands, so "419M" needs converting
    /// in the reader's head. The unit characters live here, not in the strings
    /// file: they belong to the numeral system, and a translator should not be
    /// offered them as text.
    ///
    /// **They differ across the four languages**, which is why this returns
    /// them rather than a `Bool`: 10⁸ is 亿 in simplified Chinese, 億 in
    /// traditional Chinese and Japanese, 억 in Korean. Printing 亿 to a Taiwanese
    /// or Japanese reader is the same mistake as leaving the number in millions.
    static var myriadUnits: (tenThousand: String, hundredMillion: String)? {
        myriadUnits(for: locale)
    }

    /// The same rule against a supplied locale. Not `private` so `MyriadUnitsTests`
    /// can ask it about a language the app is not currently set to; do not
    /// tidy it back.
    static func myriadUnits(for locale: Locale) -> (tenThousand: String, hundredMillion: String)? {
        let language = locale.language
        switch language.languageCode?.identifier {
        case "zh":
            // `script` is filled in for the identifiers `AppLanguage` builds
            // and for a maximised system locale; the regions are the fallback
            // for a plain "zh_TW" that never went through that.
            let traditional = language.script?.identifier == "Hant"
                || ["TW", "HK", "MO"].contains(language.region?.identifier ?? "")
            return traditional ? ("萬", "億") : ("万", "亿")
        case "ja": return ("万", "億")
        case "ko": return ("만", "억")
        default: return nil
        }
    }
}

extension String {
    /// Looks a key up in the app's current language.
    ///
    /// Always use this instead of letting SwiftUI localize implicitly:
    /// `Text("…")` resolves against `Bundle.main`, which for a SwiftPM target is
    /// the bare executable, while the `.lproj` folders are in `Bundle.module`, so
    /// implicit lookups fall through to the key and the app stays in English.
    static func localized(_ key: String.LocalizationValue) -> String {
        String(localized: key, bundle: LocalizationSource.bundle)
    }
}

extension Text {
    /// `Text` that resolves its key in the app's current language. See
    /// `String.localized(_:)` for why the implicit form can't be used.
    init(localized key: String.LocalizationValue) {
        self.init(String.localized(key))
    }
}
