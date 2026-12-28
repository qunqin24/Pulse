// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import SwiftUI

/// The way into the year in review: at the top of every settings pane while it is offered (`YearRecapPage.year`).
/// Lime, the brand's own colour and nothing else in the window's, so it is the first thing seen.
struct YearRecapBanner: View {
    let year: Int
    let play: () -> Void
    /// Takes it off the panes for this year. The menus keep their item.
    let dismiss: () -> Void

    var body: some View {
        HStack(spacing: 14) {
            PulseIcon(symbol: .calendar, size: 26, color: RecapColor.ink)
                .accessibilityHidden(true)

            VStack(alignment: .leading, spacing: 3) {
                Text(localized: "\(String(year)) Year in Review")
                    .font(.system(size: 17, weight: .heavy))
                Text(localized: "See what you and AI did this past year. Open until January 30.")
                    .font(.system(size: 12, weight: .medium))
                    .foregroundStyle(RecapColor.limeInk)
                    .fixedSize(horizontal: false, vertical: true)
            }
            .foregroundStyle(RecapColor.ink)
            .frame(maxWidth: .infinity, alignment: .leading)

            Button(action: play) {
                HStack(spacing: 6) {
                    PulseIcon(symbol: .play, size: 14, color: RecapColor.lime)
                    Text(localized: "Play").font(.system(size: 13, weight: .bold)).foregroundStyle(RecapColor.lime)
                }
                .padding(.horizontal, 16)
                .padding(.vertical, 8)
                .background(RecapColor.ink, in: .capsule)
                .contentShape(.capsule)
            }
            .buttonStyle(.plain)
            .fixedSize()

            Button(action: dismiss) {
                PulseIcon(symbol: .x, size: 13, color: RecapColor.limeInk)
            }
            .buttonStyle(.plain)
            .help(String.localized("Close"))
            .accessibilityLabel(String.localized("Close"))
        }
        .padding(.horizontal, 18)
        .padding(.vertical, 16)
        .background(RecapColor.lime, in: .rect(cornerRadius: 12, style: .continuous))
    }
}

#Preview("Year in review") {
    YearRecapBanner(year: 2026, play: {}, dismiss: {})
        .padding(24)
        .frame(width: 680)
}
