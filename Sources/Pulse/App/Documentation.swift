// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// The user's documentation on the website, in the language Pulse is set to.
///
/// Made from `Docs/guide` and `Docs/setup` by `Scripts/site_docs.py`, which has
/// every page in every language, so an address needs no fallback.
/// Docs/website.md.
enum Documentation {
    static let site = "https://qunqin24.github.io/Pulse/"

    /// `page` as the website has it: "extensions", or "setup/codex".
    static func url(_ page: String, language: String = YearRecapPage.language()) -> URL {
        let folder = switch language {
        case "zh-Hans": "zh/"
        case "en": ""
        default: language.lowercased() + "/"
        }
        return URL(string: "\(site)\(folder)docs/\(page)/")!
    }
}
