import Foundation
import Testing
@testable import Pulse

/// The rail's order, which two places depend on agreeing: the panel draws
/// from it and the click handler indexes into it. A ring drawn at one
/// position and refreshed from another is a fault nobody reports clearly,
/// so the ordering lives in one function and is pinned here.
@Suite("Rail slots")
struct RailSlotTests {
    private func window(_ id: String, scope: String?, used: Double = 0.5) -> UsageWindow {
        UsageWindow(
            id: id,
            kind: .fiveHour,
            scope: scope,
            usedFraction: used,
            windowSeconds: 5 * 3_600,
            resetsAt: nil
        )
    }

    private func usage(_ account: AccountKey, _ windows: [UsageWindow]) -> ProviderUsage {
        ProviderUsage(
            account: account,
            windows: windows,
            observedAt: Date(),
            state: .live,
            plan: nil,
            creditBalance: nil
        )
    }

    private let antigravity = AccountKey(.antigravity)
    private let codex = AccountKey(.codex)

    private var twoGroups: [UsageWindow] {
        [
            window("g5", scope: "Gemini"),
            window("g7", scope: "Gemini"),
            window("t5", scope: "Third-party"),
        ]
    }

    /// Eighty-odd rows in the order the enum happens to be written in is a list
    /// you have to scan; by name it is one you can look in.
    @Test("With nothing arranged, accounts come out in name order")
    func theDefaultOrderIsByName() {
        let names = AppSettings(providerOrder: []).orderedAccounts.map(\.provider.displayName)

        #expect(names == names.sorted { $0.localizedStandardCompare($1) == .orderedAscending })
        // Not declaration order, where Claude Code comes first.
        #expect(names.first != Provider.builtIn.first?.displayName)
        #expect(names.count == Provider.builtIn.count)
    }

    /// An arrangement somebody made is theirs, and is not to be re-sorted
    /// under them.
    @Test("A stored arrangement is kept, and what it does not mention follows in name order")
    func aStoredArrangementSurvives() {
        let settings = AppSettings(providerOrder: [
            AccountKey(.volcengine).id, AccountKey(.codex).id,
        ])
        let order = settings.orderedAccounts.map(\.provider)

        #expect(Array(order.prefix(2)) == [.volcengine, .codex])

        let rest = order.dropFirst(2).map(\.displayName)
        #expect(rest == rest.sorted { $0.localizedStandardCompare($1) == .orderedAscending })
        #expect(!rest.contains("Volcengine"))
    }

    /// An added account is sorted by what is written on its row, which is the
    /// label its owner gave it rather than the provider behind it.
    @Test("An added account sorts by its own label")
    func addedAccountsSortByLabel() {
        let extra = ExtraAccount(provider: .claudeCode, slot: "work", label: "Aardvark")
        let settings = AppSettings(extraAccounts: [extra], providerOrder: [])

        #expect(settings.orderedAccounts.first == extra.key)
    }

    /// A control that is enabled and does nothing is the one thing a control
    /// must never be. `hasCustomOrder` compared the shown order against
    /// *declaration* order, and once the default became name order the two
    /// differ on a fresh install — so "Reset order" was live out of the box.
    @Test("Reset order is offered only when there is an arrangement to reset")
    func resetIsOfferedOnlyWhenThereIsSomethingToReset() {
        #expect(AppSettings(providerOrder: []).hasCustomOrder == false)
        #expect(AppSettings(providerOrder: [AccountKey(.codex).id]).hasCustomOrder)
        // An arrangement naming only accounts that no longer exist is not one.
        #expect(AppSettings(providerOrder: ["nothing.like.this"]).hasCustomOrder == false)
    }

    @Test("An account that is not split gets exactly one slot")
    func unsplitAccountIsOneSlot() {
        let slots = RailSlot.rail(
            for: [antigravity, codex],
            isSplit: { _ in false },
            groups: { _ in ["Gemini", "Third-party"] }
        )

        #expect(slots.map(\.id) == [antigravity.id, codex.id])
        #expect(slots.allSatisfy { $0.group == nil })
    }

    @Test("A split account becomes one slot per group, in the provider's order")
    func splitAccountBecomesOneSlotPerGroup() {
        let slots = RailSlot.rail(
            for: [antigravity, codex],
            isSplit: { $0 == self.antigravity },
            groups: { _ in ["Gemini", "Third-party"] }
        )

        #expect(slots.count == 3)
        #expect(slots[0].account == antigravity)
        #expect(slots[0].group == "Gemini")
        #expect(slots[1].group == "Third-party")
        // The split stays local to the account that asked for it.
        #expect(slots[2] == RailSlot(codex))
    }

    /// Before the first answer there is nothing to split by. Two empty rings
    /// that may never fill are worse than one that becomes two a moment later.
    @Test("A split account with nothing to split by keeps its single slot")
    func splitWithoutGroupsStaysWhole() {
        for groups in [[], ["Gemini"]] {
            let slots = RailSlot.rail(
                for: [antigravity],
                isSplit: { _ in true },
                groups: { _ in groups }
            )

            #expect(slots == [RailSlot(antigravity)])
        }
    }

    @Test("Slot ids are unique per group, so SwiftUI keeps the rings apart")
    func slotIDsAreDistinct() {
        let slots = RailSlot.rail(
            for: [antigravity],
            isSplit: { _ in true },
            groups: { _ in ["Gemini", "Third-party"] }
        )

        #expect(Set(slots.map(\.id)).count == 2)
        #expect(slots[0].id != antigravity.id)
    }

    @Test("Model groups come back in the provider's order, deduplicated")
    func modelGroupsKeepProviderOrder() {
        let groups = RailSlot.modelGroups(of: usage(antigravity, twoGroups))

        #expect(groups == ["Gemini", "Third-party"])
    }

    /// Every other provider reports one pool. Unscoped windows must not turn
    /// into a nameless group, or a provider that never asked to be split
    /// would be.
    @Test("Windows without a scope produce no groups")
    func unscopedWindowsProduceNoGroups() {
        let reading = usage(codex, [window("5h", scope: nil), window("weekly", scope: nil)])

        #expect(RailSlot.modelGroups(of: reading).isEmpty)
    }

    /// Splitting a mixed reading would file every window under a scope and
    /// leave the unscoped ones belonging to no ring — gone from the rail and
    /// from every card. Staying whole is the honest answer.
    @Test("A reading that mixes scoped and unscoped windows is not split")
    func mixedScopesDoNotSplit() {
        let mixed = usage(antigravity, [
            window("g5", scope: "Gemini"),
            window("t5", scope: "Third-party"),
            window("credits", scope: nil),
        ])

        #expect(RailSlot.modelGroups(of: mixed).isEmpty)

        let slots = RailSlot.rail(
            for: [antigravity],
            isSplit: { _ in true },
            groups: { _ in RailSlot.modelGroups(of: mixed) }
        )
        #expect(slots == [RailSlot(antigravity)])
    }

    /// The rail's own budget reserves `modelGroupCount` per split account and
    /// `PanelMetrics` sizes the rail from that, so a group past it cannot be
    /// drawn. Taking the first three would leave the fourth belonging to no
    /// ring and gone from every card, so the account stays whole instead.
    @Test("More groups than the rail budgeted for leaves the account whole")
    func tooManyGroupsStayWhole() {
        let slots = RailSlot.rail(
            for: [antigravity],
            isSplit: { _ in true },
            groups: { _ in ["Gemini", "Third-party", "Gemini 4 Argon", "Something new"] }
        )

        #expect(slots == [RailSlot(antigravity)])
        // Not silently truncated to the budget.
        #expect(slots.count != Provider.antigravity.modelGroupCount)
    }

    /// The invariant the panel window depends on: what the controller measures
    /// its rects from and what the view draws are the same list, so a click
    /// lands on the ring it looks like it landed on.
    @Test("Exactly the budgeted number of groups is what splits")
    func theBudgetedCountSplits() {
        let slots = RailSlot.rail(
            for: [antigravity],
            isSplit: { _ in true },
            groups: { _ in ["Gemini", "Third-party", "Gemini 4 Argon"] }
        )

        #expect(slots.count == Provider.antigravity.modelGroupCount)
    }

    /// Antigravity's third allowance, Gemini 4 Argon's week, left a split
    /// account whole while the budget was two (#106).
    @Test("Three groups split into three rings")
    func threeGroupsSplit() {
        let slots = RailSlot.rail(
            for: [antigravity],
            isSplit: { _ in true },
            groups: { _ in ["Gemini", "Claude and GPT", "Gemini 4 Argon"] }
        )

        #expect(slots.map(\.group) == ["Gemini", "Claude and GPT", "Gemini 4 Argon"])
    }

    @Test("Only the groups chosen to show get a ring, in the reading's order; one is enough")
    func chosenGroupsOnly() {
        let reading = ["Gemini", "Claude and GPT", "Gemini 4 Argon"]
        let two = RailSlot.rail(for: [antigravity], isSplit: { _ in true }, groups: { _ in reading },
                                shown: { _ in ["Gemini 4 Argon", "Gemini"] })
        #expect(two.map(\.group) == ["Gemini", "Gemini 4 Argon"])

        let one = RailSlot.rail(for: [antigravity], isSplit: { _ in true }, groups: { _ in reading },
                                shown: { _ in ["Gemini"] })
        #expect(one == [RailSlot(antigravity, group: "Gemini")])
    }

    @Test("A choice matching nothing the reading carries keeps the account whole")
    func staleChoiceStaysWhole() {
        let slots = RailSlot.rail(for: [antigravity], isSplit: { _ in true },
                                  groups: { _ in ["Gemini", "Claude and GPT"] },
                                  shown: { _ in ["Renamed since"] })
        #expect(slots == [RailSlot(antigravity)])
    }
}

/// The panel and `--json` share one ordering rule (`AppSettings.resolveOrder`):
/// before anybody arranges the rail both are alphabetical by row name, and a
/// stored arrangement is kept by both. Uses throwaway preferences throughout.
@Suite("Account order")
@MainActor
struct AccountOrderTests {
    private func withSettings(_ body: (UserDefaults, AppSettings) throws -> Void) rethrows {
        let (defaults, cleanup) = TestDefaults.make("accountOrder")
        defer { cleanup() }
        try body(defaults, AppSettings(defaults: defaults))
    }

    private func extensionAccount(_ id: String, name: String) -> PulseExtension {
        PulseExtension(
            id: id,
            name: name,
            directory: URL(fileURLWithPath: "/tmp/\(id)"),
            executable: URL(fileURLWithPath: "/tmp/\(id)/run"),
            timeout: 5
        )
    }

    @Test("Without a manual order the panel and --json agree after renames, added accounts and extensions")
    func defaultOrderAgrees() {
        withSettings { defaults, settings in
            let codex = AccountKey(.codex)
            let found = self.extensionAccount("acme", name: "Beta Extension")
            settings.apply(ExtensionCatalog.Scan(extensions: [found]))
            settings.setEnabled(true, for: found.account)
            let extra = settings.addAccount(.claudeCode, label: "Zebra Account")
            settings.rename(codex, to: "Aardvark Primary")

            #expect(settings.orderedAccounts.first == codex)
            let stored = AppSettings.storedRail(defaults: defaults)
            #expect(settings.shownAccounts == stored.accounts)
            #expect(stored.labels[codex.id] == "Aardvark Primary")
            #expect(stored.labels[extra.id] == "Zebra Account")
            #expect(stored.labels[found.account.id] == "Beta Extension")

            // Renaming an added account moves it by its new label in both.
            settings.rename(extra, to: "Aardvark Extra")
            #expect(settings.orderedAccounts.first == extra)
            #expect(AppSettings.storedRail(defaults: defaults).accounts.first == extra)

            // A manifest name change moves an extension the same way.
            let renamed = extensionAccount("acme", name: "Aardvark Extension")
            settings.apply(ExtensionCatalog.Scan(extensions: [renamed]))
            #expect(settings.orderedAccounts.first == renamed.account)
            let afterExtension = AppSettings.storedRail(defaults: defaults)
            #expect(afterExtension.accounts.first == renamed.account)
            #expect(afterExtension.labels[renamed.account.id] == "Aardvark Extension")
            #expect(afterExtension.accounts == settings.shownAccounts)

            // Renaming both back to nothing falls back to the provider's name.
            settings.rename(codex, to: "   ")
            #expect(settings.label(for: codex) == "Codex")
            #expect(settings.orderedAccounts == AppSettings.storedRail(defaults: defaults).accounts)
        }
    }

    @Test("A manual order is kept by both, and new accounts follow in name order")
    func manualOrderAgrees() {
        withSettings { defaults, settings in
            let codex = AccountKey(.codex)
            let found = self.extensionAccount("acme", name: "Acme Quota")
            settings.apply(ExtensionCatalog.Scan(extensions: [found]))
            settings.setEnabled(true, for: found.account)
            let extra = settings.addAccount(.claudeCode, label: "Work")

            // Unknown ids and repeats are ignored rather than duplicating rows.
            settings.providerOrder = [
                codex.id, "not-an-account", codex.id, extra.id, found.account.id,
            ]
            let panel = settings.orderedAccounts
            let stored = AppSettings.storedRail(defaults: defaults)
            #expect(panel == stored.accounts)
            #expect(Array(panel.prefix(3)) == [codex, extra, found.account])
            #expect(panel.count == settings.allAccounts.count)
            #expect(Set(panel).count == panel.count)

            // A rename does not move a row out of its chosen place.
            settings.rename(codex, to: "Zzz Manual")
            #expect(settings.orderedAccounts.first == codex)
            #expect(AppSettings.storedRail(defaults: defaults).accounts.first == codex)

            // An account added after the order joins the named remainder.
            let late = settings.addAccount(.codex, label: "Aardvark Late")
            #expect(settings.orderedAccounts.first == codex)
            #expect(settings.orderedAccounts[3] == late)
            #expect(settings.orderedAccounts == AppSettings.storedRail(defaults: defaults).accounts)

            // Clearing the order puts both back into name order.
            settings.resetOrder()
            #expect(settings.orderedAccounts.first == late)
            #expect(AppSettings.storedRail(defaults: defaults).accounts == settings.orderedAccounts)
        }
    }
}
