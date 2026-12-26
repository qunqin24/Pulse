// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation
import Testing
@testable import Pulse

/// The links to the website's documentation, against the files its pages are made from.
@Suite("Documentation links")
struct DocumentationTests {
    private static let root = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()

    @Test("Each language has its own address", arguments: [
        ("en", ""), ("zh-Hans", "zh/"), ("zh-Hant", "zh-hant/"), ("ja", "ja/"), ("ko", "ko/"), ("ru", "ru/"),
    ])
    func address(_ language: String, _ folder: String) throws {
        #expect(Documentation.url("setup/codex", language: language).absoluteString == "https://qunqin24.github.io/Pulse/\(folder)docs/setup/codex/")
        // The folders are the website's to name.
        let strings = try JSONSerialization.jsonObject(with: Data(contentsOf: Self.root.appending(path: "site/strings.json"))) as? [String: [String: Any]]
        #expect(strings?[language]?["path"] as? String == folder)
    }

    @Test("Setup help has a page for every provider")
    func setup() {
        for provider in Provider.allCases {
            let page = ConnectionRemedy.helpURL(for: provider).absoluteString.components(separatedBy: "/docs/").last ?? ""
            let file = page.hasPrefix("setup/") ? "Docs/\(page.dropLast()).md" : "Docs/guide/en/\(page.dropLast()).md"
            #expect(FileManager.default.fileExists(atPath: Self.root.appending(path: file).path), "\(provider.rawValue): \(file)")
        }
    }

    @Test("The guides the app opens are there in every language", arguments: ["en", "zh-Hans", "zh-Hant", "ja", "ko", "ru"])
    func guides(_ language: String) {
        for page in ["extensions", "integrations"] {
            #expect(FileManager.default.fileExists(atPath: Self.root.appending(path: "Docs/guide/\(language)/\(page).md").path))
        }
    }
}
