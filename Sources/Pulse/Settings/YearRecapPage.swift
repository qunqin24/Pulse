// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import AppKit
import WebKit

/// The animated year in review's page: the files under `YearRecap/`, played from the app's own bundle.
///
/// **Nothing is fetched.** The page is answered by `YearRecapFiles` under a scheme of its own, which serves the bundle's
/// files and nothing else, and its policy lets it load from there only. The reader's year reaches it as `PULSE_YEAR`, set
/// before its first script; it is not written to disk.
enum YearRecapPage {
    static let scheme = "pulse-recap"
    static let start = URL(string: "\(scheme)://year/posters/index.html")!
    static let policy = "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; connect-src 'self'"

    /// The year that can be played on a day, and nil for most of the year: it is offered from 1 December, for the year
    /// that is ending, to 30 January, for the one that has just ended.
    static func year(on date: Date = Date(), calendar: Calendar = Recap.calendar) -> Int? {
        let day = calendar.dateComponents([.year, .month, .day], from: date)
        guard let year = day.year, let month = day.month, let number = day.day else { return nil }
        return switch month {
        case 12: year
        case 1 where number <= 30: year - 1
        default: nil
        }
    }

    /// The word table the pages use (`YearRecap/shared/words/`), one for each language Pulse is translated into.
    static func language(for locale: Locale = LocalizationSource.locale) -> String {
        let language = Locale.Language(identifier: locale.language.maximalIdentifier)
        return switch language.languageCode {
        case .chinese: language.script == .hanTraditional ? "zh-Hant" : "zh-Hans"
        case .japanese: "ja"
        case .korean: "ko"
        case .russian: "ru"
        default: "en"
        }
    }

    /// The bundled file a path names, or nil for anything that is not one of the page's.
    static func file(at path: String, in bundle: Bundle = LocalizationSource.moduleBundle) -> URL? {
        let parts = path.split(separator: "/").map(String.init)
        guard parts.count >= 2, !parts.contains(where: { $0.hasPrefix(".") }), let resources = bundle.resourceURL else { return nil }
        let name = parts[parts.count - 1]
        let file: URL
        if parts.count == 2, parts[0] == "marks", name.hasSuffix(".svg") {
            guard let mark = bundle.url(forResource: String(name.dropLast(4)), withExtension: "svg") else { return nil }
            file = mark
        } else if parts.count == 2, parts[0] == "robots", ["open-bot-avatar.js", "open-bot-avatars.json"].contains(name) {
            file = resources.appending(path: name)
        } else {
            file = parts.reduce(resources.appending(path: "YearRecap")) { $0.appending(path: $1) }
        }
        return FileManager.default.fileExists(atPath: file.path) ? file : nil
    }

    static func type(of file: URL) -> String {
        switch file.pathExtension {
        case "html": "text/html; charset=utf-8"
        case "js": "text/javascript; charset=utf-8"
        case "css": "text/css; charset=utf-8"
        case "json": "application/json"
        case "svg": "image/svg+xml"
        case "png": "image/png"
        default: "application/octet-stream"
        }
    }

    private struct Extra: Encodable { let language: String, kept: String? }

    /// Hands the page its year. JSON is JavaScript, and this is a user script, not markup, so no name in it can close a tag.
    static func script(story: YearStory, language: String, kept: String?) throws -> String {
        let encoder = JSONEncoder()
        func json(_ value: some Encodable) throws -> String { String(decoding: try encoder.encode(value), as: UTF8.self) }
        return "globalThis.PULSE_YEAR = Object.assign(\(try json(story)), \(try json(Extra(language: language, kept: kept))));"
    }

    /// Whether a link in the letter may be handed to the system: a web page, or one of the two music apps it offers.
    static func opens(_ url: URL) -> Bool { ["https", "orpheus", "music"].contains(url.scheme?.lowercased()) }
}

final class YearRecapFiles: NSObject, WKURLSchemeHandler {
    func webView(_ webView: WKWebView, start task: any WKURLSchemeTask) {
        guard let url = task.request.url, let file = YearRecapPage.file(at: url.path), let data = try? Data(contentsOf: file),
              let response = HTTPURLResponse(url: url, statusCode: 200, httpVersion: "HTTP/1.1", headerFields: [
                  "Content-Type": YearRecapPage.type(of: file), "Content-Length": "\(data.count)",
                  "Content-Security-Policy": YearRecapPage.policy
              ]) else {
            task.didFailWithError(URLError(.fileDoesNotExist))
            return
        }
        task.didReceive(response)
        task.didReceive(data)
        task.didFinish()
    }

    // Answered at once above, so there is never one to stop.
    func webView(_ webView: WKWebView, stop task: any WKURLSchemeTask) {}
}
