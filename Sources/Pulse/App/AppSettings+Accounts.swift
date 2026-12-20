// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

// Which accounts exist, which are on the rail, and in what order. Everything
// here is about the *set* of rings, so a change to it resizes the rail
// (`resizeRail`) before it is announced and then goes through `onChange`: a
// provider newly switched on has to be fetched. The exception is the order,
// which is layout and fetches nothing.

extension AppSettings.Key {
    static let extraAccounts = "settings.extraAccounts"
    static let accountNames = "settings.accountNames"
    static let extensionNames = "settings.extensionNames"
    static let providerOrder = "settings.providerOrder"
    // Which accounts are enabled is `ProviderSelection.enabledKey`: the first
    // run and upgrade offers read and write it too.
}

extension AppSettings {
    func extraAccountsChanged(from old: [ExtraAccount]) {
        orderedCache = nil
        guard extraAccounts != old else { return }
        // Before the change is announced: whoever reacts is about to measure
        // the panel, and the rail is now longer than it was.
        resizeRail()
        let data = try? JSONEncoder().encode(extraAccounts)
        defaults.set(data, forKey: Key.extraAccounts)
        onChange?(.selection)
    }

    func accountNamesChanged(from old: [String: String]) {
        orderedCache = nil
        guard accountNames != old else { return }
        defaults.set(accountNames, forKey: Key.accountNames)
    }

    func providerOrderChanged(from old: [String]) {
        orderedCache = nil
        guard providerOrder != old else { return }
        defaults.set(providerOrder, forKey: Key.providerOrder)
        // Deliberately no `onChange`: that is how the AppKit side hears
        // about settings the *usage loop* cares about. Rearranging the rail is a layout
        // change — the panel is `@Observable` and redraws on its own, and
        // nobody's rate limit should pay for a reorder.
    }

    func extensionsChanged(from old: [PulseExtension]) {
        orderedCache = nil
        extensionIcons.update(from: extensions)
        // What `storedRail()` — `--json` — lists, so it never has to read
        // the folder itself.
        let names = Dictionary(extensions.map { ($0.account.id, $0.name) }, uniquingKeysWith: { first, _ in first })
        defaults.set(names, forKey: Key.extensionNames)
    }

    /// Every account there is: each provider's first, plus whatever has been
    /// added to the two that allow it, plus one per extension found. Declaration
    /// order, before the user's own order is applied.
    var allAccounts: [AccountKey] {
        Provider.builtIn.flatMap { provider in
            [AccountKey(provider)] + extraAccounts.filter { $0.provider == provider }.map(\.key)
        } + extensions.map(\.account)
    }

    /// Reads the extensions folder again and, if that changed anything, tells
    /// whoever draws the rail.
    func rescanExtensions() {
        apply(ExtensionCatalog.scan())
    }

    /// Separate from `rescanExtensions` so a test can hand in a scan without a
    /// folder on disk.
    func apply(_ scan: ExtensionCatalog.Scan) {
        guard scan.extensions != extensions || scan.problems != extensionProblems else { return }
        let changedAccounts = scan.extensions.map(\.account) != extensions.map(\.account)
        extensions = scan.extensions
        extensionProblems = scan.problems
        // Before the change is announced, for the reason `extraAccounts` gives.
        resizeRail()
        if changedAccounts { onChange?(.selection) }
    }

    /// The extension behind an account, if it is one and it is still there.
    func pulseExtension(for account: AccountKey) -> PulseExtension? {
        guard account.provider == .pulseExtension else { return nil }
        return extensions.first { $0.account == account }
    }

    /// What to call an account: the name the user gave it, else the
    /// provider's (#125). An added account's name was asked for when it was
    /// added; a first account has none until somebody types one. A blank
    /// name is no name.
    func label(for account: AccountKey) -> String {
        // The manifest's name. A removed extension's account is gone from
        // every list, so the fallback is only ever read in passing.
        if account.provider == .pulseExtension {
            return pulseExtension(for: account)?.name ?? account.slot
        }
        let given = account.isPrimary
            ? accountNames[account.id]
            : extraAccounts.first { $0.key == account }?.label
        guard let given, !given.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            return account.provider.displayName
        }
        return given
    }

    /// The name as typed, for the field that edits it: empty when there is
    /// none, so the field shows the provider's name as its placeholder.
    func givenName(for account: AccountKey) -> String {
        account.isPrimary ? accountNames[account.id] ?? "" : extraAccounts.first { $0.key == account }?.label ?? ""
    }

    /// Every account, in the user's order.
    ///
    /// Anything the stored order doesn't mention goes after it, **sorted by
    /// name**. Someone who has arranged the rail keeps their arrangement and a
    /// provider added later lands at the bottom of it; someone who never
    /// touched it — which is everybody until they do — gets the whole list in
    /// alphabetical order rather than in the order the enum happens to be
    /// written in.
    ///
    /// **Worked out once and kept.** The panel asks on every mouse event and
    /// every rail view asks again; with seventy-odd providers each answer was a
    /// sort of every name. The stored order, primary names, added accounts and
    /// extensions clear it. All four are still read on every call, so
    /// observers are told when they change.
    var orderedAccounts: [AccountKey] {
        _ = providerOrder
        _ = accountNames
        _ = extraAccounts
        _ = extensions
        if let orderedCache { return orderedCache }
        let known = allAccounts
        let labels = Dictionary(
            known.map { ($0.id, label(for: $0)) },
            uniquingKeysWith: { first, _ in first }
        )
        let ordered = Self.resolveOrder(known: known, storedOrder: providerOrder, labels: labels)
        orderedCache = ordered
        return ordered
    }

    /// The one ordering rule, shared by `orderedAccounts` and `storedRail()` —
    /// `--json` — so the panel and a status line never disagree.
    ///
    /// Ids the stored order mentions come first, in that order. Anything it
    /// does not mention follows **sorted by the name on the row**: the user's
    /// name, an extension's manifest name, or the provider's name when there is
    /// none. An added account sorts by the label the user gave it, not by its
    /// provider: two Claude Code accounts called "Work" and "Personal" belong
    /// under W and P. Unknown, repeated and removed ids are ignored, so an
    /// edited or older stored list cannot duplicate or resurrect a row.
    ///
    /// `localizedStandardCompare` is Finder's comparison (case- and
    /// accent-insensitive, digits in numeric order), the one settings search
    /// uses too. Ids break ties so two rows that read the same never swap
    /// places between launches.
    static func resolveOrder(
        known: [AccountKey],
        storedOrder: [String],
        labels: [String: String]
    ) -> [AccountKey] {
        let knownSet = Set(known)
        var mentioned: Set<AccountKey> = []
        let stored = storedOrder.compactMap { id -> AccountKey? in
            guard
                let account = AccountKey(id: id),
                knownSet.contains(account),
                mentioned.insert(account).inserted
            else { return nil }
            return account
        }
        let remaining = knownSet.subtracting(mentioned).sorted { a, b in
            let left = rowName(for: a, labels: labels)
            let right = rowName(for: b, labels: labels)
            let comparison = left.localizedStandardCompare(right)
            if comparison == .orderedSame { return a.id < b.id }
            return comparison == .orderedAscending
        }
        return stored + remaining
    }

    /// The name a row reads as while sorting: a non-blank given name, else the
    /// provider's product name. `labels` holds what was stored for each
    /// account, including a removed extension's last known name.
    private static func rowName(for account: AccountKey, labels: [String: String]) -> String {
        guard
            let given = labels[account.id]?.trimmingCharacters(in: .whitespacesAndNewlines),
            !given.isEmpty
        else { return account.provider.displayName }
        return given
    }

    /// Moves an account one place up or down **among the shown ones**.
    /// Does nothing at the ends.
    ///
    /// Among the shown ones because that is the only list the Order group
    /// draws; a move that stepped over a switched-off one would change nothing
    /// visible.
    func move(_ account: AccountKey, by offset: Int) {
        var shown = shownAccounts
        guard
            let from = shown.firstIndex(of: account),
            shown.indices.contains(from + offset)
        else { return }

        shown.swapAt(from, from + offset)
        store(shownOrder: shown)
    }

    /// The shown accounts in the order given, then everything else in the
    /// order it already had. What is switched off keeps its place relative to
    /// its own kind, and comes back at the end of the rail when it is switched
    /// on again.
    private func store(shownOrder shown: [AccountKey]) {
        providerOrder = (shown + orderedAccounts.filter { !shown.contains($0) }).map(\.id)
    }

    /// Whether the rail is in an order somebody chose, rather than the one it
    /// ships with.
    ///
    /// Compared against the accounts themselves, not against whether anything
    /// is stored: dragging a row down and back up leaves a full stored list
    /// that equals the default, and "Reset order" would then do nothing.
    ///
    /// **Not `orderedAccounts != allAccounts`.** That compared against
    /// *declaration* order, which differs from the name-order default on a
    /// fresh install, so "Reset order" was enabled out of the box and did
    /// nothing. The question is whether a stored arrangement exists that still
    /// names something real.
    var hasCustomOrder: Bool {
        !providerOrder.compactMap(AccountKey.init(id:)).filter(allAccounts.contains).isEmpty
    }

    /// Back to declaration order.
    ///
    /// Clears the stored list rather than writing the default into it, so a
    /// provider added in a later version still arrives at the bottom instead of
    /// being pinned by a list written before it existed.
    func resetOrder() { providerOrder = [] }

    /// Drops an account into the place another one currently holds.
    ///
    /// Dragging *down* onto a row lands after it (the target moved up when the
    /// dragged row was lifted out); dragging *up* lands before it.
    func move(_ account: AccountKey, onto target: AccountKey) {
        guard account != target else { return }

        var shown = shownAccounts
        guard
            let from = shown.firstIndex(of: account),
            let to = shown.firstIndex(of: target)
        else { return }

        shown.remove(at: from)
        shown.insert(account, at: min(to, shown.count))
        store(shownOrder: shown)
    }

    var needsProviderSelection: Bool { shownAccounts.isEmpty }

    func selectProviders(_ providers: Set<Provider>) {
        guard !providers.isEmpty else { return }
        enabledAccounts.formUnion(providers.map(\.rawValue))
    }

    func isEnabled(_ account: AccountKey) -> Bool {
        enabledAccounts.contains(account.id)
    }

    func setEnabled(_ isEnabled: Bool, for account: AccountKey) {
        if isEnabled {
            enabledAccounts.insert(account.id)
        } else {
            enabledAccounts.remove(account.id)
        }
    }

    /// The accounts the rail is actually showing, in the user's order — which
    /// is what everything measuring or hit-testing the rail has to agree on.
    var shownAccounts: [AccountKey] { orderedAccounts.filter(isEnabled) }

    /// Adds an account Pulse has just signed in to, switched on and last in
    /// the rail. The slot is generated here so it can never collide with one
    /// that has been removed.
    @discardableResult
    func addAccount(_ provider: Provider, label: String, slot: String = UUID().uuidString) -> AccountKey {
        let account = ExtraAccount(provider: provider, slot: slot, label: label)
        extraAccounts.append(account)
        enabledAccounts.insert(account.id)
        return account.key
    }

    /// Forgets an account, and everything stored against it — a later account
    /// must never inherit a removed one's pinned window, route, colours, or
    /// any other per-account setting.
    ///
    /// **Add every new per-account store here.** `AppSettingsRemoveAccountTests`
    /// fails for the ones it knows about; a new one is only as safe as this
    /// list is complete.
    func removeAccount(_ account: AccountKey) {
        guard !account.isPrimary else { return }

        extraAccounts.removeAll { $0.key == account }
        // **The set refuses to go empty, and that put the removed account
        // straight back.** `enabledAccounts` restores its old value rather than
        // accept nothing, so deleting the only enabled account left a dangling
        // id and the rail drew nothing (`shownAccounts` filters real ones).
        // The account's provider takes its place.
        if enabledAccounts == [account.id] {
            enabledAccounts = [AccountKey(account.provider).id]
        } else {
            enabledAccounts.remove(account.id)
        }
        providerOrder.removeAll { $0 == account.id }
        pinnedWindows[account.id] = nil
        sources[account.id] = nil
        ringTints[account.id] = nil
        sessionBrowsers[account.id] = nil
        serverAddresses[account.id] = nil
        lowBalanceAlerts[account.id] = nil
        balanceBases[account.id] = nil
        balanceBudgets[account.id] = nil
        detailedCards.remove(account.id)
        cardParts[account.id] = nil
        quotaCurveWindows[account.id] = nil
        quotaCurveSpans[account.id] = nil
        robotAccounts.remove(account.id)
        robotColours[account.id] = nil
        robotFigures[account.id] = nil
        robotMaterials[account.id] = nil
        splitAccounts.remove(account.id)
        shownModelGroups[account.id] = nil
        if menuBarAccount == account.id { menuBarAccount = nil }
    }

    func rename(_ account: AccountKey, to label: String) {
        guard account.provider != .pulseExtension else { return }
        if account.isPrimary {
            accountNames[account.id] = label.isEmpty ? nil : label
            return
        }
        guard let index = extraAccounts.firstIndex(where: { $0.key == account }) else { return }
        extraAccounts[index].label = label
    }

    /// What is on the rail, for a command that must not disturb anything.
    ///
    /// **Reads and never writes**, which is why it is not `restored()`: that
    /// stamps `hasRun`, the offered list and the enabled set, applies the
    /// language and re-measures `PanelMetrics` — right once at launch, wrong for
    /// a status line running every few seconds.
    ///
    /// Nothing is defaulted either: an installation that never ran the app
    /// gets an empty rail, not a guess at what would be switched on.
    struct StoredRail: Sendable {
        /// Enabled accounts, in the order the rail draws them.
        let accounts: [AccountKey]
        /// What the user calls an account: a given name, or an extension's
        /// manifest name. Blank names are omitted.
        let labels: [String: String]
        /// The window each account's ring is pinned to, if any.
        let pinnedWindows: [String: String]
    }

    /// The stored rail, for `--json`. `defaults` is a parameter so tests can
    /// pass a throwaway suite instead of this Mac's own preferences.
    static func storedRail(defaults: UserDefaults = .standard) -> StoredRail {
        let extras = defaults.data(forKey: Key.extraAccounts)
            .flatMap { try? JSONDecoder().decode([ExtraAccount].self, from: $0) } ?? []
        // **Not scanned here.** A status line runs this every few seconds; the
        // app writes down what it found (account id to name) on each scan.
        let found = (defaults.dictionary(forKey: Key.extensionNames) as? [String: String] ?? [:])
            .compactMap { id, name in AccountKey(id: id).map { ($0, name) } }
            .filter { $0.0.provider == .pulseExtension }
            .sorted { $0.0.id < $1.0.id }
        let known = Provider.builtIn.flatMap { provider in
            [AccountKey(provider)] + extras.filter { $0.provider == provider }.map(\.key)
        } + found.map(\.0)

        let enabled = Set(defaults.stringArray(forKey: ProviderSelection.enabledKey) ?? [])
        // `uniqueKeysWithValues` **traps** on a duplicate, and this is built
        // from a file anyone can edit, in a command a status line runs every
        // few seconds. Elsewhere duplicates are tolerated (`label(for:)` takes
        // the first).
        let names = Dictionary(
            extras.map { ($0.id, $0.label) } + found.map { ($0.0.id, $0.1) }
                + (defaults.dictionary(forKey: Key.accountNames) as? [String: String] ?? [:]).map { ($0.key, $0.value) },
            uniquingKeysWith: { first, _ in first }
        )
        // The same pure ordering the panel uses: stored order first, then
        // anything it doesn't mention by row name. A provider added since a
        // stored list was written lands at the bottom instead of vanishing, and
        // a fresh install is alphabetical in both places.
        let ordered = Self.resolveOrder(
            known: known,
            storedOrder: defaults.stringArray(forKey: Key.providerOrder) ?? [],
            labels: names
        )

        return StoredRail(
            accounts: ordered.filter { enabled.contains($0.id) },
            labels: names.filter { !$0.value.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty },
            pinnedWindows: defaults.dictionary(forKey: Key.pinnedWindows) as? [String: String] ?? [:]
        )
    }

    /// The settings `init` has no parameter for: what discovery and the
    /// extensions folder found.
    func restoreAccounts(detected: Set<Provider>, suggested: Set<Provider>, scan: ExtensionCatalog.Scan) {
        detectedProviders = detected
        suggestedProviders = suggested
        extensions = scan.extensions
        extensionProblems = scan.problems
    }
}
