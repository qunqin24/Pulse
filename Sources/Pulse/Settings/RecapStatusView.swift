// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import SwiftUI

/// What a window made from the usage records shows until it has them, and `ready` once there is a deck with cards.
/// The recap window and the year in review's own window share it.
struct RecapStatusView<Ready: View>: View {
    let model: RecapWindowModel
    /// Switches reading on, for the button that says so.
    let turnOnReading: () -> Void
    @ViewBuilder let ready: (RecapDeck) -> Ready

    var body: some View {
        switch model.phase {
        case .needsReading:
            message(
                symbol: .chartBar,
                title: String.localized("The recap needs Token spend"),
                detail: String.localized("Pulse makes this from the usage records your AI tools keep on this Mac. Reading them can be turned off again under Token spend."),
                action: (String.localized("Turn on and continue"), turnOnReading)
            )
        case .loading:
            loading
        case .failed:
            message(
                symbol: .triangleAlert,
                title: String.localized("The records could not be read."),
                detail: nil,
                action: (String.localized("Retry"), { model.start() })
            )
        case .ready:
            if let deck = model.deck, !deck.cards.isEmpty {
                ready(deck)
            } else if model.isBuilding {
                ProgressView().controlSize(.small)
            } else {
                message(
                    symbol: .inbox,
                    title: String.localized("No records for \(model.period.title)"),
                    detail: String.localized("Nothing in this Mac's usage records falls in this period."),
                    action: nil
                )
            }
        }
    }

    func message(
        symbol: PulseSymbol, title: String, detail: String?, action: (title: String, run: () -> Void)?
    ) -> some View {
        VStack(spacing: 10) {
            PulseIcon(symbol: symbol, size: 36)
            Text(title)
                .font(.system(size: 15, weight: .semibold))
                .multilineTextAlignment(.center)
            if let detail {
                Text(detail)
                    .font(.system(size: 12))
                    .foregroundStyle(.secondary)
                    .multilineTextAlignment(.center)
                    .fixedSize(horizontal: false, vertical: true)
            }
            if let action {
                Button(action.title, action: action.run)
                    .padding(.top, 4)
            }
        }
        .frame(maxWidth: 340)
        .padding(24)
    }

    /// The read, honestly: which store it is on and how far through the list,
    /// and how long the first one can take. A bar only once there is a number
    /// to put on it.
    private var loading: some View {
        VStack(spacing: 10) {
            if let progress = model.readProgress {
                ProgressView(value: Double(progress.index), total: Double(max(progress.total, 1)))
                    .frame(width: 220)
                Text(localized: "Reading \(progress.agent)…")
                    .font(.system(size: 13))
                Text(verbatim: "\(progress.index + 1)/\(progress.total)")
                    .font(.system(size: 11).monospacedDigit())
                    .foregroundStyle(.secondary)
            } else {
                ProgressView().controlSize(.small)
                Text(localized: "Reading…")
                    .font(.system(size: 13))
            }
            Text(localized: "The first read of a long history can take a minute or two.")
                .font(.system(size: 11))
                .foregroundStyle(.secondary)
                .multilineTextAlignment(.center)
                .fixedSize(horizontal: false, vertical: true)
                .frame(maxWidth: 280)
                .padding(.top, 4)
        }
        .padding(24)
    }
}
