// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// Whether the Claude desktop app and the Claude Code CLI are signed in as the
/// same person.
///
/// **Why this cannot simply be asked.** The desktop route exists precisely for
/// the moment the CLI's own login is dead — that is when `.automatic` reaches
/// for it — and `GET /api/oauth/profile`, the only thing that would say whose
/// login the CLI holds, needs that dead token to answer. So the question has
/// to be settled *earlier*: the profile call already goes out every six hours
/// while the token still works, for the plan's name, and what it says about
/// whose account it is is remembered here. The desktop route then compares
/// against that, however long ago it was.
///
/// **Unknown means yes.** Someone who works only in the desktop app may never
/// have had a working CLI token on this Mac, and refusing the route until one
/// appeared would withhold it from exactly the person it was built for. The
/// same holds after an upgrade: the record older builds wrote is not trusted
/// (it may be an added account's), so until the CLI's own profile answers
/// again the question is unknown, and the fallback stays available.
///
/// **Like is compared with like.** Which of account id, email and
/// organisation id a reply carries has changed before. Flattened into one set,
/// a profile with only an organisation and a bootstrap with only an account
/// would come out "different". A mismatch counts only when both sides stated
/// that kind.
enum ClaudeAccountIdentity {
    /// The identifiers one reply gives for whoever it belongs to.
    struct Fingerprint: Equatable, Sendable, Codable {
        var accounts: Set<String> = []
        var organizations: Set<String> = []
        var emails: Set<String> = []

        var isEmpty: Bool { accounts.isEmpty && organizations.isEmpty && emails.isEmpty }
    }

    enum Verdict {
        case same
        case different
        /// Nothing comparable on one side or the other.
        case unknown
    }

    /// From `GET /api/oauth/profile`, which is the CLI's own login.
    ///
    /// Only the identifying fields are read, and they are never displayed or
    /// sent anywhere.
    static func fingerprint(fromProfile root: [String: Any]) -> Fingerprint {
        let account = root["account"] as? [String: Any] ?? root
        let organization = root["organization"] as? [String: Any]

        return Fingerprint(
            accounts: ids(account["uuid"], account["id"]),
            organizations: ids(organization?["uuid"], organization?["id"]),
            emails: ids(account["email_address"], account["email"])
        )
    }

    /// From `GET claude.ai/api/bootstrap`, which is the desktop app's session.
    static func fingerprint(fromBootstrap root: [String: Any]) -> Fingerprint {
        let account = root["account"] as? [String: Any] ?? [:]
        let memberships = account["memberships"] as? [[String: Any]] ?? []
        let organizations = memberships.compactMap { $0["organization"] as? [String: Any] }

        var found = Fingerprint(
            accounts: ids(account["uuid"], account["id"]),
            emails: ids(account["email_address"], account["email"])
        )
        // Every organisation the account belongs to, not only the active one:
        // the CLI may be sitting in a different one of the same person's
        // organisations, and that is the same person.
        found.organizations = Set(organizations.flatMap { ids($0["uuid"], $0["id"]) })
        return found
    }

    private static func ids(_ values: Any?...) -> Set<String> {
        Set(values.compactMap { ($0 as? String)?.lowercased() }.filter { !$0.isEmpty })
    }

    /// Remembered across launches: the token it came from expires in hours,
    /// while the question it answers can be asked days later.
    ///
    /// Only the CLI's own account may set it: an added account goes through
    /// the same profile endpoint with a token Pulse holds, and its identity
    /// must not replace who the CLI is signed in as.
    static func remember(
        _ fingerprint: Fingerprint,
        for account: AccountKey,
        defaults: UserDefaults = .standard
    ) {
        guard account == AccountKey(.claudeCode), !fingerprint.isEmpty else { return }
        guard let data = try? JSONEncoder().encode(fingerprint) else { return }
        defaults.set(data, forKey: key)
        defaults.removeObject(forKey: legacyKey)
    }

    static func remembered(defaults: UserDefaults = .standard) -> Fingerprint? {
        guard let data = defaults.data(forKey: key) else { return nil }
        return try? JSONDecoder().decode(Fingerprint.self, from: data)
    }

    // Older builds also wrote added accounts into this preference, so it is
    // never read: it may be someone else's. The next primary profile removes it.
    private static let legacyKey = "claudeCode.accountFingerprint"
    private static let key = "claudeCode.primaryAccountFingerprint"

    static func compare(_ one: Fingerprint, _ other: Fingerprint) -> Verdict {
        let pairs = [
            (one.accounts, other.accounts),
            (one.emails, other.emails),
            (one.organizations, other.organizations),
        ]

        // A team can include two different people. Where both replies name
        // the person, a shared organisation cannot override that comparison.
        for (left, right) in pairs where !left.isEmpty && !right.isEmpty {
            return left.isDisjoint(with: right) ? .different : .same
        }
        return .unknown
    }

    /// Whether a desktop reading may stand in for the CLI's account.
    static func maySubstitute(_ desktop: Fingerprint, defaults: UserDefaults = .standard) -> Bool {
        // Nothing remembered (desktop-only use, or an upgrade that has not yet
        // seen the CLI's profile) is unknown, and unknown means yes.
        guard let known = remembered(defaults: defaults) else { return true }
        return compare(known, desktop) != .different
    }
}
