// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation
import Observation
import Sparkle

/// Keeping Pulse up to date, through Sparkle.
///
/// **An EdDSA key is what makes this safe without an Apple Developer ID.**
/// Sparkle refuses any archive not signed by the key in `Info.plist`, whoever
/// served it, so the update path is verifiable although the app itself carries
/// only an ad-hoc signature.
///
/// **Nothing starts unless Pulse is running from a bundle.** Sparkle needs an
/// `Info.plist` with the feed URL and public key, its framework in
/// `Contents/Frameworks`, and a version to compare against; a `swift run`
/// build has none of them.
///
/// Sparkle owns the schedule and its windows. What is kept here is what the
/// rest of the app asks about: whether a check can happen, whether one is
/// running, and whether a newer version was found.
@MainActor
@Observable
final class AppUpdate {
    struct Release: Equatable, Sendable {
        let version: String
    }

    /// Set once Sparkle has found something newer, so the menu bar can say so.
    private(set) var newer: Release?
    private(set) var isChecking = false
    /// The last check couldn't reach the feed; otherwise "no update" and "no
    /// answer" look identical.
    private(set) var didFail = false

    /// This build's version, or nil when it isn't running from a bundle.
    var current: String? {
        Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String
    }

    var canCheck: Bool { controller != nil }

    // Sparkle's own settings. Stored by Sparkle, not by `AppSettings`, so they
    // can't drift from what the updater is actually doing: its update window
    // has a checkbox for the second one.

    /// Whether Pulse checks on a schedule at all.
    var checksAutomatically: Bool {
        get {
            access(keyPath: \.checksAutomatically)
            return controller?.updater.automaticallyChecksForUpdates ?? false
        }
        set {
            withMutation(keyPath: \.checksAutomatically) { controller?.updater.automaticallyChecksForUpdates = newValue }
        }
    }

    /// Whether a scheduled check that finds a version downloads and installs
    /// it by itself. Off until the user turns it on.
    var installsAutomatically: Bool {
        get {
            access(keyPath: \.installsAutomatically)
            return controller?.updater.automaticallyDownloadsUpdates ?? false
        }
        set {
            withMutation(keyPath: \.installsAutomatically) { controller?.updater.automaticallyDownloadsUpdates = newValue }
            if newValue {
                installWhenIdle()
                // One already found is not left until the next check.
                if ready == nil, newer != nil, isStarted, let updater = controller?.updater, !updater.sessionInProgress {
                    updater.checkForUpdatesInBackground()
                }
            } else {
                idleTimer?.invalidate()
                idleTimer = nil
            }
        }
    }

    /// How long between two scheduled checks.
    var checkInterval: CheckInterval {
        get {
            access(keyPath: \.checkInterval)
            return CheckInterval(closestTo: controller?.updater.updateCheckInterval ?? CheckInterval.default.seconds)
        }
        set {
            withMutation(keyPath: \.checkInterval) { controller?.updater.updateCheckInterval = newValue.seconds }
            // Sparkle keeps the check it had scheduled, which may be a week away.
            if isStarted, let updater = controller?.updater, !updater.sessionInProgress {
                updater.resetUpdateCycleAfterShortDelay()
            }
        }
    }

    /// The choices for `checkInterval`. Sparkle takes nothing under an hour.
    enum CheckInterval: Int, CaseIterable, Identifiable, Sendable {
        case hour = 1
        case twoHours = 2
        case sixHours = 6
        case twelveHours = 12
        case day = 24
        case threeDays = 72
        case week = 168

        /// `SUScheduledCheckInterval` in `Scripts/bundle.sh`.
        static let `default` = CheckInterval.twoHours

        var id: Int { rawValue }
        var seconds: TimeInterval { TimeInterval(rawValue) * 3600 }

        /// The nearest choice, for a figure set some other way.
        init(closestTo seconds: TimeInterval) {
            self = Self.allCases.min { abs($0.seconds - seconds) < abs($1.seconds - seconds) } ?? .default
        }

        var title: String {
            switch self {
            case .hour: .localized("1 hour")
            case .day: .localized("1 day")
            case .threeDays, .week: .localized("\("\(rawValue / 24)") days")
            default: .localized("\("\(rawValue)") hours")
            }
        }
    }

    /// The version downloaded, checked and waiting to be put in place, and
    /// what puts it there and opens Pulse again.
    private(set) var ready: Release?
    @ObservationIgnored private var install: (() -> Void)?
    @ObservationIgnored private var idleTimer: Timer?
    /// Something a restart would interrupt. Set by the app, which knows its
    /// windows.
    @ObservationIgnored var isBusy: () -> Bool = { false }

    /// Whether the waiting version is put in place without being asked for.
    /// Turned off since it was downloaded, it waits for the button or for Pulse
    /// to quit.
    var installsWhenIdle: Bool { ready != nil && installsAutomatically }

    /// Sparkle let go of the waiting version: what would have installed it now
    /// does nothing, so the button goes back to asking for the update.
    private func forgetDownload() {
        ready = nil
        install = nil
        idleTimer?.invalidate()
        idleTimer = nil
    }

    /// Sparkle would install on quit, which a menu bar app hardly ever does.
    /// So Pulse restarts itself, at a moment when nothing of it is in use.
    func downloaded(_ version: String, install: @escaping () -> Void) {
        ready = Release(version: version)
        newer = ready
        isChecking = false
        self.install = install
        installWhenIdle()
    }

    private func installWhenIdle() {
        guard install != nil, idleTimer == nil else { return }
        // In the default mode only, so an open menu holds it back too.
        let timer = Timer(timeInterval: 20, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self, self.installsAutomatically, !self.isBusy() else { return }
                self.install?()
            }
        }
        idleTimer = timer
        RunLoop.main.add(timer, forMode: .default)
    }

    private var controller: SPUStandardUpdaterController?
    private let relay = UpdaterRelay()

    init() {
        // The feed URL is the tell: present only in a bundle built by
        // Scripts/bundle.sh, which is also the only place the framework is.
        guard
            Bundle.main.bundleIdentifier != nil,
            Bundle.main.object(forInfoDictionaryKey: "SUFeedURL") != nil
        else { return }

        relay.owner = self
        controller = SPUStandardUpdaterController(
            startingUpdater: false,
            updaterDelegate: relay,
            userDriverDelegate: nil
        )
        // Started once GitHub has been tried, so a check due at launch reads
        // the host that answers rather than finding out by failing.
        Task { [weak self] in
            let reachable = await Self.githubReachable()
            guard let self else { return }
            self.route.probed(githubReachable: reachable)
            self.startIfNeeded()
        }
    }

    /// Where the feed is read from: GitHub, or **update.qunqin.org**, a
    /// Cloudflare Worker that passes it through (`Scripts/update-mirror`) for
    /// places that cannot reach GitHub. Which one is `FeedRoute`'s call.
    /// [Docs/update-mirror.md]
    enum FeedHost: Equatable, Sendable {
        case github
        case mirror

        var base: String {
            switch self {
            case .github: "https://raw.githubusercontent.com/qunqin24/Pulse/main/"
            case .mirror: "https://update.qunqin.org/"
            }
        }

        var other: FeedHost { self == .github ? .mirror : .github }
    }

    /// Which host the next check reads, and whether a failed check is tried
    /// again at once on the other. Pure, so the rules can be pinned.
    ///
    /// **GitHub whenever it answers.** A five-second request for the feed
    /// decides before the updater starts and after every check, so a Mac that
    /// moves between networks follows. **A failed check is retried at once on
    /// the other host**, once; if that fails too, nothing more is tried until
    /// the next check.
    struct FeedRoute: Equatable, Sendable {
        private(set) var host: FeedHost = .github
        private(set) var retried = false

        /// GitHub's feed answered within the timeout, or did not.
        mutating func probed(githubReachable: Bool) {
            host = githubReachable ? .github : .mirror
        }

        /// A check could not reach the feed or the archive. True when it
        /// should be tried again now, on the host this switched to.
        mutating func failed() -> Bool {
            host = host.other
            if retried {
                retried = false
                return false
            }
            retried = true
            return true
        }

        /// A check got an answer, update or not.
        mutating func answered() {
            retried = false
        }
    }

    private var route = FeedRoute()
    /// The feed to read next.
    var host: FeedHost { route.host }
    /// A failed check is to be tried again once Sparkle has ended its cycle.
    private var retryPending = false
    /// The check under way is `probe()`'s, so a retry stays quiet too.
    private var quietCheck = false
    /// Sparkle's updater has been started: after the launch probe, or sooner
    /// when somebody asks for a check before it is back.
    private var isStarted = false

    private func startIfNeeded() {
        guard !isStarted, let controller else { return }
        isStarted = true
        controller.startUpdater()
    }

    /// Whether GitHub's feed answers within five seconds.
    nonisolated static func githubReachable() async -> Bool {
        guard let url = URL(string: FeedHost.github.base + "appcast.xml") else { return false }
        var request = URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: 5)
        request.httpMethod = "HEAD"
        let configuration = URLSessionConfiguration.ephemeral
        configuration.timeoutIntervalForResource = 5
        let session = URLSession(configuration: configuration)
        defer { session.finishTasksAndInvalidate() }
        guard let (_, response) = try? await session.data(for: request) else { return false }
        return (response as? HTTPURLResponse)?.statusCode == 200
    }

    /// The feed for a host and the language Pulse is set to.
    ///
    /// The update window's notes come in one language: each appcast item
    /// carries one `<description xml:lang>` per language and Sparkle shows the
    /// one the **system's** languages pick, which Pulse's language setting
    /// cannot reach. So Pulse reads a per-language feed (`appcast-zh.xml`,
    /// `appcast-en.xml`, written by `Scripts/appcast.py`). The changelog is in
    /// Chinese and English; Japanese, Korean and Russian read the English.
    nonisolated static func feedURL(for language: AppLanguage, host: FeedHost) -> String {
        let file = switch language {
        case .system: "appcast.xml"
        case .chineseSimplified, .chineseTraditional: "appcast-zh.xml"
        case .english, .japanese, .korean, .russian: "appcast-en.xml"
        }
        return host.base + file
    }

    /// Asks now, and shows Sparkle's own window with whatever it finds. With a
    /// version already waiting, puts that one in place instead: Sparkle runs no
    /// other check until it is.
    func check() {
        if let install { return install() }
        guard let controller else { return }
        startIfNeeded()
        isChecking = true
        didFail = false
        quietCheck = false
        controller.updater.checkForUpdates()
    }

    /// Asks quietly for a screen about to state the result: no Sparkle window,
    /// just `newer` / `didFail` brought up to date (About calls this). Skipped
    /// while a check or update is under way; that one will report, and starting
    /// another would abort it.
    func probe() {
        startIfNeeded()
        guard
            let updater = controller?.updater,
            !isChecking,
            !updater.sessionInProgress,
            updater.canCheckForUpdates
        else { return }
        isChecking = true
        didFail = false
        quietCheck = true
        updater.checkForUpdateInformation()
    }

    /// Nothing to do: Sparkle runs its own schedule once started.
    func checkIfDue() {}

    fileprivate func finishCheck(found item: SUAppcastItem?) {
        isChecking = false
        didFail = false
        route.answered()
        newer = item.map { Release(version: $0.displayVersionString) }
    }

    fileprivate func failCheck(_ failed: Bool, unreachable: Bool) {
        // Tried again on the other host before the row says it failed. (A
        // check asked for with "Check now" has already shown Sparkle's own
        // error alert by here; the retry is a background check, which puts up
        // the update window if it finds one.)
        if unreachable, route.failed() {
            retryPending = true
            return
        }
        isChecking = false
        if failed { didFail = true }
    }

    /// The feed Sparkle asks for at the start of each check.
    fileprivate var feedURLForNextCheck: String {
        Self.feedURL(for: LocalizationSource.language, host: host)
    }

    /// Every cycle ends here, whichever of the calls above it made first, so a
    /// cycle that made none of them cannot leave the row saying "Checking…".
    ///
    /// **A version that waits keeps its cycle open** (`SPUAutomaticUpdateDriver`
    /// ends it only when it is not handed to the delegate), so an end while one
    /// waits means Sparkle gave it up.
    func endCycle() {
        forgetDownload()
        if retryPending {
            retryPending = false
            let quiet = quietCheck
            // Once Sparkle has wound this cycle down. **Not on the next turn**:
            // right after this callback Sparkle schedules the next check, which
            // marks a session in progress for a few main-queue hops, and a
            // retry asked for in between is refused. So wait for the session to
            // clear, up to a few seconds; one still going is a check Sparkle
            // started itself, which reads the switched host anyway.
            Task { @MainActor [weak self] in
                for _ in 0..<30 {
                    guard let self, let updater = self.controller?.updater else { return }
                    if !updater.sessionInProgress {
                        if quiet { updater.checkForUpdateInformation() } else { updater.checkForUpdatesInBackground() }
                        return
                    }
                    try? await Task.sleep(for: .milliseconds(100))
                }
                self?.route.answered()
                self?.isChecking = false
            }
            return
        }
        isChecking = false
        quietCheck = false
        // Asked again after every check, so the next one takes GitHub
        // whenever it answers.
        Task { [weak self] in
            let reachable = await Self.githubReachable()
            // Not under a check that has started meanwhile: it is reading the
            // host it was given, and a failure flips from that one.
            guard let self, self.controller?.updater.sessionInProgress != true, !self.isChecking else { return }
            self.route.probed(githubReachable: reachable)
        }
    }
}

/// Sparkle's delegate, kept apart from `AppUpdate` itself.
///
/// `SPUUpdaterDelegate` is an `@objc` protocol, so it must be an `NSObject`
/// with methods that cannot be main-actor-isolated; this stands between it and
/// the `@Observable` `AppUpdate` and hops onto the main actor.
private final class UpdaterRelay: NSObject, SPUUpdaterDelegate {
    /// Weak: the app owns the updater, not the other way round.
    weak var owner: AppUpdate?

    /// Read at every check, so a language changed in Settings, or a host
    /// switched after a failure, applies to the next one.
    nonisolated func feedURLString(for updater: SPUUpdater) -> String? {
        MainActor.assumeIsolated { owner?.feedURLForNextCheck }
    }

    nonisolated func updater(_ updater: SPUUpdater, didFindValidUpdate item: SUAppcastItem) {
        MainActor.assumeIsolated { owner?.finishCheck(found: item) }
    }

    /// Only for a version Pulse downloaded by itself (`installsAutomatically`).
    /// True takes over when it is installed.
    nonisolated func updater(
        _ updater: SPUUpdater,
        willInstallUpdateOnQuit item: SUAppcastItem,
        immediateInstallationBlock install: @escaping () -> Void
    ) -> Bool {
        let version = item.displayVersionString
        nonisolated(unsafe) let install = install
        return MainActor.assumeIsolated {
            guard let owner else { return false }
            owner.downloaded(version, install: install)
            return true
        }
    }

    nonisolated func updaterDidNotFindUpdate(_ updater: SPUUpdater) {
        MainActor.assumeIsolated { owner?.finishCheck(found: nil) }
    }

    nonisolated func updater(_ updater: SPUUpdater, didAbortWithError error: any Error) {
        // Sparkle aborts for benign reasons too (the user closing its window), and
        // reporting those as "couldn't reach the feed" would be a lie. Only a
        // failure to *reach or read* the feed counts.
        //
        // A feed or archive Sparkle could not fetch is a `SUDownloadError`
        // wrapping the URL error, never a bare `NSURLErrorDomain` and never
        // `SUAppcastError`, which nothing in Sparkle raises. A feed that came
        // back as something else (a captive portal's page) is
        // `SUAppcastParseError`. All are retried on the other host
        // (`FeedRoute`); the archive comes from the host the feed did, since the
        // mirror rewrites the feed's downloads to itself.
        let nsError = error as NSError
        let unreachable = nsError.domain == NSURLErrorDomain
            || (nsError.domain == SUSparkleErrorDomain && [
                SUError.downloadError.rawValue, SUError.appcastParseError.rawValue, SUError.appcastError.rawValue,
            ].contains(Int32(nsError.code)))
        MainActor.assumeIsolated { owner?.failCheck(unreachable, unreachable: unreachable) }
    }

    nonisolated func updater(
        _ updater: SPUUpdater,
        didFinishUpdateCycleFor updateCheck: SPUUpdateCheck,
        error: (any Error)?
    ) {
        MainActor.assumeIsolated { owner?.endCycle() }
    }
}
