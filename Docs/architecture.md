# Architecture

Single executable target `Pulse` at `Sources/Pulse`, plus one vendored C target, `CZstd` at `Sources/CZstd` (zstd's decoder, [token-spend-sources.md](token-spend-sources.md#compression)). No other internal modules. The floating monitor is **not** a SwiftUI `WindowGroup` scene.

Provider routes, credentials, cookies, and extra-account OAuth belong in [providers/README.md](providers/README.md). This file is the AppKit shell and the settings/state that every provider shares.

## App shell

- `PulseApp.swift` — `@main`. Supplies the required empty SwiftUI Settings scene, but replaces its standard command so Command-, opens the AppKit-owned settings window rather than the empty scene. The AppKit delegate owns the `NSStatusItem` (Settings, Quit) so `AppSettings.hidesMenuBarIcon` can remove it at runtime. Usage is shown solely in the floating panel; when the icon is hidden, the panel menu or a registered global shortcut remains an entry point.
- `AppDelegate.swift` — activation policy `.accessory` (no Dock icon, except while the settings window or the recap window is open — see Settings window and `App/DockPresence.swift`). Owns `AppSettings`, `PanelPlacement`, `FloatingPanelController`, the settings window and the recap window (`RecapWindowController`, opened from the Token spend pane's two recap buttons or a clicked recap notification; neither menu carries an entry for it). Ignores `SIGPIPE` process-wide so a helper (for example Codex app-server) exiting cannot take Pulse down with it (`Terminated due to signal 13`).
- `FloatingPanelController.swift` — owns a custom `NSPanel` (`FloatingPanel`: borderless, non-activating, `canBecomeKey` / `canBecomeMain` both false) hosting SwiftUI through `NSHostingView`. **The AppKit controller computes and animates the panel frame.** SwiftUI has no say over outer size; expand/collapse is `NSAnimationContext` / `panel.animator()`, not a SwiftUI transition.
- Full-screen Spaces: `AppSettings.hidesInFullScreen` selects `.fullScreenNone` (default) or `.fullScreenAuxiliary`. Both keep `.canJoinAllSpaces` for ordinary desktops. This is public window collection behaviour, not a guessed full-screen detector.
- Screen capture: `AppSettings.hidesFromScreenCapture` (Settings → Position and behavior, **Hide from screenshots**, off by default) sets the panel's `sharingType` to `.none`, else AppKit's default `.readOnly`; the window list then reports `kCGWindowSharingState` 0 and capture skips it. The reason is the frame: sized for the tallest card ([ui/panel-geometry.md](ui/panel-geometry.md)) and mostly transparent, it is what a screenshot tool's automatic window selection picks. Off by default because it also keeps Pulse out of its own README images and bug reports. **A request, not a guarantee:** Apple says not to rely on `.none` to exclude a window from capture, and since macOS 15.4 ScreenCaptureKit can still include it ([`sharingType`](https://developer.apple.com/documentation/appkit/nswindow/sharingtype-swift.enum/none), [DTS](https://developer.apple.com/forums/thread/792152)). Tools that read the sharing state skip the panel, which is the point; the subtitle promises that and no more, and says recordings and screen sharing may still show it.

`LSUIElement` must be **true** in the bundled `Info.plist`. Setting `.accessory` in code runs after the Dock has already been told what to show, so without the key a Dock icon flashes at every launch. Shipping detail: [releasing.md](releasing.md).

## Settings window

Hand-rolled `SettingsWindowController`, not SwiftUI’s required empty `Settings` scene: an `.accessory` app must `NSApp.activate` or the window opens behind everything. The `.appSettings` command is replaced in `PulseApp`, so the standard keyboard command reaches this controller too.

**Dock icon while open.** An `.accessory` app has no Dock icon and no ⌘-Tab entry, so a settings window another app covered could not be found again. With `AppSettings.showsDockIconInSettings` (**on by default**, callback `onDockIconChange`, never `onChange`) `DockPresence` (`App/DockPresence.swift`, one owner for every window Pulse opens — Settings and the [recap window](recap.md#the-window)) switches to `.regular` when a tracked window shows and back to `.accessory` when the last closes (`SettingsWindow.close()` / `RecapWindow.close()` name the closing window, which still reports visible); a minimised window counts as open, and flipping the switch with the window open applies at once. `LSUIElement` stays true, so nothing shows at launch. **The Dock's Quit closes the windows, not Pulse** (`DockQuit`, `applicationShouldTerminate`, 2026-10-15): the icon stands for the windows, and quitting the app from it took the panel away from someone who meant to close Settings. Told apart by the quit Apple event's sender being the Dock with no quit reason; ⌘Q, the app menu and the menu bar icon's Quit still quit, and so do logout, restart and shutdown (loginwindow, with a reason).

- **The title bar and toolbar are SwiftUI's**: the window's content is an `NSHostingView` with `sceneBridgingOptions = [.toolbars, .title]`, `.fullSizeContentView`, `toolbarStyle = .unified`. The title is the open pane's name (`navigationTitle`), and the toolbar's items are **back and forward** (`SettingsNavigation.back` / `forward`, ⌘[ and ⌘], skipping an account removed since it was visited), as in System Settings. A hosting *view*, not a controller: with a controller the window binds its title to the controller's, which is nil.
- That is what gives System Settings' look on macOS 26: **the sidebar runs up behind the traffic lights, and scrolled content fades softly out under the title.** Measured in a harness (2026-10-15), each alternative missed one half. An `NSToolbar` made in AppKit put the sidebar up top but drew a hard band and line under the title — the soft fade is SwiftUI's, and SwiftUI cannot see a toolbar it did not make. **A toolbar with no items is not drawn**, and without one the sidebar stops under the title bar, so the toolbar must carry at least one item. A transparent title bar turns the fade off and prints scrolled content over the title. `.toolbar(removing: .sidebarToggle)`: the sidebar cannot be hidden. Every variant measured, and how the answer was found: [decisions/settings-window-title-bar.md](decisions/settings-window-title-bar.md).
- No extra top padding: the toolbar is a safe area and the scroll view insets by it.
- Ending text-field editing on click-away is the **window’s** job (`SettingsWindow.sendEvent`). Geometry against the field being edited, never `hitTest` — a hosted SwiftUI tree answers that unreliably. See [ui/settings.md](ui/settings.md).

## Ways into settings

Four, and the menu bar is only one of them — an icon in a full menu bar is not reachable at all ([issue #24](https://github.com/qunqin24/Pulse/issues/24)):

- The AppKit status-item menu (`AppDelegate`), unless the user has hidden its icon.
- A **secondary click on the rail**, which puts up `AppDelegate.panelMenu()`. [ui/input.md](ui/input.md)
- A **global shortcut**, unset until somebody sets one. `GlobalShortcutMonitor`, held by the app delegate for the life of the process and re-applied by the settings pane whenever a combination changes. The panel's own shortcut goes through `settings.isPanelVisible` rather than `FloatingPanelController.toggle()`, so the panel is in the state the switch in settings claims and stays that way across a launch.
- A `pulse://` link, below.

The first three are kept as an invariant: if no selected provider can supply a visible panel and neither shortcut was actually accepted by the window server, Pulse restores the menu bar item. A stored combination that conflicts with another app does not count. Hiding the icon from Settings first shows the panel when it would otherwise remove the last visible entry point; before the initial provider choice, where no panel exists, the request is refused. Later hiding that panel, clearing the last shortcut, a registration failure, or restoring an unsafe saved combination brings the icon back.

## Settings navigation from other apps

`PulseLink` parses `pulse://settings`, `pulse://integrations`, and `pulse://account/<encoded-id>`. `AppDelegate.application(_:open:)` passes accepted links to `SettingsWindowController`, whose `SettingsNavigation` owns the selected pane shared with SwiftUI. A request id lets a repeated link clear sidebar search and return to the heading, even when the pane is already selected. Account targets must exist in `settings.allAccounts`; links never create a slot or run a repair. `Scripts/bundle.sh` registers the `pulse` URL scheme in `CFBundleURLTypes`. Setup and examples: [integrations.md](integrations.md).

## Panel content (where it lives)

SwiftUI tree inside the panel: `FloatingUsagePanelView` → `UsageDockView` (rail) with `UsageDetailCard` as an **overlay**, not a stack sibling. Geometry, docking, and scale: [ui/panel-geometry.md](ui/panel-geometry.md). Pointer, drag, clicks: [ui/input.md](ui/input.md). Rings, glass, colour: [ui/rings-and-surface.md](ui/rings-and-surface.md).

## Settings and persistence

`AppSettings` is `@Observable`, stored in `UserDefaults` (`AppSettings.defaults`, `.standard` for the app and a throwaway suite in tests, so a test never writes the real preferences).

**One class, nine files.** Swift keeps stored properties in the class body and `@Observable` tracks only those, so `App/AppSettings.swift` is the single list of everything stored — each setting's declaration and doc comment, grouped by topic — plus the init and `restored()`. Each setting's `didSet` is one line calling `<name>Changed(from:)`, and that handler lives in its topic's file together with the topic's keys (`AppSettings.Key`), shipped defaults (`AppSettings.Default`), per-account accessors and restore code: `+Application` (menu bar item, Dock icon, shortcuts, language), `+Panel` (visibility, size, rail metrics, glass, `PanelMetrics` upkeep), `+Rings` (tints, marks, clock, warning colour, pinned window), `+Accounts` (which accounts exist, which are shown, order, `StoredRail`, `removeAccount`), `+Providers` (routes, sites, balance basis, proxy, cadence), `+TokenSpend`, `+Notifications`, `+Recap`, `+WindowStarter`. Three observers (`glassTransparency`, `recapMonthlyPrice`, `enabledAccounts`) stay inline in the main file: they assign to themselves inside `didSet`, which does not re-run the observer, and from a method it would. The memberwise `init` keeps its flat labelled list — callers (`AppSettings(readsTokenSpend: true)`) rely on it, and stored properties must be assigned in the initializer's own body — but its literal defaults are the same `Default` constants `restored()` falls back to. Keys are the stored format; `AppSettingsPersistenceTests` spells them out and round-trips every setting through `restoredSettings(from:)`. A new setting is: a stored property in the main file, a `Key` and (if literal) a `Default` in its topic file, its `…Changed(from:)` there, and its read in `restoredSettings`.

**Settings callbacks.** `onChange` carries `AppSettings.UsageChange` to `UsageStore.settingsChanged`: update the schedule, reconcile the selection, fetch a set of accounts, or refresh all enabled accounts. Panel visibility updates both layout and schedule. Pinning a window needs only SwiftUI observation. Size, spacing, glass and other geometry settings use `onLayoutChange`, which re-places the panel without fetching. See [refresh-and-data.md](refresh-and-data.md) and `AppSettingsLayoutTests`.

Only the restored app settings drive `PanelMetrics` and `Money`; previews and tests leave them alone. Currency changes rebuild the panel through `moneyIdentity` in its `.id` ([refresh-and-data.md](refresh-and-data.md#currency)). `PanelPlacement.restored(from:)` saves changes in the same preferences domain it reads. Directly constructed placements stay in memory.

**Menu bar.** `hidesMenuBarIcon` and `showsUsageInMenuBar` use `onMenuBarIconChange` to remove, restore or redraw the AppKit status item without refetching providers. With `showsUsageInMenuBar` on, `AppDelegate.showMenuBarReading` draws `MenuBarReading.choose` — `menuBarAccount` while it is on the rail, else the fullest headline window among the shown accounts, skipping unavailable readings and inferred (`estimate`) rings — as that provider's template mark and its percentage, a small ring or its split timed limits (`menuBarStyle`), `systemRed` at the warning threshold or when spent, and re-arms `withObservationTracking` on every change. `menuNeedsUpdate` puts `MenuDashboard` (an `NSHostingView` that resizes the item as its tab changes), the usage-page item and **Refresh** at the top of the status item's menu only; see [ui/settings.md](ui/settings.md). It defaults to `false` to preserve the existing menu bar entry point. With no reading to show, the status item is **Pulse's own mark** — the app icon's P, drawn from `AppIcon/pulse-mark.svg`'s single stroke as a 16-pt template (`MenuBarReading.pulseMark`).

- Once monitoring starts the **rail** must not be empty (nothing to hover, nothing to grab). Before the initial choice, an empty account set is valid and the panel is not created. An added account alone is a valid rail; rebuilding from `Provider.allCases` must never overwrite that choice.
- `providerOrder` / `orderedAccounts`: drop unknown names; append accounts the list does not mention **in name order** after whatever arrangement is stored. The settings sidebar follows the same order. Reordering needs no usage request.
- **First run and upgrade offers** are resolved by `ProviderSelection.restore`, called from `AppSettings.restored`. First launch enables nothing. An empty or invalid saved set returns to the chooser, never to an everything-on fallback. Discovery suggests providers but enables none; see the startup contract below.
- A provider with nothing fetched yet is **not** seeded `.loading` (`UsageStore.initialState`). Loading that never resolves is a lie on its settings pane.
- Each enabled provider pane has its own refresh control. A switched-off provider is not fetched by the timer, the settings pane, or `UsageStore.refresh(_:)`; its Current usage group says **Not shown** instead of leaving a permanent loading placeholder.
- Where a provider has more than one route, which one is used is `AppSettings.source(for:)` (`UsageSource`). `.automatic` is the default: take the primary route when it can, fall back when it cannot. Pinning reports failure instead of quietly answering from elsewhere. Which routes exist: [providers/README.md](providers/README.md).
- `networkProxy` is one persisted value rather than four independently firing fields. It configures Pulse's external sessions and supported helper processes, then `onChange` queues a full refresh. Scope and the Sparkle exception: [networking.md](networking.md).
- Colour means usage, not brand (`UsageTint`, optional per-account `RingTint`). Spent colour still wins. Spent comes from the **provider’s flags**, not from crossing 100%. See [ui/rings-and-surface.md](ui/rings-and-surface.md).
- The rail ring shows one window: closest to limit, or a pin (`AppSettings.pinnedWindows`). Resolved at display time.

`AccountKey` is provider plus which account. The primary account’s id is the provider’s `rawValue` so stored prefs and cache files need no migration. Extra accounts: Claude Code, Codex, Grok and Grok Bot, signed in to; sub2api and New API, typed in as another address and key (`supportsMultipleAccounts`, `addsAccountsByAddress`). How those work: [providers/README.md](providers/README.md#extra-accounts).

Keys pasted in Settings live in `keys.dat` (`APIKeyStore`), not `UserDefaults`. Extra-account tokens live in `accounts.dat`; an added gateway account's key lives in `keys.dat` under its own slot. Both are AES-GCM, owner-only, key derived from the Mac. **Each store changes its file under one lock** (read, change one entry, write back): Settings saving a key and a console session renewed in the background used to race, and the later write dropped the other's key. A background renewal replaces a credential only while it still holds the one it renewed (`APIKeyStore.replaceKey`, `AccountCredentials.renewed`), so one removed or retyped meanwhile is not written back. Pinned by `APIKeyStoreTests`, in a temporary folder.

## Provider choice before monitoring

`ProviderSetupWindowController` hosts the chooser in a regular AppKit window. On first launch it lists all providers, unchecked, with detected installations first. **Done** needs at least one selection. Closing it or choosing **Not now** leaves the rail absent and the menu bar usable; until a service is chosen, the menu bar menu leads with an item that reopens the chooser, since nothing else on screen says why there is no rail; enabling a service in its Settings pane also completes the initial choice. Dismissing an initial chooser is not saved as completion: the next launch asks again.

The startup gate is the resolved account set, `AppSettings.needsProviderSelection`, not whether any window was dismissed. `AppDelegate` creates the panel and starts `UsageStore` only after that set is non-empty. Store construction seeds placeholders without looking for credentials; `start`, both refresh entry points, and settings-driven refresh also refuse an empty selection. Provider panes load credentials and history automatically only for enabled primary accounts; opening Codex's pane while disabled cannot start its helper. Connection, sign-in, diagnostics and usage controls are built only after the initial choice, so even evaluating their contents cannot read a tool's configuration beforehand. The separate Token spend pane keeps its own workflow.

Claude's desktop Keychain request and status-line offer run only after the primary Claude Code account is enabled, including when enabled later through Settings. A new grant's callback checks it is still enabled before refreshing. Per-provider access descriptions and exact discovery paths belong in [providers/README.md](providers/README.md).

Upgrades preserve the saved enabled account ids, including extra-account-only rails. A provider new to `settings.offeredProviders` is **suggested once**, and only if presence-only discovery found it; existing providers continue monitoring while that chooser is open. Dismissal keeps the existing set. Undetected new providers remain available in Settings. All current providers are stamped as offered during restoration, so a declined upgrade offer does not recur.

**Extensions** are found by `ExtensionCatalog.scan` at launch, before the saved choice is restored, so an extension's account id counts as known and its switch survives; a folder that is gone takes the switch with it on the next launch. They are never in the chooser or in an upgrade offer — `Provider.builtIn` leaves the type out — and a new one starts off. [extensions.md](extensions.md)

**Legacy 1.0.0:** it wrote an offered list but no enabled list until the user edited one. Only an **absent** enabled key is restored from that historical offered list. An explicit empty array, malformed value or unknown-only list goes to the chooser. There is no path that enables all current providers as a recovery strategy.

## Login item

`LoginItem.swift` — on by default, decided **once** (own flag; never re-enable on a later launch). Reads the *system* state, not a stored preference.

- Bundled app: `SMAppService.mainApp` (what System Settings lists).
- `swift run`: that API reports `notFound`. A launch agent is written to `~/Library/LaunchAgents` instead. No `KeepAlive`.
- Rebuilding moves the executable; `repairPathIfNeeded` rewrites a stale agent. `LoginItem.adoptBundleIfNeeded` stops a leftover agent and `SMAppService` both launching after an upgrade.

## UserDefaults domain

A bundled app and `swift run Pulse` use **different** defaults domains (bundle id vs process name). `LegacyDefaults` copies the old `Pulse` domain into the bundle domain **once**, only keys the new domain does not already have. After that they diverge on purpose. Details: [decisions/bundle-and-defaults.md](decisions/bundle-and-defaults.md).

## Related

- Refresh / cache / ledger: [refresh-and-data.md](refresh-and-data.md)
- Localization and resources: [development.md](development.md)
