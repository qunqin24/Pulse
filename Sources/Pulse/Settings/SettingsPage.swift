// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import SwiftUI

/// One page of the settings window: a pane in its own scroll view, under the
/// banners every pane carries. `PageDeck` keeps it after it is left.
struct SettingsPage: View {
    let pane: SettingsPane
    let store: UsageStore
    let settings: AppSettings
    let placement: PanelPlacement
    let update: AppUpdate
    let alerts: UsageAlerts
    let shortcuts: GlobalShortcutMonitor
    let navigation: SettingsNavigation
    let spend: SpendPaneModel
    let history: AccountHistoryModel
    let flows: AccountFlows
    let powerTest: PowerTestModel
    let openRecap: @MainActor (Recap.Period) -> Void
    let openYearRecap: @MainActor (Int) -> Void

    @Environment(\.pageActivity) private var activity

    var body: some View {
        ScrollViewReader { proxy in
            ScrollView {
                VStack(spacing: 0) {
                    // The page's top, for a link or a step back to scroll to. Outside
                    // the stack, whose spacing would leave a gap under it.
                    // The pane's name is the window's title, in the toolbar,
                    // as System Settings has it; it used to be drawn here too.
                    Color.clear.frame(height: 0)
                        .id("heading")

                    VStack(alignment: .leading, spacing: 22) {
                        if let year = navigation.yearRecap {
                            YearRecapBanner(year: year) { openYearRecap(year) } dismiss: {
                                settings.yearRecapBannerClosed = year
                                navigation.yearRecap = nil
                            }
                        }

                        // Above every pane, for as long as this window stays
                        // open (`StarRequest`).
                        if navigation.showsStarRequest {
                            StarRequestBanner { navigation.showsStarRequest = false }
                        }

                        content(scroll: proxy)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    // Less above than at the sides: the title bar has room of its own.
                    .padding([.horizontal, .bottom], 24)
                    .padding(.top, 12)
                }
            }
            .background(.windowBackground)
            .onChange(of: activity?.requestID) { proxy.scrollTo("heading", anchor: .top) }
        }
    }

    @ViewBuilder private func content(scroll: ScrollViewProxy) -> some View {
        switch pane {
        case .appearance: AppearancePane(settings: settings)
        case .rings: RingsPane(settings: settings)
        case .placement: PlacementPane(settings: settings, placement: placement)
        case .utilities: UtilitiesPane(settings: settings) { navigation.open($0) }
        case .utility(let tool): UtilityPane(tool: tool, settings: settings)
        case .general: GeneralPane(settings: settings, shortcuts: shortcuts)
        case .notifications: NotificationsPane(store: store, settings: settings, alerts: alerts)
        case .network: NetworkPane(store: store, settings: settings)
        case .experimental: ExperimentalPane(settings: settings)
        case .account(let account):
            AccountPane(
                account: account, store: store, settings: settings, alerts: alerts,
                navigation: navigation, history: history, flows: flows,
                requestSpendRescan: { spend.spendRescan += 1 }, scroll: scroll
            )
        case .spend:
            TokenSpendPane(settings: settings, model: spend, openRecap: openRecap, scroll: scroll)
        case .about: AboutPane(update: update, powerTest: powerTest)
        case .integrations: DeveloperIntegrationsView(settings: settings)
        case .extensions:
            ExtensionsSettingsView(settings: settings) { navigation.pane = .account($0) }
        }
    }
}
