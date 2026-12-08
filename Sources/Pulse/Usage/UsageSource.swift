// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// Which route a provider's figures are read by.
///
/// Both providers can be reached two ways, and the two differ in more than
/// plumbing: the endpoint is live but undocumented and needs a stored login,
/// while the other route goes through the provider's own tooling — no
/// credentials for Pulse to hold, but it can only report what that tooling
/// last saw.
///
/// `.automatic` is the default and is what should stay the default: it takes
/// the endpoint when it can and the other route when it can't, which is the
/// behaviour that survives an expired token without anyone noticing. The
/// explicit choices exist for when you want to know which one you're looking
/// at, or to pin one because the other is misbehaving.
enum UsageSource: String, CaseIterable, Identifiable, Sendable {
    /// Endpoint first, the provider's own tooling as a fallback.
    case automatic
    /// Only the provider's usage endpoint.
    case endpoint
    /// Only the route through the provider's own tooling.
    case tooling
    /// Only the session the provider's own desktop app is signed in with.
    ///
    /// For Antigravity, its desktop app's language server (Settings: *Desktop
    /// app*); it has no endpoint of its own to offer.
    ///
    /// For Claude Code, the **primary** account's only. `.automatic`
    /// does fall back to it — but only once the keychain has already been
    /// granted, which is what keeps a default from going looking for a prompt
    /// of its own. Pinning it here means the other two routes are not tried at
    /// all, so a failure is reported rather than quietly answered elsewhere.
    case desktopApp
    /// Only the key pasted into Settings (OpenCode Go: or the one OpenCode
    /// saved, which is the same kind of credential).
    case apiKey
    /// Only the session read from the browser.
    case browserSession
    /// Only the login the provider's own tool saved on this Mac.
    case savedLogin
    /// Only the account signed in to in Pulse itself.
    case pulseSignIn

    var id: String { rawValue }

    /// The routes an account actually has. A picker offering one that cannot
    /// work is a control whose only outcome is an error.
    ///
    /// The desktop route is the **primary** account's alone: what it reads is
    /// the one session the desktop app is signed in with, which belongs to
    /// whichever account that is — not to a second account Pulse signed in to
    /// itself. Offered on an added account it would be a choice `fetchAdded`
    /// silently ignores, which is a control that lies about what it did.
    ///
    /// **Antigravity's are automatic, the CLI and the desktop app** — the
    /// `agy` CLI as the tooling route and the editor's language server as
    /// the desktop one. It has no endpoint, so none is offered.
    ///
    /// **Every provider with more than one route offers them** (#134's
    /// follow-up, 2026-12-02): the ten that used to choose in code — a pasted
    /// key over a saved one, a console session behind a key — offer the same
    /// picker as the CLIs. `.automatic` is the order they always took.
    /// One route is `[.automatic]`, and the row states it instead
    /// (`Provider.statedRoute`).
    static func options(for account: AccountKey) -> [UsageSource] {
        switch account.provider {
        case .antigravity: [.automatic, .tooling, .desktopApp]
        case .claudeCode: account.isPrimary
            ? [.automatic, .endpoint, .tooling, .desktopApp]
            : [.automatic, .endpoint, .tooling]
        case .codex, .volcengine, .devin: [.automatic, .endpoint, .tooling]
        case .openCodeGo, .deepSeek: [.automatic, .apiKey, .browserSession]
        case .openDesign: [.automatic, .browserSession, .desktopApp]
        case .workBuddy: [.automatic, .desktopApp, .browserSession]
        case .jetBrainsAI: [.automatic, .desktopApp, .pulseSignIn]
        case .glmCoding, .commandCode, .codebuff, .huggingFace, .kiloCode: [.automatic, .apiKey, .savedLogin]
        case .grokBot: [.automatic, .pulseSignIn, .savedLogin]
        default: [.automatic]
        }
    }

    /// Whether *this route on this account* only produces a reading while the
    /// tool is being used, so old figures mean idleness rather than a fault.
    ///
    /// **A property of the route, not of the provider.** Claude Code has four
    /// routes and only one of them is a push: the status line writes when a
    /// response lands, and its capture is marked stale ten minutes later —
    /// which says nobody has used Claude Code since lunch. `.endpoint` and
    /// `.desktopApp` ask a server on every pass, and an **added** account has
    /// no status line at all (`ClaudeCodeUsageService` reaches those over HTTP
    /// and nothing else). Asked of the provider instead, this silenced a real
    /// outage on three of the four — for the provider Pulse is most about,
    /// while the identical outage on Codex still alerted.
    ///
    /// `.automatic` remains conservative: this rule is based on the configured
    /// route, not the per-check provenance now retained for diagnostics. Older
    /// cache entries have no origin, and a capture remains an eligible answer.
    ///
    /// Read by `AlertMemory` as `staleMeansFailure` — see
    /// [Docs/notifications.md](../../Docs/notifications.md).
    func reportsOnlyWhenUsed(for account: AccountKey) -> Bool {
        guard account.provider == .claudeCode, account.isPrimary else { return false }
        return self == .automatic || self == .tooling
    }

    var title: String {
        switch self {
        case .automatic: .localized("Automatic")
        case .endpoint: .localized("Usage endpoint")
        case .tooling: .localized("Provider tooling")
        case .desktopApp: .localized("Desktop app")
        case .apiKey: .localized("API key")
        case .browserSession: .localized("Browser session")
        case .savedLogin: .localized("Saved login")
        case .pulseSignIn: .localized("Sign-in in Pulse")
        }
    }

    /// The name in a provider's picker, where the route is one program or
    /// one account.
    func title(for provider: Provider) -> String {
        switch (self, provider) {
        case (.tooling, .antigravity): .localized("CLI")
        case (.desktopApp, .jetBrainsAI): .localized("IDE's saved quota")
        case (.pulseSignIn, .jetBrainsAI): .localized("JetBrains account")
        case (.pulseSignIn, .grokBot): .localized("Grok Build account")
        case (.savedLogin, .grokBot): .localized("Grok Build app's login")
        default: title
        }
    }

    /// What a route of one of the providers whose choice used to be made in
    /// code does, or nil for the others (`detail(for:)` answers those).
    private func pickedRouteDetail(for provider: Provider) -> String? {
        let name = provider.displayName
        switch (self, provider) {
        case (.automatic, .openCodeGo), (.automatic, .deepSeek):
            return .localized("Uses the key when it answers, else the console session.")
        case (.automatic, .openDesign):
            return .localized("Uses the browser session, else the login the Open Design app saved.")
        case (.automatic, .workBuddy):
            return .localized("Asks the WorkBuddy app while it is open, else uses the browser session.")
        case (.desktopApp, .workBuddy):
            return .localized("Asks only the WorkBuddy app, with its own sign-in, while it is open.")
        case (.automatic, .jetBrainsAI):
            return .localized("Reads the quota the IDE saved, else asks JetBrains once you sign in.")
        case (.automatic, .grokBot):
            return .localized("Uses your Grok Build sign-in in Pulse, else the Grok Build app's login.")
        case (.automatic, .glmCoding), (.automatic, .commandCode), (.automatic, .codebuff),
             (.automatic, .huggingFace), (.automatic, .kiloCode):
            return .localized("Uses the key you entered, else the login saved on this Mac.")
        case (.apiKey, .openCodeGo):
            return .localized("Uses the key you entered, or the one OpenCode saved.")
        case (.apiKey, _):
            return .localized("Uses only the key you entered.")
        case (.browserSession, _):
            return .localized("Reads the console with your signed-in browser session.")
        case (.savedLogin, .glmCoding):
            return .localized("Uses the key file a GLM tool saved on this Mac.")
        case (.savedLogin, .grokBot):
            return .localized("Reads your account's limits with the login Grok Build saved.")
        case (.savedLogin, _), (.desktopApp, .openDesign):
            return .localized("Uses the login \(name) saved on this Mac.")
        case (.desktopApp, .jetBrainsAI):
            return .localized("Reads only the quota the IDE saved.")
        case (.pulseSignIn, .jetBrainsAI):
            return .localized("Asks JetBrains with the account you signed in to.")
        case (.pulseSignIn, .grokBot):
            return .localized("Asks Grok Build with the account you signed in to.")
        default:
            return nil
        }
    }

    /// What the tooling route actually is, which differs per provider.
    func detail(for provider: Provider) -> String {
        if let picked = pickedRouteDetail(for: provider) { return picked }
        // Every other profiled provider has one route, stated rather than
        // offered (`Provider.statedRoute`) — except `.automatic`, which
        // matches first regardless of provider, exactly as it does below.
        guard let written = provider.handWritten else {
            return self == .automatic
                ? .localized("Use the endpoint when possible, the other route when not.")
                : .localized("Uses the key you entered.")
        }
        if self == .automatic, written == .antigravity {
            return .localized("Reads Antigravity while it is open, else the agy CLI.")
        }
        return switch (self, written) {
        case (.automatic, _):
            .localized("Use the endpoint when possible, the other route when not.")
        case (.endpoint, .claudeCode):
            .localized("Reads your account's limits with the login Claude Code saved.")
        case (.endpoint, .codex):
            .localized("Reads your account's limits with the login Codex saved.")
        case (.tooling, .claudeCode):
            .localized("Uses whatever Claude Code last reported to its status line.")
        case (.tooling, .codex):
            .localized("Asks the Codex app server, which signs in on its own.")
        case (.desktopApp, .claudeCode):
            .localized("Uses the session the Claude desktop app is signed in with.")
        case (.desktopApp, .codex):
            // Never shown: `options(for:)` doesn't offer it, and `source(for:)`
            // won't return it for anything but Claude Code.
            .localized("Use the endpoint when possible, the other route when not.")
        case (_, .kiro):
            .localized("Asks Kiro CLI over ACP, using the login it already saved.")
        case (.endpoint, .volcengine):
            .localized("Signs Volcengine's usage API with the access keys you entered.")
        case (.tooling, .volcengine):
            .localized("Asks arkcli, using the login it already saved.")
        case (.desktopApp, .volcengine):
            // Never shown: `options(for:)` offers it to Claude Code alone.
            .localized("Use the endpoint when possible, the other route when not.")
        case (_, .openCodeGo), (_, .kimiCode), (_, .zai), (_, .glmCoding),
             (_, .minimax), (_, .copilot), (_, .commandCode), (_, .deepSeek),
             (_, .sub2api), (_, .newAPI), (_, .v2ex), (_, .pulseExtension):
            // Never shown either — one route, and it needs a key.
            .localized("Uses the key you entered.")
        case (.endpoint, .devin):
            .localized("Asks Devin for your quota, with the token you entered.")
        case (.tooling, .devin):
            .localized("Reads what Devin saved the last time it started.")
        case (.desktopApp, .devin):
            // Never shown: `options(for:)` offers it to Claude Code alone.
            .localized("Use the endpoint when possible, the other route when not.")
        case (_, .grokBot):
            // Never shown: one route, and it borrows the login Cursor stored,
            // since Grok Bot is billed against that account.
            .localized("Reads your account's limits with the login Grok Build saved.")
        case (_, .grok):
            // Never shown: one route, and it borrows the login Grok's own CLI
            // stored, exactly as Cursor's does.
            .localized("Reads your account's limits with the login Grok saved.")
        case (_, .xiaomiMiMo):
            // Never shown: one route, and it reads the console with the
            // browser session rather than with a key.
            .localized("Reads the console with your signed-in browser session.")
        case (_, .qoder):
            // Never shown: one route, the account page's own request, made
            // with the browser session for the site that was chosen.
            .localized("Reads your credits with your signed-in browser session.")
        case (_, .stepFun):
            // Never shown: one route, the console's own request, made with the
            // browser session for the site that was chosen.
            .localized("Reads your Step Plan with your signed-in browser session.")
        case (_, .ollamaCloud):
            // Never shown: one route, and it reads a page rather than an API.
            .localized("Reads your quota from Ollama's own settings page.")
        case (.tooling, .antigravity):
            .localized("Asks the agy CLI, using the login it already saved.")
        case (.desktopApp, .antigravity), (.endpoint, .antigravity):
            // `.endpoint` is never offered (`options(for:)`).
            .localized("Asks the language server Antigravity runs while it is open.")
        case (_, .cursor):
            // Never shown, for the same reason: one route.
            .localized("Reads your account's limits with the login Grok Build saved.")
        case (.apiKey, _), (.browserSession, _), (.savedLogin, _), (.pulseSignIn, _):
            // Never shown: `options(for:)` offers these only to providers
            // `pickedRouteDetail` answers.
            .localized("Uses the key you entered.")
        }
    }
}

/// How often Pulse asks the providers for fresh figures.
///
/// The default is `.automatic`, and it should stay that way. These are someone
/// else's servers doing us a favour, and a fixed minute spends the same number
/// of requests at three in the morning as it does mid-session — for figures
/// that, when nothing is running, haven't moved in hours. The fixed choices
/// are kept for when you want to know exactly what Pulse is doing.
enum RefreshInterval: Int, CaseIterable, Identifiable, Sendable {
    /// Paces itself. See `AdaptiveRefresh` for what it reacts to.
    case automatic = 0
    case halfMinute = 30
    case minute = 60
    case twoMinutes = 120
    case fiveMinutes = 300
    case tenMinutes = 600
    case thirtyMinutes = 1800

    static let `default` = RefreshInterval.automatic

    var id: Int { rawValue }

    /// Nil when the wait is worked out afresh at each tick.
    var seconds: TimeInterval? { self == .automatic ? nil : TimeInterval(rawValue) }

    var title: String {
        // Same word as the connection setting's automatic, and the same idea:
        // let Pulse decide unless you have a reason not to.
        if self == .automatic { return .localized("Automatic") }

        // Interpolate a string, never the integer directly: an `Int` in a
        // localization key produces `%lld`, which won't match a `%@` entry in
        // the strings file and silently falls through to English.
        if rawValue < 60 { return .localized("\("\(rawValue)") seconds") }


        let minutes = rawValue / 60
        return minutes == 1
            ? .localized("1 minute")
            : .localized("\("\(minutes)") minutes")
    }
}

/// How big the floating panel is drawn.
///
/// One multiplier applied to every measurement in `DockLayout` and
/// `DetailCardLayout`, so the AppKit window frame and the SwiftUI content
/// scale together — they are computed from the same constants, which is what
/// keeps them from drifting apart.
enum PanelSize: String, CaseIterable, Identifiable, Sendable {
    case small
    case standard
    case large

    static let `default` = PanelSize.standard

    var id: String { rawValue }

    /// Deliberately modest steps. The panel sits over the user's work all day;
    /// "large" is meant to be readable from further away, not to take over the
    /// side of the display.
    var scale: CGFloat {
        switch self {
        case .small: 0.82
        case .standard: 1
        case .large: 1.22
        }
    }

    var title: String {
        switch self {
        case .small: .localized("Small")
        case .standard: .localized("Standard")
        case .large: .localized("Large")
        }
    }
}

/// How much air there is between the rings.
///
/// Separate from `PanelSize`, which scales everything at once — this moves only
/// the gap, so the rings stay the size they were and the rail gets shorter or
/// longer around them. Someone watching seven accounts wants it tighter than
/// someone watching two, and that is not the same wish as wanting bigger rings.
/// How a limit's bar is drawn on the card and in the menu.
///
/// Continuous is the bar Pulse has always drawn. Segmented draws the same
/// fraction as a row of thin ticks, lit up to it — taller, so the ticks read
/// as ticks, which is why it is a `PanelMetrics` entry: the card's frame is
/// worked out from `DetailCardLayout.progressBarHeight` before SwiftUI lays
/// anything out.
enum UsageBarStyle: String, CaseIterable, Identifiable, Sendable {
    case continuous
    case segmented

    static let `default` = UsageBarStyle.continuous

    var id: String { rawValue }

    var title: String {
        switch self {
        case .continuous: .localized("Continuous")
        case .segmented: .localized("Segmented")
        }
    }
}

enum RailSpacing: String, CaseIterable, Identifiable, Sendable {
    case compact
    case standard
    case roomy

    static let `default` = RailSpacing.standard

    var id: String { rawValue }

    /// Applied to `DockLayout.itemSpacing`, so the standard one is what the
    /// rail has always been.
    var scale: CGFloat {
        switch self {
        case .compact: 0.6
        case .standard: 1
        case .roomy: 1.4
        }
    }

    var title: String {
        switch self {
        case .compact: .localized("Tight")
        case .standard: .localized("Standard")
        case .roomy: .localized("Loose")
        }
    }
}

/// Which end of an allowance window the neutral outer clock arc measures.
///
/// Elapsed keeps the behaviour Pulse shipped with. Remaining turns the same
/// provider-reported reset and duration into a countdown: full when the window
/// opens, empty when it resets. Neither direction invents a duration where the
/// provider did not state one.
enum WindowClockDirection: String, CaseIterable, Identifiable, Sendable {
    case elapsed
    case remaining

    static let `default` = WindowClockDirection.elapsed

    var id: String { rawValue }

    var title: String {
        switch self {
        case .elapsed: .localized("Elapsed")
        case .remaining: .localized("Remaining")
        }
    }
}

/// The scale every panel measurement is multiplied by.
///
/// A stored value rather than something threaded through every call site,
/// because the measurements are read from both sides of the AppKit/SwiftUI
/// boundary — the panel's frame is computed from them before SwiftUI has laid
/// anything out. Written on the main thread when the setting changes and read
/// from layout; the lock covers the crossing, the same way `LocalizationSource`
/// handles its bundle.
enum PanelMetrics {
    private static let lock = NSLock()
    nonisolated(unsafe) private static var stored: CGFloat = PanelSize.default.scale

    /// Whether the rail keeps its percent labels when it is lying along the
    /// top of the screen. Off by default: a horizontal rail is under the menu
    /// bar, where a second line of type turns a compact pill into a banner.
    ///
    /// Kept here beside the scale rather than passed down because it changes
    /// the rail's *thickness*, which the AppKit window frame is worked out
    /// from before SwiftUI has laid anything out — the same reason `scale`
    /// lives here. `AppSettings` writes both.
    /// The gap between rings, as a multiplier. Here rather than passed down
    /// for the same reason as the scale: it changes the rail's length, and the
    /// AppKit frame is worked out from that before SwiftUI lays anything out.
    nonisolated(unsafe) private static var storedSpacing = RailSpacing.default.scale

    nonisolated(unsafe) private static var storedTopPercentages = false
    /// The same for a rail down a side, where the default is the other way
    /// round: the label sits under its ring and costs nothing there.
    nonisolated(unsafe) private static var storedSidePercentages = true

    /// Whether the percent label is drawn *above* its ring rather than below.
    ///
    /// Here beside the others because it moves where a ring's centre sits
    /// inside its item, and the hit testing has to agree with the drawing to
    /// within a point or a click lands beside the ring it appears to be on.
    nonisolated(unsafe) private static var storedLabelAboveRing = false
    /// `AppSettings.freeAcrossFiguresBeside`, for `DockLayout.labelsBeside`.
    nonisolated(unsafe) private static var storedFreeAcrossBeside = false
    nonisolated(unsafe) private static var storedForecast = false

    /// Whether the rail's ends are half circles rather than softened corners.
    ///
    /// Here with the rest because it moves `DockLayout.verticalPadding`: the
    /// two styles sit the end ring differently in the end, so the rail is
    /// 16pt longer with round ends and the AppKit frame is worked out from
    /// that before SwiftUI lays anything out.
    nonisolated(unsafe) private static var storedRoundEnds = false

    /// How many rings the panel has to leave room for.
    ///
    /// Not `Provider.allCases.count` any more: one provider can be signed in
    /// to more than once, so the rail can be longer than there are providers.
    /// It lives here beside the scale for the same reason — the AppKit frame
    /// is worked out from it before SwiftUI lays anything out — and getting it
    /// wrong slices the end off the rail, which is exactly what happened the
    /// first time a seventh account existed.
    /// Replaced at launch by `AppSettings.restored()`; this is only what a
    /// preview or a test starts from, and it is long enough for the longest
    /// rail either of them draws.
    nonisolated(unsafe) private static var storedCapacity = 25

    static var scale: CGFloat { lock.withLock { stored } }
    static var spacing: CGFloat { lock.withLock { storedSpacing } }
    static var topRailShowsPercentages: Bool { lock.withLock { storedTopPercentages } }
    static var sideRailShowsPercentages: Bool { lock.withLock { storedSidePercentages } }
    static var labelAboveRing: Bool { lock.withLock { storedLabelAboveRing } }
    static var usesRoundEnds: Bool { lock.withLock { storedRoundEnds } }
    static var railCapacity: Int { lock.withLock { storedCapacity } }

    static func use(_ size: PanelSize) {
        lock.withLock { stored = size.scale }
    }

    static func use(_ spacing: RailSpacing) {
        lock.withLock { storedSpacing = spacing.scale }
    }

    static func showTopPercentages(_ shows: Bool) {
        lock.withLock { storedTopPercentages = shows }
    }

    static func showSidePercentages(_ shows: Bool) {
        lock.withLock { storedSidePercentages = shows }
    }

    static func putLabelAboveRing(_ above: Bool) {
        lock.withLock { storedLabelAboveRing = above }
    }

    /// `AppSettings.showsWindowClock`: the arc outside the ring pushes the
    /// figures further off (`DockLayout.ringToTextSpacing`).
    nonisolated(unsafe) private static var storedWindowClock = false

    static func showWindowClock(_ shows: Bool) {
        lock.withLock { storedWindowClock = shows }
    }

    static var showsWindowClock: Bool { lock.withLock { storedWindowClock } }

    static func putFreeAcrossFiguresBeside(_ beside: Bool) {
        lock.withLock { storedFreeAcrossBeside = beside }
    }

    static var freeAcrossFiguresBeside: Bool { lock.withLock { storedFreeAcrossBeside } }

    /// `AppSettings.usageBarStyle`: a segmented bar is taller
    /// (`DetailCardLayout.progressBarHeight`).
    nonisolated(unsafe) private static var storedBarStyle = UsageBarStyle.default

    static func use(_ style: UsageBarStyle) {
        lock.withLock { storedBarStyle = style }
    }

    static var usageBarStyle: UsageBarStyle { lock.withLock { storedBarStyle } }

    static func useRoundEnds(_ uses: Bool) {
        lock.withLock { storedRoundEnds = uses }
    }

    /// Whether the card carries a forecast line under every limit.
    ///
    /// It rides here with the rail's flags, and for the same reason: the
    /// panel's frame is worked out from `DetailCardLayout` before SwiftUI lays
    /// anything out, and a fourth line per limit that the budget did not know
    /// about is a card sliced flat against the window's edge. Measured on a
    /// top-docked panel with five limits: 84pt over.
    static func showForecast(_ shows: Bool) {
        lock.withLock { storedForecast = shows }
    }
    static var showsForecast: Bool { lock.withLock { storedForecast } }

    /// Whether any account's card is the detailed one. Here for the
    /// forecast's reason: the detailed card is taller, and the panel's frame
    /// is worked out from `DetailCardLayout` before SwiftUI lays anything out.
    /// One frame serves every ring, so one detailed account sizes it for all.
    nonisolated(unsafe) private static var storedDetailedCard = false

    static func showDetailedCard(_ shows: Bool) {
        lock.withLock { storedDetailedCard = shows }
    }
    static var showsDetailedCard: Bool { lock.withLock { storedDetailedCard } }


    static func makeRoom(for accounts: Int) {
        lock.withLock { storedCapacity = max(accounts, 1) }
    }
}
