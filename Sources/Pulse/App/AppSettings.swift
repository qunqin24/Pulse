// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation
import Observation
import SwiftUI

/// User-facing preferences, persisted in `UserDefaults`.
///
/// **Where things live.** Swift keeps stored properties in the class body, and
/// `@Observable` tracks only those, so this file is the one list of everything
/// that is stored: each setting's declaration and its documentation, grouped by
/// topic. What a change *does* — the key it is written under, the callback it
/// fires, the global it keeps in step — is in that topic's file:
///
/// | File | Topic |
/// |---|---|
/// | `AppSettings+Application` | menu bar item, Dock icon, shortcuts, language |
/// | `AppSettings+Panel` | the floating panel: visibility, size, rail metrics, glass |
/// | `AppSettings+Rings` | how a ring looks: tint, mark, clock, warning colour, pinned window |
/// | `AppSettings+Accounts` | which accounts exist, which are shown, in what order |
/// | `AppSettings+Providers` | per-provider choices: routes, sites, balance basis, proxy, cadence |
/// | `AppSettings+TokenSpend` | the Token spend pane |
/// | `AppSettings+Notifications` | alert rules |
/// | `AppSettings+Recap` | the monthly recap |
/// | `AppSettings+WindowStarter` | the window starter |
///
/// `onChange` describes what the usage loop needs to reconsider.
/// `onLayoutChange` re-places the panel without touching the loop.
@Observable
final class AppSettings {
    /// Where every setting is written. The app's own settings use
    /// `UserDefaults.standard`; a test passes a throwaway suite.
    @ObservationIgnored let defaults: UserDefaults

    enum UsageChange: Equatable {
        case schedule
        case selection
        case accounts(Set<AccountKey>)
        case all

        static func provider(_ provider: Provider) -> Self { .accounts([AccountKey(provider)]) }

        static func changedKeys<Value: Equatable>(_ old: [String: Value], _ new: [String: Value]) -> Self {
            let changed = Set(old.keys).union(new.keys).filter { old[$0] != new[$0] }
            return .accounts(Set(changed.compactMap(AccountKey.init(id:))))
        }
    }

    var onChange: ((UsageChange) -> Void)?
    @ObservationIgnored private var ownsCore = false

    func activateCore() {
        ownsCore = true
        if usesRustCore, !CoreStarts.begin(in: defaults) { usesRustCore = false }
        RustMode.enabled = usesRustCore
    }

    /// Pulse is quitting in good order, or has kept running a while after its
    /// first pass: this start was not one of those that end the app.
    func coreSettled() {
        if ownsCore { CoreStarts.clear(in: defaults) }
    }

    var usesRustCore: Bool {
        didSet {
            guard usesRustCore != oldValue else { return }
            defaults.set(usesRustCore, forKey: Key.usesRustCore)
            if ownsCore {
                RustMode.enabled = usesRustCore
                CoreStarts.clear(in: defaults)
                if usesRustCore { _ = CoreStarts.begin(in: defaults) }
            }
            onChange?(.all)
        }
    }
    /// Revocation must reach queued launches synchronously, even across a
    /// disable/re-enable pair coalesced by SwiftUI observation.
    @ObservationIgnored var onPrimerDisarm: ((Provider) -> Void)?
    /// Called after a change to how the panel is drawn or placed — its size,
    /// its rail's metrics, its glass. Re-places the panel; does **not**
    /// refresh anything. See the table above.
    var onLayoutChange: (() -> Void)?
    /// Called only when the menu bar status item should be inserted or removed.
    /// Kept separate from `onChange` so a presentation preference cannot start
    /// a provider refresh.
    var onMenuBarIconChange: (() -> Void)?
    /// Called when the Dock icon the settings window brings should appear or go.
    var onDockIconChange: (() -> Void)?
    /// Called when the recap notification is switched, so a month already
    /// announceable is announced now.
    var onRecapAlertChange: (() -> Void)?

    /// Whether Pulse removes its menu bar icon. Off by default so existing
    /// installs keep the current entry point. Goes through its own callback,
    /// independently of the usage loop.
    var hidesMenuBarIcon: Bool {
        didSet { hidesMenuBarIconChanged(from: oldValue) }
    }

    /// Whether Pulse shows a Dock icon while the settings window is open.
    ///
    /// On by default: an `.accessory` app has no Dock icon and no ⌘-Tab entry,
    /// so a settings window that something else has covered cannot be found
    /// again. Goes through its own callback.
    var showsDockIconInSettings: Bool {
        didSet { showsDockIconInSettingsChanged(from: oldValue) }
    }

    /// Whether the menu bar item also shows the tightest limit: the mark of
    /// the account whose ring is fullest, and its percentage.
    ///
    /// The menu bar is never out of sight: the panel steps aside for
    /// full-screen apps, and some people hide it. Off by default. Goes through
    /// the menu bar's own callback.
    var showsUsageInMenuBar = false {
        didSet { showsUsageInMenuBarChanged(from: oldValue) }
    }

    /// Whether the menu bar item's menu opens on the usage dashboard — an
    /// overview of every account, and a tab per account.
    ///
    /// Off by default. Read when the menu opens, so it needs no callback.
    var showsMenuDashboard = false {
        didSet { showsMenuDashboardChanged(from: oldValue) }
    }

    /// The account the menu bar speaks for, by id. Nil — the default — is
    /// whichever ring is fullest. An account taken off the rail falls back to
    /// that too (`MenuBarReading.choose`) rather than leaving the bar blank.
    var menuBarAccount: String? {
        didSet { menuBarAccountChanged(from: oldValue) }
    }

    /// How the menu bar draws the account: its figure, a small ring, or its
    /// five-hour and weekly limits side by side. See `MenuBarStyle`.
    var menuBarStyle: MenuBarStyle = .figure {
        didSet { menuBarStyleChanged(from: oldValue) }
    }

    /// The key combination that opens settings from anywhere, or nil.
    ///
    /// Whoever sets one tells `GlobalShortcutMonitor` directly.
    var openSettingsShortcut: GlobalShortcut? {
        didSet { openSettingsShortcutChanged(from: oldValue) }
    }

    /// The key combination that draws the floating panel or takes it away, or
    /// nil. Same rule about `onChange` as the one above.
    var togglePanelShortcut: GlobalShortcut? {
        didSet { togglePanelShortcutChanged(from: oldValue) }
    }

    /// Interface language. Applied to `LocalizationSource` as soon as it
    /// changes so the UI re-reads its strings without a relaunch.
    var language: AppLanguage {
        didSet { languageChanged(from: oldValue) }
    }

    /// The currency estimates are shown in. Dollars by default, which is what
    /// the price lists are in; any other is converted at `exchangeRates` or a
    /// rate typed into `manualExchangeRates`. What a service reports itself
    /// is never converted — see `DisplayCurrency`.
    var displayCurrency: DisplayCurrency = .default {
        didSet { displayCurrencyChanged(from: oldValue) }
    }

    /// A rate the reader typed, units of the currency to one US dollar, keyed
    /// by ISO code. Wins over the fetched rate; a missing entry means "use the
    /// fetched one".
    var manualExchangeRates: [String: Double] = [:] {
        didSet { manualExchangeRatesChanged(from: oldValue) }
    }

    /// The last rates fetched (`ExchangeRateKeeper`), kept on disk rather
    /// than here in `UserDefaults`. Nil until a currency other than the dollar
    /// has been chosen once.
    var exchangeRates: ExchangeRates.Stored? {
        didSet { exchangeRatesChanged(from: oldValue) }
    }

    /// Whether the floating panel is on screen.
    var isPanelVisible: Bool {
        didSet { isPanelVisibleChanged(from: oldValue) }
    }

    /// Whether the floating panel stays out of other apps' full-screen Spaces.
    ///
    /// On by default: sitting over a presentation, video or game is noise. Uses
    /// the panel's public AppKit collection behavior, so it needs no
    /// Accessibility permission and cannot confuse a maximized window with a
    /// real full-screen Space.
    var hidesInFullScreen: Bool {
        didSet { hidesInFullScreenChanged(from: oldValue) }
    }

    /// Whether the floating panel is left out of screenshots and screen
    /// recordings (`NSWindow.sharingType = .none`).
    ///
    /// **Off by default, because it hides Pulse from its own pictures too.**
    /// The window is sized for the tallest card and mostly transparent, so a
    /// screenshot tool's automatic window selection picks a frame far larger
    /// than the rail. On, the window is out of capture altogether.
    var hidesFromScreenCapture: Bool {
        didSet { hidesFromScreenCaptureChanged(from: oldValue) }
    }

    /// Whether the panel moves itself onto whichever display the pointer is on.
    ///
    /// Off by default: with two displays it overrides a position the user chose
    /// by dragging. There is still exactly **one** panel, carried across, not
    /// copied to every screen.
    ///
    /// "Active" means the display holding the pointer; following the focused
    /// window's display would chase other apps around.
    var followsActiveDisplay: Bool {
        didSet { followsActiveDisplayChanged(from: oldValue) }
    }

    /// Whether dragging the panel near a screen edge docks it there, turning
    /// it to run along that edge.
    ///
    /// On by default. Off, a drag only moves the panel: it stays free and
    /// keeps the direction it had, so a rail lying across can be put in a
    /// corner (issue #85). Choosing a position in Settings still docks it.
    var snapsToEdges: Bool {
        didSet { snapsToEdgesChanged(from: oldValue) }
    }

    /// Experimental: the rail is pulled off an edge like a drop and drawn
    /// onto one, and follows the pointer on a spring (`DropletTether`). Off
    /// by default; off, a drag places the rail under the pointer as before.
    var liquidDocking: Bool {
        didSet { liquidDockingChanged(from: oldValue) }
    }

    /// The figures about this Mac at the end of the rail (Settings → Utilities).
    var systemTools: Set<SystemTool> = [] {
        didSet { systemToolsChanged(from: oldValue) }
    }

    /// How often they are read.
    var systemToolInterval = SystemToolInterval.default {
        didSet {
            if systemToolInterval != oldValue { defaults.set(systemToolInterval.rawValue, forKey: Key.systemToolInterval) }
        }
    }

    /// Sample every second while pointing at a utility card, keeping the slower
    /// interval at rest.
    var systemToolFastOnHover = false {
        didSet {
            if systemToolFastOnHover != oldValue { defaults.set(systemToolFastOnHover, forKey: Key.systemToolFastOnHover) }
        }
    }

    /// Average the last three GPU readings to steady single-instant drops.
    var systemToolSmoothGPU = false {
        didSet {
            if systemToolSmoothGPU != oldValue { defaults.set(systemToolSmoothGPU, forKey: Key.systemToolSmoothGPU) }
        }
    }

    /// Which formula the Memory ring and card use for "In use".
    var memoryFormula = MemoryFormula.default {
        didSet {
            if memoryFormula != oldValue { defaults.set(memoryFormula.rawValue, forKey: Key.memoryFormula) }
        }
    }

    /// Optional extra details shown inside utility hover cards (off by default).
    var systemToolDetails: Set<SystemToolDetail> = [] {
        didSet {
            if systemToolDetails != oldValue {
                defaults.set(systemToolDetails.map(\.rawValue).sorted(), forKey: Key.systemToolDetails)
            }
        }
    }

    /// How big the floating panel is drawn.
    var panelSize: PanelSize {
        didSet { panelSizeChanged(from: oldValue) }
    }

    /// Whether the rail keeps its percent labels while it lies along the top
    /// of the screen.
    ///
    /// Off by default. Along the top the label is a second line of type under
    /// the menu bar, which turns a compact pill into a banner; against a side it
    /// costs nothing. The number is a hover away on the card either way.
    var topRailShowsPercentages: Bool {
        didSet { topRailShowsPercentagesChanged(from: oldValue) }
    }

    /// How much air there is between the rings.
    var railSpacing: RailSpacing {
        didSet { railSpacingChanged(from: oldValue) }
    }

    /// Whether the rail keeps its percent labels down a side of the screen.
    ///
    /// On by default, the opposite of the top rail's: against a side the label
    /// costs only the rail's length; across the top it is a second line of type
    /// under the menu bar.
    var sideRailShowsPercentages: Bool {
        didSet { sideRailShowsPercentagesChanged(from: oldValue) }
    }

    /// Whether the percent label sits above its ring rather than below it.
    ///
    /// Below by default: the ring reads first, the figure confirms it. Above
    /// suits anyone who reads the number first.
    ///
    /// This moves where a ring's centre sits inside its item, so like the
    /// other rail metrics it is set on `PanelMetrics` before the change is
    /// announced: whoever reacts is about to measure the panel, and hit testing
    /// has to agree with the drawing.
    var labelAboveRing: Bool {
        didSet { labelAboveRingChanged(from: oldValue) }
    }

    /// Whether a rail lying free across puts each figure beside its ring
    /// rather than under it.
    ///
    /// Off by default: under, with the rings closer together than down a side,
    /// is the free rail's own proportion. Beside makes the rail the upright
    /// one's thickness and much longer. Docked to the top the figures stay under
    /// their rings either way. Set on `PanelMetrics` before the change is
    /// announced, like `labelAboveRing`.
    var freeAcrossFiguresBeside: Bool {
        didSet { freeAcrossFiguresBesideChanged(from: oldValue) }
    }

    /// Whether the rail's ends are half circles taken from the ring, rather
    /// than softened corners of their own.
    ///
    /// Off by default, the rail as it has always been drawn: 26pt superellipse
    /// corners and a flatter 24 x 38 flare into the screen edge. On, one circle
    /// sets every curve on the panel: each end is a half circle of half the
    /// rail, the flare is that circle turned inside out so the two meet as one
    /// S-curve. (The card's tail is the same either way since 2026-12-03.)
    ///
    /// One switch rather than three: split up, a round end could sit on the old
    /// end padding, putting the first ring hard against the curve.
    ///
    /// Set on `PanelMetrics` before the change is announced: the two styles sit
    /// the end ring differently, so the rail is 16pt longer with round ends.
    var usesRoundEnds: Bool {
        didSet { usesRoundEndsChanged(from: oldValue) }
    }

    /// Whether each ring also shows how far through its window the clock is.
    ///
    /// Off by default. A useful second reading (80% spent a fifth of the way in
    /// means running out) but a second thing to read on a 36pt mark, and the
    /// rail's case is that one glance is enough.
    ///
    /// The arc is drawn in the rail's existing margin, but **it moves the
    /// figures**: it sits 5pt outside the ring's edge, so a figure at the usual
    /// distance sat on it (issue #73). With the arc on, figures stand that much
    /// further off and the rail is longer, so it goes to `PanelMetrics` before
    /// the change is announced, like `labelAboveRing`.
    var showsWindowClock: Bool {
        didSet { showsWindowClockChanged(from: oldValue) }
    }

    /// Say on the card whether each limit will last its window.
    ///
    /// Off by default, like the window clock: it is the one line on the card the
    /// provider did not report, and a projection under a reported figure invites
    /// being read as one.
    ///
    /// **A `PanelMetrics` entry, unlike the other two card settings**: it adds a
    /// fourth line under every limit, and the frame is worked out from
    /// `DetailCardLayout` before SwiftUI lays anything out. Set before the
    /// change is announced.
    var showsForecast: Bool {
        didSet { showsForecastChanged(from: oldValue) }
    }

    /// How limit bars are drawn on the card and in the menu (`UsageBarStyle`).
    /// A `PanelMetrics` entry for the forecast's reason: a segmented bar is
    /// taller, and the card's frame is worked out before SwiftUI lays it out.
    var usageBarStyle: UsageBarStyle {
        didSet { usageBarStyleChanged(from: oldValue) }
    }

    /// The accounts whose card is the detailed one, by account id: the plan,
    /// how far through each window the clock is and, with Token spend on,
    /// what this Mac has put through the account lately.
    ///
    /// **Per account, not one switch for the panel**: the detailed card is worth
    /// its height only for the one or two accounts somebody watches closely.
    ///
    /// A `PanelMetrics` entry like the forecast, for the same reason: the card
    /// is taller and the frame is worked out before SwiftUI lays anything out.
    /// Set before the change is announced.
    var detailedCards: Set<String> = [] {
        didSet { detailedCardsChanged(from: oldValue) }
    }

    /// What each account's card shows, by account id, as `CardPart` raw
    /// values. An account absent here shows what the older switches say
    /// (`legacyCardParts`); one somebody changed keeps its own list.
    var cardParts: [String: [String]] = [:] {
        didSet { cardPartsChanged(from: oldValue) }
    }

    /// Which limit window an account's usage curve shows in Settings and on the
    /// floating card, by account id (`UsageWindow.id`); absent follows the
    /// ring's headline window.
    var quotaCurveWindows: [String: String] = [:] {
        didSet { quotaCurveWindowsChanged(from: oldValue) }
    }

    /// Which time span an account's usage curve shows in Settings and on the
    /// floating card, by account id (`QuotaCurveSpan` raw value); absent is
    /// `.currentWindow`.
    var quotaCurveSpans: [String: String] = [:] {
        didSet { quotaCurveSpansChanged(from: oldValue) }
    }

    /// The accounts whose ring draws an Open Bot Avatar figure in place of the
    /// provider's mark, by account id. Off for every account until chosen.
    ///
    /// Not a `PanelMetrics` entry: the robot takes the mark's place at the
    /// mark's size, so nothing is measured differently.
    var robotAccounts: Set<String> = [] {
        didSet { robotAccountsChanged(from: oldValue) }
    }

    /// The robot's own colour per account, as hex; absent is Automatic.
    var robotColours: [String: String] = [:] {
        didSet { robotColoursChanged(from: oldValue) }
    }

    /// The robot's figure per account, an Open Bot Avatar id
    /// (`RobotFigures`); absent is Automatic.
    var robotFigures: [String: String] = [:] {
        didSet { robotFiguresChanged(from: oldValue) }
    }

    /// The robot's material per account (`RobotMaterial`'s raw value);
    /// absent is Flat.
    var robotMaterials: [String: String] = [:] {
        didSet { robotMaterialsChanged(from: oldValue) }
    }

    /// Liquid Glass instead of flat black for the panel's surfaces.
    ///
    /// Off by default because a solid surface is legible over anything, and
    /// glass takes on whatever is behind it — see `PanelSurface`.
    ///
    /// **The drag fault this once warned about was probably never the
    /// material's.** With glass on, the panel could be dragged by its rings only;
    /// that was read as macOS 26's material swallowing input
    /// (developer.apple.com/forums/thread/816366). The same symptom then showed
    /// on the plain black panel: the surface had been taken out of hit testing,
    /// so nothing claimed the gaps between the rings. Both are fixed by claiming
    /// it again and taking the drag in `FloatingPanel.sendEvent`, which runs
    /// before any view sees the event.
    ///
    /// `hitTest` and synthesised `NSEvent`s reported the handle as reachable
    /// throughout; neither can answer whether a real click arrives.
    var usesGlass: Bool {
        didSet { usesGlassChanged(from: oldValue) }
    }

    /// A light solid surface with dark content, instead of black (#74).
    ///
    /// Only the solid surface: glass is pinned dark for the reason `PanelGlass`
    /// gives, so this is ignored while `usesGlass` is on and kept, not cleared.
    /// Also applies at a physical notch. `FloatingUsagePanelContent.panelScheme`
    /// is where the two settings meet.
    var usesLightPanel: Bool {
        didSet { usesLightPanelChanged(from: oldValue) }
    }

    /// How clear the glass is, 0 to 1: how little of `PanelGlass`'s dimming
    /// sits under the panel's white content. A white page behind wants more, a
    /// dark editor none.
    ///
    /// The slider can write dozens of times a second without involving the usage loop.
    ///
    /// **Observer body kept here, not in `AppSettings+Panel`.** Assigning
    /// the clamped value inside its own `didSet` does not run the observer
    /// again; from a method it would, and would write the value out twice.
    var glassTransparency: Double {
        didSet {
            let clamped = min(max(glassTransparency, 0), 1)
            guard clamped == glassTransparency else { glassTransparency = clamped; return }
            guard glassTransparency != oldValue else { return }
            defaults.set(glassTransparency, forKey: Key.glassTransparency)
        }
    }

    /// Whether the rail hides down to a sliver when the pointer is elsewhere.
    ///
    /// On by default. The sliver still changes colour when a limit is nearly
    /// gone, so hiding never hides bad news.
    var autoCollapse: Bool {
        didSet { autoCollapseChanged(from: oldValue) }
    }

    /// Accounts whose limits are drawn as one ring per model group, as ids.
    ///
    /// Off by default. Only a provider that reports more than one group can be
    /// split (`Provider.splitsByModelGroup`), today Antigravity alone: a Gemini
    /// allowance and a separate one for Claude and GPT, of which a single ring
    /// can show only the worse.
    var splitAccounts: Set<String> {
        didSet { splitAccountsChanged(from: oldValue) }
    }

    /// Which model groups get a ring on a split account, by account id, in
    /// no particular order. A missing entry is every group. Stored as a
    /// choice rather than read off a reading, so the rail's budget moves only
    /// when a setting does (#106).
    var shownModelGroups: [String: [String]] {
        didSet { shownModelGroupsChanged(from: oldValue) }
    }

    /// Whether this is the settings the running app is drawn from, and so the
    /// one allowed to move `PanelMetrics` — and `Money`, by the same rule.
    ///
    /// **Global state, owned by one instance.** The rail's budget is a static
    /// the AppKit frame reads; any other `AppSettings` (preview, test) switching
    /// an account on would resize a panel it has nothing to do with, and under
    /// parallel tests one suite's toggle shrank the window another was
    /// measuring. Set by `restored()` once the metrics match what is stored.
    @ObservationIgnored var drivesPanelMetrics = false

    /// Which window each provider's ring shows, keyed by provider. A missing
    /// entry means "whichever is closest to its limit".
    var pinnedWindows: [String: String] {
        didSet { pinnedWindowsChanged(from: oldValue) }
    }

    /// A colour chosen for an account's ring, keyed by account. A missing
    /// entry means the ring is coloured by how much of its limit is gone,
    /// which is the default and the one that means something.
    var ringTints: [String: String] {
        didSet { ringTintsChanged(from: oldValue) }
    }

    /// Whether the outer clock arc fills with elapsed time or empties with the
    /// time remaining. Elapsed is the persisted fallback so existing installs
    /// keep the display they chose before this direction setting existed.
    var windowClockDirection: WindowClockDirection {
        didSet { windowClockDirectionChanged(from: oldValue) }
    }

    /// Show what is **left** rather than what is gone.
    ///
    /// Spent is the default: it is what the providers report and what every
    /// limit is expressed in.
    ///
    /// **The ring turns over with the figure, and its colour does not.** A
    /// number reading 88% beside an arc at 12% would disagree with itself, but
    /// colour means how close the limit is, so a nearly empty ring is still red.
    ///
    /// No layout change: "100%" is the widest either way round.
    var showsRemaining: Bool {
        didSet { showsRemainingChanged(from: oldValue) }
    }

    /// How full a limit has to be before the panel draws it red.
    ///
    /// A setting because "getting tight" depends on how somebody works: a
    /// weekly window three-quarters gone on a Monday and on a Friday are the
    /// same number and not the same news. It moves the **caution** step's upper
    /// edge only (green below 50%, yellow up to here, red above); spent stays
    /// what the provider reports.
    ///
    /// No `onChange?()`: the frame does not depend on it.
    var warningThreshold: WarningThreshold {
        didSet { warningThresholdChanged(from: oldValue) }
    }

    /// Whether the collapsed sliver takes on `warningThreshold`'s colour when
    /// a limit is close.
    ///
    /// On by default. A rail whose accounts all cross the threshold at once
    /// turns the sliver into a permanent coloured line; off locks it to its
    /// normal colour. The rings are unaffected: this only touches the sliver
    /// `FloatingUsagePanelView.alertTint` feeds `UsageDockView`.
    ///
    /// No `onChange?()`, as for `warningThreshold`.
    var dockShowsAlertColor: Bool {
        didSet { dockShowsAlertColorChanged(from: oldValue) }
    }

    /// A second, smaller ring inside the first, for the next-fullest limit.
    ///
    /// Off by default: the ring is read without stopping, two arcs are twice as
    /// much to take in, and the card already lists every limit.
    ///
    /// **Not a `PanelMetrics` entry**, unlike the other ring settings: what
    /// moves inside the ring is decided from the reading (a second limit to
    /// draw), so a copy of this flag in the metrics was written and never read.
    var showsSecondRing: Bool {
        didSet { showsSecondRingChanged(from: oldValue) }
    }

    /// Whether a ring turns while its CLI is working or Pulse is fetching it a
    /// fresh reading.
    ///
    /// On by default; it is how those two facts are shown, see
    /// `UsageRingView.isBusy`/`isRefreshing`. Off draws the ring as it would sit
    /// between events, with no travelling mark or refresh sweep; the facts
    /// themselves are unaffected.
    var animatesRingActivity: Bool {
        didSet { animatesRingActivityChanged(from: oldValue) }
    }

    /// Which accounts appear in the rail. Empty only until the initial choice
    /// is made; once monitoring starts, the last ring cannot be switched off.
    ///
    /// Ids rather than providers, stored under the same key with the same
    /// values as when it was providers: a first account's id *is* its
    /// provider's raw value.
    ///
    /// **Observer body kept here, not in `AppSettings+Accounts`**, for the
    /// reason `glassTransparency` gives.
    var enabledAccounts: Set<String> {
        didSet {
            guard enabledAccounts != oldValue else { return }
            if enabledAccounts.isEmpty {
                enabledAccounts = oldValue
                return
            }
            // The rail is sized from what is shown, so the budget moves
            // before the change is announced — see `railSlotCount`.
            resizeRail()
            defaults.set(Array(enabledAccounts), forKey: ProviderSelection.enabledKey)
            for provider in WindowPrimer.providers where oldValue.contains(provider.rawValue)
                && !enabledAccounts.contains(provider.rawValue) {
                onPrimerDisarm?(provider)
            }
            onChange?(.selection)
        }
    }

    /// Accounts Pulse knows about beyond each provider's first, which exist
    /// only because Pulse was signed in to them.
    var extraAccounts: [ExtraAccount] {
        didSet { extraAccountsChanged(from: oldValue) }
    }

    /// The order the rail draws them in, as account ids.
    ///
    /// Resolved through `orderedAccounts` rather than trusted as-is: an account
    /// added later is missing from lists stored before it existed, and a removed
    /// one is still named in lists stored while it did. Values are unchanged
    /// from when this was a list of providers.
    var providerOrder: [String] {
        didSet { providerOrderChanged(from: oldValue) }
    }

    /// The extensions the last scan of the extensions folder found usable, and
    /// the folders it turned away. Nothing here is fetched until its account
    /// is switched on, which is `enabledAccounts`' job as for any provider.
    ///
    /// **Scanned at launch and when asked, not watched**: a program being copied
    /// in is a half-written folder for a moment, and a watcher would list it
    /// broken and then fixed.
    ///
    /// Written only by `AppSettings+Accounts` (`apply(_:)`, `restoreAccounts`).
    var extensions: [PulseExtension] = [] {
        didSet { extensionsChanged(from: oldValue) }
    }
    /// Each extension's own icon, decoded from `extensions` when they change.
    let extensionIcons = ExtensionIcons()
    /// Written only by `AppSettings+Accounts`, like `extensions`.
    var extensionProblems: [ExtensionCatalog.Problem] = []

    /// Discovery is metadata only. Neither list enables anything on its own.
    var detectedProviders: Set<Provider> = []
    var suggestedProviders: Set<Provider> = []

    /// What `orderedAccounts` worked out, kept until one of the three things it
    /// depends on changes. Not observed: reading `orderedAccounts` reads those
    /// three, which is what tells an observer.
    @ObservationIgnored var orderedCache: [AccountKey]?

    /// Where DeepSeek's ring gets its denominator.
    ///
    /// DeepSeek reports a prepaid balance and no allowance, so there is no
    /// percentage until something supplies a denominator. Three modes, and the
    /// card always names which is in force (`BalanceBasis`). A scalar because
    /// DeepSeek has no second account.
    var deepSeekBasis: BalanceBasis {
        didSet { deepSeekBasisChanged(from: oldValue) }
    }

    /// What the reader calls a full tank, for `BalanceBasis.budget`. Nil until
    /// they say, which leaves that mode showing the balance and no fraction.
    var deepSeekBudget: Double? {
        didSet { deepSeekBudgetChanged(from: oldValue) }
    }

    /// Which currency the ring follows when the account holds more than one.
    /// Nil takes the first the reply lists with money in it.
    var deepSeekCurrency: String? {
        didSet { deepSeekCurrencyChanged(from: oldValue) }
    }

    /// Which Qoder site the saved session belongs to.
    ///
    /// `qoder.com` and `qoder.com.cn` are two sign-ins on two hosts; a session
    /// for one is refused by, and must never be sent to, the other. The site
    /// decides where cookies are read from and where the request goes, and
    /// changing it discards the saved session (Settings does that). A scalar
    /// because Qoder has no second account.
    var qoderSite: QoderSite {
        didSet { qoderSiteChanged(from: oldValue) }
    }

    /// Whether Qoder's credits are drawn part by part as well as in total.
    ///
    /// `total_quota` adds up the plan's credits, a bought resource pack and the
    /// credits tied to one model family, each spent and lapsing on its own: a
    /// total at 57% can hold a pack at 95%. Off by default; on, each part with an
    /// allowance gets its own row after the total, and the ring's automatic
    /// choice follows the fullest. Changes what the service returns, so it goes
    /// through `onChange`.
    ///
    /// **Restored through `init`, never by assignment** (#89): turning it on
    /// unpins a ring pinned to the total, and an assignment at launch, from the
    /// `false` default to the stored `true`, read as a person turning it on and
    /// dropped that pin on every launch.
    var qoderShowsParts = false {
        didSet { qoderShowsPartsChanged(from: oldValue) }
    }

    /// Whether Qoder's rows on the detailed card say how many credits as well
    /// as what share (issue #88): "5,843 / 6,000". Off by default. Display only;
    /// restored through `init` like the rest.
    var qoderShowsAmounts = false {
        didSet { qoderShowsAmountsChanged(from: oldValue) }
    }

    /// Whether Copilot's rows on the detailed card show the reported amount
    /// beside the share (#118): "176 / 300". Off by default, as Qoder's is: for
    /// some token-billed seats the unit is undocumented. Display only.
    var copilotShowsAmounts = false {
        didSet { copilotShowsAmountsChanged(from: oldValue) }
    }

    /// Which StepFun site the saved session belongs to: `platform.stepfun.com`
    /// or `platform.stepfun.ai`, two sign-ins on two hosts. Same rules as
    /// `qoderSite`.
    var stepFunSite: StepFunSite {
        didSet { stepFunSiteChanged(from: oldValue) }
    }

    /// Which site each profiled provider with `ProviderProfile.sites` is on,
    /// keyed by provider, by the site's `id`. Same rules as `qoderSite`. A
    /// missing or unknown entry is the profile's first site.
    var profileSites: [String: String] {
        didSet { profileSitesChanged(from: oldValue) }
    }

    /// Which MiniMax site the key is from: `minimax.io` or `minimaxi.com`,
    /// one company's two storefronts and two accounts. It decides where the
    /// request goes and which key is used — each site keeps its own
    /// (`keySlot(for:)`), so changing it loses neither.
    var minimaxSite: MiniMaxSite {
        didSet { minimaxSiteChanged(from: oldValue) }
    }

    /// Where Pulse sends a self-hosted gateway's request, per account.
    ///
    /// sub2api and New API are somebody's own deployments, so there is no
    /// address to ship. Stored as typed and checked on the way out
    /// (`GatewayAddress`), so a half-typed address never becomes a request.
    ///
    /// **Keyed by account id, like `sources` and `sessionBrowsers`**, not a
    /// scalar per provider: with a second gateway, "the address" became
    /// "*whose* address", and a shape that holds one could give a provider the
    /// other's host.
    var serverAddresses: [String: String] {
        didSet { serverAddressesChanged(from: oldValue) }
    }

    /// Whether Codex's card shows how many limit reset credits are left.
    ///
    /// **Off by default**, because it is not free: the count is only in Codex's
    /// app server, so every Codex refresh would start or ask that process.
    ///
    /// Settings asks the store for just the count.
    var showsCodexResetCredits = false {
        didSet { showsCodexResetCreditsChanged(from: oldValue) }
    }

    /// Where each API account's ring gets its denominator, keyed by account.
    /// DeepSeek's own lives in `deepSeekBasis`, from before there were others;
    /// `balanceBasis(for:)` reads either. A missing entry is the default.
    var balanceBases: [String: String] = [:] {
        didSet { balanceBasesChanged(from: oldValue) }
    }

    /// What the reader calls a full tank for each API account, for
    /// `BalanceBasis.budget`. DeepSeek's lives in `deepSeekBudget`.
    var balanceBudgets: [String: Double] = [:] {
        didSet { balanceBudgetsChanged(from: oldValue) }
    }

    /// Which browser an account's session cookie is read from, keyed by
    /// account. A missing entry means "whichever, starting with the default
    /// one"; naming one means a failure is *reported* rather than quietly
    /// answered from somewhere the user never signed in.
    var sessionBrowsers: [String: String] {
        didSet { sessionBrowsersChanged(from: oldValue) }
    }

    /// What the user calls a provider's first account, keyed by account id
    /// (#125). An added account keeps its name in `extraAccounts`; an
    /// extension is named by its manifest. Absent means the provider's name.
    var accountNames: [String: String] {
        didSet { accountNamesChanged(from: oldValue) }
    }

    /// Which route each provider's figures are read by, keyed by provider. A
    /// missing entry means `.automatic`.
    var sources: [String: String] {
        didSet { sourcesChanged(from: oldValue) }
    }

    /// How often the figures are re-read.
    var refreshInterval: RefreshInterval {
        didSet { refreshIntervalChanged(from: oldValue) }
    }

    /// How Pulse's own requests and supported helper processes reach the
    /// network. System is the default so an upgrade changes nothing.
    var networkProxy: NetworkProxySettings {
        didSet { networkProxyChanged(from: oldValue) }
    }

    /// How far back the Token spend pane counts.
    ///
    /// The last **week** until the reader picks another span; the pick is kept.
    /// No `onChange?()`: the frame does not depend on it.
    var spendSpan: SpendSpan {
        didSet { spendSpanChanged(from: oldValue) }
    }

    /// The first and last day the span `custom` counts, both included. The
    /// last seven days until the reader picks their own, and their pick is
    /// kept like the span's, so switching back to "Custom range" finds it.
    var spendCustomDays: ClosedRange<Date> {
        didSet { spendCustomDaysChanged(from: oldValue) }
    }

    /// Which view of the Token spend pane's year-long "Token activity" chart is
    /// open: the daily grid until the reader picks another, and their pick is
    /// kept like the span's. No `onChange?()` for the same reason.
    var spendActivityView: ActivityView {
        didSet { spendActivityViewChanged(from: oldValue) }
    }

    /// Local records are read only after this pane is explicitly enabled.
    /// No onChange: that hook refreshes the quota providers.
    var readsTokenSpend: Bool {
        didSet { readsTokenSpendChanged(from: oldValue) }
    }

    /// Warn when a prepaid balance falls below this much, per account.
    ///
    /// Empty is off. Stored per account because providers that report a balance
    /// do not price in the same currency: ¥20 and $20 are not the same line.
    var lowBalanceAlerts: [String: Double] {
        didSet { lowBalanceAlertsChanged(from: oldValue) }
    }

    /// How full a limit gets before Pulse posts a notification about it.
    ///
    /// Whatever step is chosen, a limit the provider reports as **spent** is
    /// always the second one: wanting the warning but not the news that it
    /// happened is not a combination anybody has.
    var alertThreshold: AlertThreshold {
        didSet { alertThresholdChanged(from: oldValue) }
    }

    /// Say when a limit that was warned about has come back.
    ///
    /// Depends on `alertThreshold` (the pane greys it out): a reset is only
    /// announced for a window Pulse had already mentioned on the way up. See
    /// `AlertMemory`.
    var alertsOnReset: Bool {
        didSet { alertsOnResetChanged(from: oldValue) }
    }

    /// Say when several passes in a row have failed to read an account.
    ///
    /// The one alert about Pulse rather than usage. A failed fetch falls back to
    /// the last good reading, which hides the fault: the panel keeps showing
    /// plausible figures with only a "last read" time to give it away.
    var alertsOnFailure: Bool {
        didSet { alertsOnFailureChanged(from: oldValue) }
    }

    /// Say when a provider's own status page reports an outage: for whichever
    /// is switched on, and only about what it runs on
    /// (`StatusPage.notifiesAbout`). Rules: `OutageMemory`.
    var alertsOnOutage = false {
        didSet { alertsOnOutageChanged(from: oldValue) }
    }

    /// Say, in the first days of a month, that last month's recap is ready —
    /// only when that month had records Pulse has read (`RecapNoticeRule`).
    /// Off by default. Goes through its own callback, which checks at once:
    /// switching it on in the first days of a month announces then.
    var alertsOnRecap = false {
        didSet { alertsOnRecapChanged(from: oldValue) }
    }

    /// Say, 1 day and 1 hour before a weekly limit resets, that some of it is
    /// still left — for the providers in `ResetReminderRule.weeklyProviders`
    /// (Codex), per account. Off by default. Rules: `ResetReminderMemory`.
    var alertsBeforeWeeklyReset = false {
        didSet { alertsBeforeWeeklyResetChanged(from: oldValue) }
    }

    /// Say, 1 day and 1 hour before each of Codex's limit reset credits
    /// expires, that it is about to. Off by default. While on, the credits are
    /// read on every Codex refresh even with the card's row off
    /// (`UsageStore.refreshCodexResetCredits`).
    var alertsBeforeCreditExpiry = false {
        didSet { alertsBeforeCreditExpiryChanged(from: oldValue) }
    }

    /// The month whose recap was last announced, as `Recap.Period.key`
    /// ("2026-09"), so each month is announced once however often Pulse
    /// restarts or the switch is flipped.
    var recapAnnouncedMonth: String? {
        didSet { recapAnnouncedMonthChanged(from: oldValue) }
    }

    /// What the reader pays a month, in US dollars — typed into the recap
    /// window, used only for its payback card. **Nil is nothing typed**, never a
    /// guess and never zero: no payback card is drawn for it. Only a positive
    /// amount within `RecapPrice.maximum` is kept.
    ///
    /// **Observer body kept here, not in `AppSettings+Recap`**, for the reason
    /// `glassTransparency` gives.
    var recapMonthlyPrice: Double? {
        didSet {
            // Assigning inside `didSet` does not run it again.
            let kept = RecapPrice.normalized(recapMonthlyPrice)
            if kept != recapMonthlyPrice { recapMonthlyPrice = kept }
            guard kept != oldValue else { return }
            if let kept {
                defaults.set(kept, forKey: Key.recapMonthlyPrice)
            } else {
                defaults.removeObject(forKey: Key.recapMonthlyPrice)
            }
        }
    }

    /// Whether the recap cards say "Project 1", "Project 2" instead of the
    /// directories' names. Off: names are shown.
    var recapHidesProjects = false {
        didSet { recapHidesProjectsChanged(from: oldValue) }
    }

    /// Providers whose usage windows Pulse starts as soon as they reset, by
    /// raw value — see `WindowPrimer`. Empty by default, and switched on only
    /// through Settings' confirmation, which says what it does and what it
    /// risks. `WindowPrimer` observes this itself.
    var primedProviders: Set<String> = [] {
        didSet { primedProvidersChanged(from: oldValue) }
    }

    /// When the window starter may act. See `PrimerHours`.
    var primerHours: PrimerHours = .default {
        didSet { primerHoursChanged(from: oldValue) }
    }

    /// When each provider's window was last started, and how that went —
    /// what its pane shows, so the reader can see it is doing something.
    /// Written only by `AppSettings+WindowStarter`.
    var primerRunTimes: [String: Double] = [:]
    var primerRunOutcomes: [String: String] = [:]
    /// When each provider's switch was last turned on (`governingPrimerRun`).
    /// Held here like the runs it is compared with, so the comparison never
    /// sets a value in memory against one read back from disk.
    var primerArmedAt: [String: Double] = [:]

    /// Every default here is the shipped one, the same constant `restored()`
    /// falls back to (`Default`), so the two cannot drift.
    ///
    /// The list stays flat: every stored property has to be assigned in a
    /// designated initializer's own body, so per-topic argument groups would
    /// leave this body as long as it is and add a second list of the names.
    init(
        isPanelVisible: Bool = Default.isPanelVisible,
        hidesMenuBarIcon: Bool = Default.hidesMenuBarIcon,
        showsDockIconInSettings: Bool = Default.showsDockIconInSettings,
        hidesInFullScreen: Bool = Default.hidesInFullScreen,
        hidesFromScreenCapture: Bool = Default.hidesFromScreenCapture,
        followsActiveDisplay: Bool = Default.followsActiveDisplay,
        snapsToEdges: Bool = Default.snapsToEdges,
        liquidDocking: Bool = Default.liquidDocking,
        openSettingsShortcut: GlobalShortcut? = nil,
        togglePanelShortcut: GlobalShortcut? = nil,
        deepSeekBasis: BalanceBasis = .default,
        deepSeekBudget: Double? = nil,
        deepSeekCurrency: String? = nil,
        qoderSite: QoderSite = Default.qoderSite,
        qoderShowsParts: Bool = false,
        qoderShowsAmounts: Bool = false,
        copilotShowsAmounts: Bool = false,
        stepFunSite: StepFunSite = Default.stepFunSite,
        minimaxSite: MiniMaxSite = Default.minimaxSite,
        profileSites: [String: String] = [:],
        serverAddresses: [String: String] = [:],
        lowBalanceAlerts: [String: Double] = [:],
        enabledAccounts: Set<String> = Set(Provider.builtIn.map(\.rawValue)),
        extraAccounts: [ExtraAccount] = [],
        providerOrder: [String] = [],
        language: AppLanguage = .system,
        pinnedWindows: [String: String] = [:],
        sources: [String: String] = [:],
        sessionBrowsers: [String: String] = [:],
        accountNames: [String: String] = [:],
        ringTints: [String: String] = [:],
        refreshInterval: RefreshInterval = .default,
        networkProxy: NetworkProxySettings = .default,
        autoCollapse: Bool = Default.autoCollapse,
        panelSize: PanelSize = .default,
        railSpacing: RailSpacing = .default,
        usesGlass: Bool = Default.usesGlass,
        glassTransparency: Double = Default.glassTransparency,
        usesLightPanel: Bool = Default.usesLightPanel,
        topRailShowsPercentages: Bool = Default.topRailShowsPercentages,
        sideRailShowsPercentages: Bool = Default.sideRailShowsPercentages,
        labelAboveRing: Bool = Default.labelAboveRing,
        freeAcrossFiguresBeside: Bool = Default.freeAcrossFiguresBeside,
        usesRoundEnds: Bool = Default.usesRoundEnds,
        showsWindowClock: Bool = Default.showsWindowClock,
        windowClockDirection: WindowClockDirection = .default,
        showsRemaining: Bool = Default.showsRemaining,
        warningThreshold: WarningThreshold = .default,
        dockShowsAlertColor: Bool = Default.dockShowsAlertColor,
        showsForecast: Bool = Default.showsForecast,
        usageBarStyle: UsageBarStyle = .default,
        showsSecondRing: Bool = Default.showsSecondRing,
        animatesRingActivity: Bool = Default.animatesRingActivity,
        splitAccounts: Set<String> = [],
        shownModelGroups: [String: [String]] = [:],
        spendSpan: SpendSpan = .default,
        spendCustomDays: ClosedRange<Date>? = nil,
        spendActivityView: ActivityView = .default,
        readsTokenSpend: Bool = Default.readsTokenSpend,
        alertThreshold: AlertThreshold = .default,
        alertsOnReset: Bool = Default.alertsOnReset,
        alertsOnFailure: Bool = Default.alertsOnFailure,
        defaults: UserDefaults = .standard
    ) {
        self.defaults = defaults
        self.usesRustCore = defaults.bool(forKey: Key.usesRustCore)
        self.isPanelVisible = isPanelVisible
        self.hidesMenuBarIcon = hidesMenuBarIcon
        self.showsDockIconInSettings = showsDockIconInSettings
        self.hidesInFullScreen = hidesInFullScreen
        self.hidesFromScreenCapture = hidesFromScreenCapture
        self.followsActiveDisplay = followsActiveDisplay
        self.snapsToEdges = snapsToEdges
        self.liquidDocking = liquidDocking
        self.openSettingsShortcut = openSettingsShortcut
        self.togglePanelShortcut = togglePanelShortcut
        self.deepSeekBasis = deepSeekBasis
        self.deepSeekBudget = deepSeekBudget
        self.deepSeekCurrency = deepSeekCurrency
        self.qoderSite = qoderSite
        self.qoderShowsParts = qoderShowsParts
        self.qoderShowsAmounts = qoderShowsAmounts
        self.copilotShowsAmounts = copilotShowsAmounts
        self.stepFunSite = stepFunSite
        self.minimaxSite = minimaxSite
        self.profileSites = profileSites
        self.serverAddresses = serverAddresses
        self.lowBalanceAlerts = lowBalanceAlerts
        self.enabledAccounts = enabledAccounts
        self.extraAccounts = extraAccounts
        self.providerOrder = providerOrder
        self.language = language
        self.pinnedWindows = pinnedWindows
        self.sources = sources
        self.sessionBrowsers = sessionBrowsers
        self.accountNames = accountNames
        self.ringTints = ringTints
        self.refreshInterval = refreshInterval
        self.networkProxy = networkProxy
        self.autoCollapse = autoCollapse
        self.panelSize = panelSize
        self.railSpacing = railSpacing
        self.usesGlass = usesGlass
        self.glassTransparency = min(max(glassTransparency, 0), 1)
        self.usesLightPanel = usesLightPanel
        self.topRailShowsPercentages = topRailShowsPercentages
        self.sideRailShowsPercentages = sideRailShowsPercentages
        self.labelAboveRing = labelAboveRing
        self.freeAcrossFiguresBeside = freeAcrossFiguresBeside
        self.usesRoundEnds = usesRoundEnds
        self.showsWindowClock = showsWindowClock
        self.windowClockDirection = windowClockDirection
        self.showsRemaining = showsRemaining
        self.warningThreshold = warningThreshold
        self.dockShowsAlertColor = dockShowsAlertColor
        self.showsForecast = showsForecast
        self.usageBarStyle = usageBarStyle
        self.showsSecondRing = showsSecondRing
        self.animatesRingActivity = animatesRingActivity
        self.splitAccounts = splitAccounts
        self.shownModelGroups = shownModelGroups
        self.spendSpan = spendSpan
        self.spendCustomDays = spendCustomDays ?? Self.defaultSpendCustomDays()
        self.spendActivityView = spendActivityView
        self.readsTokenSpend = readsTokenSpend
        self.alertThreshold = alertThreshold
        self.alertsOnReset = alertsOnReset
        self.alertsOnFailure = alertsOnFailure
    }

    /// What is stored, with everything that has to follow it put into effect:
    /// the language, the proxy session, `PanelMetrics`.
    static func restored() -> AppSettings {
        // Before anything is read: MiniMax CN's settings become MiniMax's.
        MiniMaxMerge.migrate(defaults: .standard)
        let settings = restoredSettings(from: .standard)
        settings.applyRestored()
        return settings
    }

    /// What is stored, read into a new `AppSettings`, with no global touched.
    /// Split from `restored()` so a test can read an isolated suite back.
    ///
    /// Settings that are not parameters of the memberwise call are read by their
    /// topic's own `restore…` function, called at the end. What this Mac has
    /// installed and what its extensions folder holds are parameters, so a test
    /// does not read the Mac.
    static func restoredSettings(
        from defaults: UserDefaults,
        detected: Set<Provider> = Provider.installedOnThisMac(),
        scan: ExtensionCatalog.Scan = ExtensionCatalog.scan()
    ) -> AppSettings {
        let extras = (defaults.data(forKey: Key.extraAccounts))
            .flatMap { try? JSONDecoder().decode([ExtraAccount].self, from: $0) } ?? []
        // The scan comes before the stored choice is restored, which keeps only
        // accounts it knows: an extension missing from this list would lose its
        // switch on every launch.
        let selection = ProviderSelection.restore(
            in: defaults,
            knownAccounts: Set(Provider.builtIn.map(\.rawValue))
                .union(extras.map(\.id))
                .union(scan.extensions.map(\.account.id)),
            detected: detected
        )

        let settings = AppSettings(
            isPanelVisible: defaults.settingsFlag(Key.panelVisible, default: Default.isPanelVisible),
            hidesMenuBarIcon: defaults.settingsFlag(Key.hidesMenuBarIcon, default: Default.hidesMenuBarIcon),
            showsDockIconInSettings: defaults.settingsFlag(
                Key.showsDockIconInSettings, default: Default.showsDockIconInSettings
            ),
            hidesInFullScreen: defaults.settingsFlag(Key.hidesInFullScreen, default: Default.hidesInFullScreen),
            hidesFromScreenCapture: defaults.settingsFlag(
                Key.hidesFromScreenCapture, default: Default.hidesFromScreenCapture
            ),
            followsActiveDisplay: defaults.settingsFlag(
                Key.followsActiveDisplay, default: Default.followsActiveDisplay
            ),
            snapsToEdges: defaults.settingsFlag(Key.snapsToEdges, default: Default.snapsToEdges),
            liquidDocking: defaults.settingsFlag(Key.liquidDocking, default: Default.liquidDocking),
            openSettingsShortcut: defaults.string(forKey: Key.openSettingsShortcut)
                .flatMap(GlobalShortcut.init(storage:)),
            togglePanelShortcut: defaults.string(forKey: Key.togglePanelShortcut)
                .flatMap(GlobalShortcut.init(storage:)),
            deepSeekBasis: defaults.settingsChoice(Key.deepSeekBasis) ?? .default,
            deepSeekBudget: defaults.object(forKey: Key.deepSeekBudget) as? Double,
            deepSeekCurrency: defaults.string(forKey: Key.deepSeekCurrency),
            qoderSite: defaults.settingsChoice(Key.qoderSite) ?? Default.qoderSite,
            qoderShowsParts: defaults.bool(forKey: Key.qoderShowsParts),
            qoderShowsAmounts: defaults.bool(forKey: Key.qoderShowsAmounts),
            copilotShowsAmounts: defaults.bool(forKey: Key.copilotShowsAmounts),
            stepFunSite: defaults.settingsChoice(Key.stepFunSite) ?? Default.stepFunSite,
            minimaxSite: defaults.settingsChoice(Key.minimaxSite) ?? Default.minimaxSite,
            profileSites: defaults.dictionary(forKey: Key.profileSites) as? [String: String] ?? [:],
            serverAddresses: defaults.dictionary(forKey: Key.serverAddresses) as? [String: String] ?? [:],
            lowBalanceAlerts: defaults.dictionary(forKey: Key.lowBalanceAlerts) as? [String: Double] ?? [:],
            enabledAccounts: selection.enabledAccounts,
            extraAccounts: extras,
            providerOrder: defaults.stringArray(forKey: Key.providerOrder) ?? [],
            language: defaults.settingsChoice(Key.language) ?? .system,
            pinnedWindows: codexPinsNamedLikeHTTP(defaults.dictionary(forKey: Key.pinnedWindows) as? [String: String] ?? [:]),
            sources: defaults.dictionary(forKey: Key.sources) as? [String: String] ?? [:],
            sessionBrowsers: defaults.dictionary(forKey: Key.sessionBrowsers) as? [String: String] ?? [:],
            accountNames: defaults.dictionary(forKey: Key.accountNames) as? [String: String] ?? [:],
            ringTints: defaults.dictionary(forKey: Key.ringTints) as? [String: String] ?? [:],
            refreshInterval: defaults.settingsIntChoice(Key.refreshInterval) ?? .default,
            networkProxy: Self.storedNetworkProxy(in: defaults),
            autoCollapse: defaults.settingsFlag(Key.autoCollapse, default: Default.autoCollapse),
            panelSize: defaults.settingsChoice(Key.panelSize) ?? .default,
            railSpacing: defaults.settingsChoice(Key.railSpacing) ?? .default,
            usesGlass: defaults.settingsFlag(Key.usesGlass, default: Default.usesGlass),
            glassTransparency: defaults.object(forKey: Key.glassTransparency) as? Double ?? Default.glassTransparency,
            usesLightPanel: defaults.settingsFlag(Key.usesLightPanel, default: Default.usesLightPanel),
            topRailShowsPercentages: defaults.settingsFlag(
                Key.topRailShowsPercentages, default: Default.topRailShowsPercentages
            ),
            sideRailShowsPercentages: defaults.settingsFlag(
                Key.sideRailShowsPercentages, default: Default.sideRailShowsPercentages
            ),
            labelAboveRing: defaults.settingsFlag(Key.labelAboveRing, default: Default.labelAboveRing),
            freeAcrossFiguresBeside: defaults.settingsFlag(
                Key.freeAcrossFiguresBeside, default: Default.freeAcrossFiguresBeside
            ),
            usesRoundEnds: defaults.settingsFlag(Key.usesRoundEnds, default: Default.usesRoundEnds),
            showsWindowClock: defaults.settingsFlag(Key.showsWindowClock, default: Default.showsWindowClock),
            windowClockDirection: Self.storedWindowClockDirection(in: defaults),
            showsRemaining: defaults.settingsFlag(Key.showsRemaining, default: Default.showsRemaining),
            warningThreshold: defaults.settingsIntChoice(Key.warningThreshold) ?? .default,
            dockShowsAlertColor: defaults.settingsFlag(Key.dockShowsAlertColor, default: Default.dockShowsAlertColor),
            showsForecast: defaults.settingsFlag(Key.showsForecast, default: Default.showsForecast),
            usageBarStyle: defaults.settingsChoice(Key.usageBarStyle) ?? .default,
            showsSecondRing: defaults.settingsFlag(Key.showsSecondRing, default: Default.showsSecondRing),
            animatesRingActivity: defaults.settingsFlag(
                Key.animatesRingActivity, default: Default.animatesRingActivity
            ),
            splitAccounts: Set(defaults.stringArray(forKey: Key.splitAccounts) ?? []),
            shownModelGroups: defaults.dictionary(forKey: Key.shownModelGroups) as? [String: [String]] ?? [:],
            spendSpan: Self.storedSpendSpan(in: defaults),
            spendCustomDays: Self.storedSpendCustomDays(in: defaults),
            spendActivityView: Self.storedSpendActivityView(in: defaults),
            readsTokenSpend: Self.storedReadsTokenSpend(in: defaults),
            alertThreshold: defaults.settingsIntChoice(Key.alertThreshold) ?? .default,
            alertsOnReset: defaults.settingsFlag(Key.alertsOnReset, default: Default.alertsOnReset),
            alertsOnFailure: defaults.settingsFlag(Key.alertsOnFailure, default: Default.alertsOnFailure),
            defaults: defaults
        )
        settings.restoreProviders(from: defaults)
        settings.restoreNotifications(from: defaults)
        settings.restoreRecap(from: defaults)
        settings.restoreApplication(from: defaults)
        settings.restoreWindowStarter(from: defaults)
        settings.restorePanel(from: defaults)
        settings.restoreAccounts(detected: detected, suggested: selection.suggestedProviders, scan: scan)
        return settings
    }

    /// Everything outside this object that has to agree with what was just
    /// restored, and only then the right to move `PanelMetrics` afterwards.
    private func applyRestored() {
        activateCore()
        applyLanguage()
        NetworkSession.apply(networkProxy)
        applyPanelMetrics()
        exchangeRates = ExchangeRates.load()
        applyMoney()
        drivesPanelMetrics = true
        resizeRail()
    }

    /// The `UserDefaults` keys, which are the stored format: renaming one
    /// resets everybody's choice. Each topic file extends this with its own
    /// (`AppSettings+Panel` adds `panelSize`, and so on), and
    /// `AppSettingsPersistenceTests` spells them out so a rename fails.
    enum Key {}

    /// The shipped default of every setting whose default is a literal, which
    /// both `init` and `restored()` need. Topic files extend this too.
    enum Default {}
}

extension UserDefaults {
    /// A stored boolean, or `value` when none is stored — or when what is
    /// stored is not a boolean, which `bool(forKey:)` would read as false.
    func settingsFlag(_ key: String, default value: Bool) -> Bool {
        object(forKey: key) as? Bool ?? value
    }

    /// A stored string naming a case, or nil when none is stored or it names
    /// a case a later version removed.
    func settingsChoice<Choice: RawRepresentable>(_ key: String) -> Choice? where Choice.RawValue == String {
        string(forKey: key).flatMap(Choice.init(rawValue:))
    }

    /// The same for a case stored as a number.
    func settingsIntChoice<Choice: RawRepresentable>(_ key: String) -> Choice? where Choice.RawValue == Int {
        (object(forKey: key) as? Int).flatMap(Choice.init(rawValue:))
    }
}
