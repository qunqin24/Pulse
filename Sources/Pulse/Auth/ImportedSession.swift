// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// A browser session as Pulse saves it when the cookies kept are the whole
/// session rather than named ones (`ProviderProfile.wholeSession`): every
/// cookie with its scope, and the browser it was read from.
///
/// **Why the scope is kept.** A read for `workbuddy.cn` returns the rows for
/// that host and every subdomain of it. Joined into one `name=value` header,
/// a cookie another subdomain set went to `www.workbuddy.cn` with the rest.
/// Saved with its domain, host-only flag, path and Secure flag, each cookie
/// goes only where the browser itself would send it (`header(for:)`).
///
/// **Why the browser is kept.** A site that binds its session to the
/// browser's User-Agent (WorkBuddy) needs the browser the cookies came from,
/// not whichever one is the default by the time of the next refresh.
///
/// A pasted `Cookie:` header has no scope, and is sent whole as before: it
/// was copied from a request to the host it is sent to. So is a session
/// saved before this existed, which cannot be told from a pasted one.
struct ImportedSession: Codable, Equatable, Sendable {
    /// Marks the saved value as this and not a header, and its version. No
    /// cookie header starts with `{`.
    var pulseSession = 1
    /// `BrowserCookies.Browser.rawValue`, kept as text so a browser a later
    /// version drops does not make the whole session unreadable.
    var browser: String?
    var cookies: [BrowserCookies.Cookie]

    init(browser: BrowserCookies.Browser?, cookies: [BrowserCookies.Cookie]) {
        self.browser = browser?.rawValue
        self.cookies = cookies
    }

    /// The browser the cookies were read from, when it is one Pulse knows.
    var source: BrowserCookies.Browser? { browser.flatMap(BrowserCookies.Browser.init(rawValue:)) }

    /// What is saved: one line of JSON.
    func encoded() -> String? {
        let encoder = JSONEncoder()
        encoder.outputFormatting = .sortedKeys
        return (try? encoder.encode(self)).flatMap { String(data: $0, encoding: .utf8) }
    }

    /// Whether a saved value is in this form, read or not.
    static func isStructured(_ saved: String) -> Bool {
        saved.trimmingCharacters(in: .whitespacesAndNewlines).hasPrefix("{")
    }

    /// The saved value read back, or nil for a header (pasted, or saved
    /// before the scope was kept) and for a value that does not read.
    static func decode(_ saved: String?) -> ImportedSession? {
        guard let saved, isStructured(saved),
              let session = try? JSONDecoder().decode(
                  ImportedSession.self, from: Data(saved.trimmingCharacters(in: .whitespacesAndNewlines).utf8)),
              session.pulseSession == 1
        else { return nil }
        return session
    }

    /// The `Cookie` header a browser would send with a request to `url`:
    /// only the cookies RFC 6265 sends there, the longer paths first
    /// (§5.4), or nil when none would go.
    func header(for url: URL) -> String? {
        let sent = cookies.enumerated()
            .filter { $0.element.isSent(to: url) }
            .sorted { ($0.element.path.count, -$0.offset) > ($1.element.path.count, -$1.offset) }
            .map { "\($0.element.name)=\($0.element.value)" }
        return sent.isEmpty ? nil : sent.joined(separator: "; ")
    }

    /// Every cookie as one header, for the credential field: what was read,
    /// not what any one request sends.
    var shown: String {
        cookies.map { "\($0.name)=\($0.value)" }.joined(separator: "; ")
    }

    /// The header to send to `url` from whatever is saved: built for `url`
    /// from an imported session, the value itself when it is a header, and
    /// nil for a saved value in this form that does not read — never sent
    /// raw, since it is JSON and not a header.
    static func header(from saved: String, for url: URL) -> String? {
        let trimmed = saved.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }
        guard isStructured(trimmed) else { return trimmed }
        return decode(trimmed)?.header(for: url)
    }

    /// What the credential field shows for a saved value: the cookies of an
    /// imported session as a header, else the value as saved.
    static func shown(_ saved: String) -> String {
        decode(saved)?.shown ?? saved
    }
}
