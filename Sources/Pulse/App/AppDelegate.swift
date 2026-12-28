// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import AppKit
import SwiftUI

@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate, NSMenuDelegate {
    /// Not private: the status-item menu rebuilds when the language changes.
    let settings: AppSettings
    /// Not private: the status-item menu shows a newer version.
    let update = AppUpdate()
    private let placement = PanelPlacement.restored()
    /// Not private: the settings pane shows the system's permission state,
    /// which differs from what the switches say.
    private(set) lazy var alerts = UsageAlerts(settings: settings)
    /// Not private: the settings pane reports a combination the window server
    /// refused.
    let shortcuts = GlobalShortcutMonitor()
    private lazy var store = UsageStore(settings: settings, alerts: alerts, quotaHistory: .shared, elsewhere: .shared)
    private lazy var spendWarmer = SpendWarmer(settings: settings)
    private lazy var rateKeeper = ExchangeRateKeeper(settings: settings)
    /// Which tab the menu bar's menu last had open, kept between openings.
    private let dashboard = MenuDashboardModel()
    private lazy var primer = WindowPrimer(store: store, settings: settings, alerts: alerts)
    /// A window was open when Pulse was last hidden.
    private var hidWindow = false
    /// Bumped on every redraw of the status item. A tracking closure re-arms
    /// only while it still holds the latest, so the chain started by each
    /// settings change replaces the one before instead of running beside it.
    private var menuBarGeneration = 0

    /// The app's own settings, restored — which moves the process-wide panel
    /// metrics and the language to match them (`AppSettings.restored()`).
    override convenience init() {
        self.init(settings: .restored())
    }

    /// **A test passes settings on its own defaults.** Restored ones rewrite
    /// `PanelMetrics` and the language for the whole test process, mid-run and
    /// without putting them back, from whatever the test runner's own domain
    /// holds: building a delegate in a menu test changed the window budget
    /// under the layout suites (`FreeAcrossTests` failed now and then).
    init(settings: AppSettings) {
        self.settings = settings
        super.init()
    }

    private var panelController: FloatingPanelController?
    private var statusItem: NSStatusItem?
    private var settingsWindow: SettingsWindowController?
    private var recapWindow: RecapWindowController?
    private var yearRecapWindow: YearRecapWindowController?
    private var updateMessageWindow: UpdateMessageWindowController?
    private var windowsNoticeWindow: WindowsNoticeWindowController?
    /// One owner of the Dock icon for every window Pulse opens.
    private lazy var dock = DockPresence(settings: settings)
    /// "Your September recap is ready", when it is switched on.
    private lazy var recapNotice = RecapNotice(settings: settings, alerts: alerts)
    private var providerSetupWindow: ProviderSetupWindowController?
    private var preparedClaude = false
    /// Midnight and waking, which count a day of use for `StarRequest`.
    private var dayObservers: [NSObjectProtocol] = []

    func applicationDidFinishLaunching(_ notification: Notification) {
        NSApplication.shared.setActivationPolicy(.accessory)

        settings.onMenuBarIconChange = { [weak self] in
            self?.updateMenuBarItem()
        }

        // Writing to a pipe whose far end has closed raises SIGPIPE, which kills
        // the process by default. Pulse writes to the Codex helper's stdin, so
        // the helper exiting took Pulse down with only "Terminated due to
        // signal 13" in the log. The write now returns an error, which
        // `CodexAppServer.write(_:to:)` reads as the helper being gone. Process-wide,
        // so ignored here rather than in `CodexAppServer`.
        signal(SIGPIPE, SIG_IGN)

        // Caches whose format changed are invalidated by renaming the file;
        // this removes the orphans.
        PulseStorage.removeSupersededFiles()

        // A launch agent left over from a loose build has to be handed over
        // before anything reads the state, or both builds start at login.
        LoginItem.adoptBundleIfNeeded()

        // On by default, decided once — and repaired rather than re-added, so
        // switching it off stays off.
        LoginItem.applyDefaultOnFirstRun()
        LoginItem.repairPathIfNeeded()
        // So Settings opens on the real state rather than waiting for it.
        Task { await LoginItem.refreshState() }

        // An update installs itself only when Pulse has no window open, is not
        // being dragged and is not sending a window's first message.
        update.isBusy = { [weak self] in
            guard let self else { return true }
            return self.placement.isDragging || self.primer.isStarting || NSEvent.pressedMouseButtons != 0
                || DockPresence.holdsWindow(NSApp.windows, hidden: NSApp.isHidden, before: self.hidWindow)
        }
        update.checkIfDue()
        rateKeeper.start()

        settings.onChange = { [weak self] change in
            self?.settingsChanged(change)
        }
        // Size, spacing, glass and the rest of what only changes how the panel
        // is drawn: re-place it and stop there.
        settings.onLayoutChange = { [weak self] in
            self?.layoutChanged()
        }

        // Same issue, from the other side: a combination that works with no
        // pointer involved. Both unset until somebody sets one.
        shortcuts.on(.openSettings) { [weak self] in self?.showSettings() }
        shortcuts.on(.togglePanel) { [weak self] in
            // Through the setting rather than `controller.toggle()`, so the
            // panel is in the state the switch in settings claims it is, and
            // stays that way across a launch.
            self?.settings.isPanelVisible.toggle()
        }
        shortcuts.apply(settings)
        shortcuts.onRegistrationChange = { [weak self] in
            self?.restoreMenuBarEntryPointIfNeeded()
        }

        // A stored shortcut is only an entry point after Carbon accepts it.
        // Repair an impossible combination before removing the status item,
        // including settings written by a previous build.
        restoreMenuBarEntryPointIfNeeded()
        updateMenuBarItem()

        showUpdateMessageIfDue()
        countDaysOfUse()

        if settings.needsProviderSelection {
            showProviderSelection(providers: Set(Provider.builtIn), isInitial: true)
        } else {
            startMonitoring()
            if !settings.suggestedProviders.isEmpty {
                showProviderSelection(providers: settings.suggestedProviders, isInitial: false)
            }
        }
    }

    /// Asked before the windows go: once Pulse is hidden none of them says it is open.
    func applicationWillHide(_ notification: Notification) {
        hidWindow = DockPresence.holdsWindow(NSApp.windows, hidden: false, before: false)
    }

    func applicationWillTerminate(_ notification: Notification) {
        settings.coreFinishedPass()
        store.quotaHistory.flush(
            alongside: [UsageAlerts.writeQueue, BalanceBaselines.writeQueue],
            until: .now() + .seconds(1)
        )
    }

    /// The Dock's Quit closes Pulse's windows rather than Pulse (`DockQuit`);
    /// every other way of quitting quits.
    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        guard DockQuit.isFromDock(NSAppleEventManager.shared().currentAppleEvent) else { return .terminateNow }
        dock.closeWindows()
        return .terminateCancel
    }

    /// A day Pulse runs is a day of use (`StarRequest`): today, and each day
    /// a Mac left running reaches midnight or wakes into.
    private func countDaysOfUse() {
        StarRequest.noteActive()
        dayObservers = [
            NotificationCenter.default.addObserver(
                forName: .NSCalendarDayChanged, object: nil, queue: .main
            ) { _ in StarRequest.noteActive() },
            NSWorkspace.shared.notificationCenter.addObserver(
                forName: NSWorkspace.didWakeNotification, object: nil, queue: .main
            ) { _ in StarRequest.noteActive() },
        ]
    }

    /// The maintainer's note for this version, if it is due and there is one
    /// to fetch. Off the launch path: nothing waits for GitHub to answer.
    private func showUpdateMessageIfDue() {
        guard let version = UpdateMessage.due() else { return showWindowsNoticeIfDue() }
        Task { [weak self] in
            guard let paragraphs = await UpdateMessage.fetch(version: version) else {
                self?.showWindowsNoticeIfDue()
                return
            }
            guard let self else { return }
            let window = UpdateMessageWindowController(version: version, paragraphs: paragraphs) {
                UpdateMessage.dismiss(version)
            }
            self.updateMessageWindow = window
            window.show()
        }
    }

    /// One window at a time: a launch with a note to show leaves this for the
    /// next one, and somebody still choosing services is left to it.
    private func showWindowsNoticeIfDue() {
        guard WindowsNotice.isDue(), !settings.needsProviderSelection, settings.suggestedProviders.isEmpty else { return }
        WindowsNotice.markSeen()
        let window = WindowsNoticeWindowController()
        windowsNoticeWindow = window
        window.show()
    }

    private func showProviderSelection(providers: Set<Provider>, isInitial: Bool) {
        let window = ProviderSetupWindowController(
            settings: settings, placement: placement, providers: providers, isInitial: isInitial,
            closed: { [weak self] in self?.prepareClaudeIfSelected() }
        )
        providerSetupWindow = window
        window.show()
    }

    private func settingsChanged(_ change: AppSettings.UsageChange) {
        restoreMenuBarEntryPointIfNeeded()
        if change == .schedule {
            if panelController != nil { store.settingsChanged(change) }
            return
        }
        // Settings has no title to re-read: it is the open pane's name,
        // SwiftUI's, and the view is rebuilt in the new language.
        recapWindow?.refreshTitle()
        updateMessageWindow?.refreshTitle()
        windowsNoticeWindow?.refreshTitle()
        providerSetupWindow?.refreshTitle()
        guard !settings.needsProviderSelection else {
            // Removing the sole extension from disk can empty a running rail.
            if change == .selection, panelController != nil { store.settingsChanged(change) }
            return
        }
        if panelController == nil {
            // Enabling a service in Settings is also an initial choice. One
            // made in the chooser leaves it open, to say where the panel is.
            if providerSetupWindow?.saysWhere != true { providerSetupWindow?.close() }
            startMonitoring()
        } else {
            panelController?.settingsChanged()
            store.settingsChanged(change)
            if change == .selection || change == .all { prepareClaudeIfSelected() }
        }
    }

    /// The answer to `AppSettings.onLayoutChange`: the panel is brought in line
    /// with the setting and nothing is fetched. Before monitoring starts there
    /// is no panel to re-place, and starting it is `settingsChanged`'s job.
    private func layoutChanged() {
        panelController?.settingsChanged()
    }

    private func startMonitoring() {
        guard !settings.needsProviderSelection, panelController == nil else { return }
        alerts.start(
            openSettings: { [weak self] in self?.showSettings() },
            openRecap: { [weak self] period in self?.showRecap(period: period) }
        )
        recapNotice.start()
        let controller = FloatingPanelController(store: store, settings: settings, placement: placement)
        panelController = controller
        controller.contextMenu = { [weak self] in self?.panelMenu() ?? NSMenu() }
        if settings.isPanelVisible { controller.show() }
        store.start()
        spendWarmer.start()
        primer.start()
        prepareClaudeIfSelected()
    }

    private func prepareClaudeIfSelected() {
        let claude = AccountKey(.claudeCode)
        // Not over the chooser while it says where the panel is: its closing asks again.
        guard panelController != nil, providerSetupWindow?.saysWhere != true else { return }
        guard settings.isEnabled(claude), !preparedClaude else { return }
        preparedClaude = true
        // Let the selection window close before the system prompt appears.
        Task { [weak self] in
            guard let self else { return }
            guard self.settings.isEnabled(claude) else {
                self.preparedClaude = false
                return
            }
            StatusLineHook.repairPathIfNeeded()
            ClaudeDesktopSession.requestPermissionAtLaunch(
                willBeUsed: [.automatic, .desktopApp].contains(self.settings.source(for: claude))
            ) { [weak self] in
                guard let self, self.settings.isEnabled(claude) else { return }
                self.store.refresh(claude)
            }
        }
    }

    func showSettings() {
        showSettings(link: nil)
    }

    /// The rail's own menu: the same three things the menu bar offers, because
    /// this exists for the Mac where that menu cannot be reached.
    ///
    /// Built on each click rather than kept, so an update found since the last
    /// one is on it — an `NSMenu` held as a property would still be showing
    /// whatever was true when it was made.
    private func panelMenu() -> NSMenu {
        makeMenu()
    }

    private func updateMenuBarItem() {
        restoreMenuBarEntryPointIfNeeded()
        if settings.hidesMenuBarIcon {
            if let statusItem {
                NSStatusBar.system.removeStatusItem(statusItem)
                self.statusItem = nil
            }
            return
        }

        if statusItem == nil {
            let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
            let menu = makeMenu()
            menu.delegate = self
            item.menu = menu
            statusItem = item
        }
        showMenuBarReading()
    }

    /// The menu bar item's face: Pulse's mark alone, or — with
    /// `showsUsageInMenuBar` on — the mark of the account whose ring is
    /// fullest and that ring's percentage, red past the warning line.
    ///
    /// Re-read whenever anything it reads changes: the tracking is armed
    /// again on every change, because `withObservationTracking` fires once.
    private func showMenuBarReading() {
        guard let button = statusItem?.button else { return }
        menuBarGeneration += 1
        let generation = menuBarGeneration
        let (reading, remaining, style, label) = withObservationTracking {
            let reading = settings.showsUsageInMenuBar
                ? MenuBarReading.choose(
                    among: settings.shownAccounts,
                    chosen: settings.menuBarAccount.flatMap(AccountKey.init(id:)),
                    usage: store.usage(for:),
                    pinned: settings.pinnedWindow(for:),
                    warningAt: settings.warningThreshold.fraction
                )
                : nil
            // The label inside too: renaming the account is a change to show.
            // So is an extension's icon changing on a rescan; reading it here
            // is what subscribes to that.
            _ = reading.flatMap { settings.extensionIcons.image(for: $0.account) }
            return (reading, settings.showsRemaining, settings.menuBarStyle,
                    reading.map { settings.label(for: $0.account) })
        } onChange: { [weak self] in
            Task { @MainActor in
                guard let self, self.menuBarGeneration == generation else { return }
                self.showMenuBarReading()
            }
        }

        MenuBarReading.draw(reading, remaining: remaining, style: style, label: label,
                            icons: settings.extensionIcons, on: button)
    }

    /// An accessory app has no Dock icon. When the panel is also hidden, a
    /// successfully registered global shortcut is the only replacement for
    /// the status item; a stored shortcut that Carbon refused does not count.
    /// Internal and pure so the launch-safety rule can be pinned by a test.
    nonisolated static func menuBarIconMustRemainVisible(
        panelVisible: Bool,
        hasRegisteredShortcut: Bool
    ) -> Bool {
        !panelVisible && !hasRegisteredShortcut
    }

    private func restoreMenuBarEntryPointIfNeeded() {
        guard settings.hidesMenuBarIcon,
              Self.menuBarIconMustRemainVisible(
                  // Before a provider is selected there is no panel controller,
                  // whatever the persisted visibility preference says.
                  panelVisible: !settings.needsProviderSelection && settings.isPanelVisible,
                  hasRegisteredShortcut: shortcuts.hasRegisteredEntryPoint
              )
        else { return }
        settings.hidesMenuBarIcon = false
    }

    func menuNeedsUpdate(_ menu: NSMenu) {
        menu.removeAllItems()
        // Only the menu bar's menu: the rail's own menu opens beside the rings
        // it would be repeating. The dashboard only when it is switched on;
        // Refresh either way, since it is one plain item and not the detail.
        if menu === statusItem?.menu {
            if settings.showsMenuDashboard {
                addDashboard(to: menu)
            } else if !settings.needsProviderSelection, !settings.shownAccounts.isEmpty {
                menu.addItem(refreshItem())
                menu.addItem(.separator())
            }
        }
        populateMenu(menu)
    }

    private func refreshItem() -> NSMenuItem {
        let refresh = NSMenuItem(title: .localized("Refresh"), action: #selector(refreshAll), keyEquivalent: "r")
        refresh.target = self
        refresh.image = PulseIcon.template(.rotateCw)
        return refresh
    }

    /// The tabbed view at the top of the menu bar's menu, and the items that
    /// go with whichever tab is open. See `MenuDashboard`.
    private func addDashboard(to menu: NSMenu) {
        guard !settings.needsProviderSelection, !settings.shownAccounts.isEmpty else { return }

        let item = NSMenuItem()
        let hosting = NSHostingView(rootView: AnyView(EmptyView()))
        hosting.rootView = AnyView(MenuDashboard(
            store: store,
            settings: settings,
            model: dashboard,
            onResize: { [weak hosting] size in
                // The menu lays itself out from its items' frames, so a tab
                // of a different height has to say so here.
                guard let hosting, hosting.frame.size != size else { return }
                hosting.setFrameSize(size)
            }
        ).environment(\.extensionIcons, settings.extensionIcons))
        hosting.setFrameSize(hosting.fittingSize)
        item.view = hosting
        menu.addItem(item)
        menu.addItem(.separator())

        let page = NSMenuItem(title: "", action: #selector(openUsagePage(_:)), keyEquivalent: "")
        page.target = self
        page.image = PulseIcon.template(.compass)
        menu.addItem(page)

        menu.addItem(refreshItem())
        menu.addItem(.separator())

        // The page item names the open tab's provider, and is there only when
        // that provider has a page Pulse knows.
        let showPage = { [weak self, weak page] in
            guard let self, let page else { return }
            let account = self.dashboard.selected.flatMap(AccountKey.init(id:))
                .flatMap { self.settings.shownAccounts.contains($0) ? $0 : nil }
            if let account, let url = account.provider.usagePage {
                page.title = .localized("Open \(account.provider.displayName) usage page")
                page.representedObject = url
                page.isHidden = false
            } else {
                page.isHidden = true
            }
        }
        dashboard.onSelect = showPage
        showPage()
    }

    @objc private func openUsagePage(_ sender: NSMenuItem) {
        guard let url = sender.representedObject as? URL else { return }
        NSWorkspace.shared.open(url)
    }

    @objc private func togglePanelFromMenu() {
        settings.isPanelVisible.toggle()
    }

    @objc private func refreshAll() {
        store.refresh()
    }

    @objc private func openYearRecap(_ sender: NSMenuItem) { showYearRecap(sender.tag) }

    private func makeMenu() -> NSMenu {
        let menu = NSMenu()
        populateMenu(menu)
        return menu
    }

    private func populateMenu(_ menu: NSMenu) {
        // With no service chosen there is no rail, and nothing else on screen
        // says why. Rebuilt on every open, so it goes once a choice is made.
        if settings.needsProviderSelection {
            let item = NSMenuItem(
                title: .localized("Choose services to start monitoring…"),
                action: #selector(chooseServices),
                keyEquivalent: ""
            )
            item.target = self
            menu.addItem(item)
            menu.addItem(.separator())
        }

        // From December to the end of January, first in both menus (`YearRecapPage.year`).
        if !settings.needsProviderSelection, let year = YearRecapPage.year() {
            let item = NSMenuItem(title: .localized("\(String(year)) Year in Review"), action: #selector(openYearRecap(_:)), keyEquivalent: "")
            item.target = self
            item.tag = year
            item.image = PulseIcon.template(.play)
            menu.addItem(item)
            menu.addItem(.separator())
        }

        if let newer = update.newer {
            let item = NSMenuItem(
                title: .localized("Pulse \(newer.version) is available"),
                action: #selector(checkForUpdate),
                keyEquivalent: ""
            )
            item.target = self
            menu.addItem(item)
            menu.addItem(.separator())
        }

        // Some people want the menu bar and nothing at the screen's edge. The
        // switch lives in Settings → Position too; here it is one click from
        // where such a person already is. Through the setting, like the
        // shortcut, so a hidden panel stays hidden across a launch and hiding
        // the last way back brings the menu bar icon back (`settingsChanged`).
        if !settings.needsProviderSelection {
            let panelItem = NSMenuItem(
                title: .localized("Show floating panel"),
                action: #selector(togglePanelFromMenu),
                keyEquivalent: ""
            )
            panelItem.target = self
            panelItem.state = settings.isPanelVisible ? .on : .off
            menu.addItem(panelItem)
        }

        let settingsItem = NSMenuItem(
            title: .localized("Settings…"),
            action: #selector(openSettingsFromMenu),
            keyEquivalent: ","
        )
        settingsItem.target = self
        menu.addItem(settingsItem)

        menu.addItem(.separator())

        let quit = NSMenuItem(
            title: .localized("Quit Pulse"),
            action: #selector(NSApplication.terminate(_:)),
            keyEquivalent: "q"
        )
        quit.target = NSApp
        menu.addItem(quit)
    }

    @objc private func chooseServices() {
        providerSetupWindow?.close()
        showProviderSelection(providers: Set(Provider.builtIn), isInitial: true)
    }

    @objc private func openSettingsFromMenu() {
        showSettings()
    }

    @objc private func checkForUpdate() {
        update.check()
    }

    /// Opening Pulse while it is already running — a double-click in
    /// Applications, Spotlight, Launchpad — opens Settings.
    ///
    /// An accessory app has no Dock icon, and with the panel and the menu bar
    /// icon both hidden (allowed once a global shortcut is registered) nothing
    /// of it is on screen. A forgotten shortcut then left no way back short
    /// of Activity Monitor; opening the app again is the way everybody tries
    /// first, and it did nothing at all.
    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        // Before a service is chosen the chooser is the way in, not Settings —
        // the one already open brought forward rather than a second made.
        if settings.needsProviderSelection {
            if let chooser = providerSetupWindow {
                chooser.show()
            } else {
                showProviderSelection(providers: Set(Provider.builtIn), isInitial: true)
            }
        } else {
            showSettings()
        }
        return false
    }

    func application(_ application: NSApplication, open urls: [URL]) {
        for url in urls {
            if let link = PulseLink(url: url) { showSettings(link: link) }
        }
    }

    private func showSettings(link: PulseLink?, pane: SettingsPane? = nil) {
        let window = settingsWindow ?? SettingsWindowController(
            store: store, settings: settings, placement: placement, update: update, alerts: alerts,
            shortcuts: shortcuts, dock: dock,
            openRecap: { [weak self] period in self?.showRecap(period: period) },
            openYearRecap: { [weak self] year in self?.showYearRecap(year) }
        )
        settingsWindow = window
        window.show(link: link, pane: pane)
        // Asked where the person has come to Pulse, never over other work, and
        // only once there is something it would mend.
        let claude = AccountKey(.claudeCode)
        guard link == nil, settings.isEnabled(claude) else { return }
        Task { [weak self] in
            guard let self else { return }
            StatusLineHook.offerIfNeeded(after: self.store.usage(for: claude))
        }
    }

    private func showYearRecap(_ year: Int) {
        let window = yearRecapWindow ?? YearRecapWindowController(settings: settings, dock: dock)
        yearRecapWindow = window
        window.open(year: year)
    }

    /// The recap window, on a period if one is named: the Token spend pane's
    /// button and a clicked "recap is ready" notification name one.
    private func showRecap(period: Recap.Period?) {
        let window = recapWindow ?? RecapWindowController(settings: settings, dock: dock)
        recapWindow = window
        window.show(period: period)
    }
}
