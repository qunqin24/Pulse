import AppKit
import SwiftUI
import Testing
@testable import Pulse

extension PanelGlobalsSuite {
    /// Qoder's card section draws its figures and chart from their own parts,
    /// so every one of the four combinations has its own height inside the same
    /// `activityHeight` budget.
    @MainActor
    @Suite("Qoder credit section parts", .serialized)
    struct QoderCreditSectionTests {
        private func credits() -> QoderCreditDays {
            let now = Date(timeIntervalSince1970: 1_000_000)
            let calendar = Calendar(identifier: .gregorian)
            let from = calendar.date(byAdding: .day, value: -(QoderCreditDays.span - 1),
                                     to: calendar.startOfDay(for: now))!
            let record = QoderClient.HistoryReply.Record(
                beginAt: now, credits: 3, originalCredits: 5
            )
            return QoderCreditDays(records: [record], from: from, now: now, calendar: calendar)
        }

        private func height(_ parts: Set<CardPart>) -> CGFloat {
            let host = NSHostingView(rootView: QoderCreditSection(credits: credits(), parts: parts))
            return host.fittingSize.height
        }

        @Test("Figures and chart appear independently in all four combinations")
        func fourCombinations() {
            let spacing = DetailCardLayout.activitySpacing
            let frame = 1 + DetailCardLayout.figureLabelHeight + DetailCardLayout.footnoteHeight + 2 * spacing
            let figures = spacing + DetailCardLayout.figuresHeight
            let chart = spacing + DetailCardLayout.chartHeight

            let both = height([.figures, .chart])
            let figuresOnly = height([.figures])
            let chartOnly = height([.chart])
            let neither = height([])

            #expect(abs(both - (frame + figures + chart)) < 0.75)
            #expect(abs(figuresOnly - (frame + figures)) < 0.75)
            #expect(abs(chartOnly - (frame + chart)) < 0.75)
            #expect(neither < 0.75)
            // Each part adds exactly its own row, not the other's.
            #expect(abs((both - figuresOnly) - chart) < 0.75)
            #expect(abs((both - chartOnly) - figures) < 0.75)
            // The detailed card's existing budget still covers the whole section.
            #expect(both <= DetailCardLayout.activityHeight)
        }
    }
}
