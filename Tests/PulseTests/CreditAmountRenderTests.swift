import AppKit
import SwiftUI
import Testing
@testable import Pulse

/// Opt-in visual check of Qoder's credit amounts beside each row's name (#88):
/// PULSE_CREDIT_AMOUNTS_PREVIEW=/tmp/credit-amounts swift test --filter CreditAmountRenderTests
@Suite("Credit amount render", .serialized)
@MainActor
struct CreditAmountRenderTests {
    @Test(.enabled(if: ProcessInfo.processInfo.environment["PULSE_CREDIT_AMOUNTS_PREVIEW"] != nil))
    func renderQoderParts() throws {
        let folder = URL(fileURLWithPath: try #require(ProcessInfo.processInfo.environment["PULSE_CREDIT_AMOUNTS_PREVIEW"]))
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { LocalizationSource.use(.system) }

        // The issue's own account: the parts add up to the total.
        func window(_ id: String, _ kind: UsageWindow.Kind, used: Double, limit: Double) -> UsageWindow {
            UsageWindow(id: id, kind: kind, scope: nil, usedFraction: used / limit,
                        windowSeconds: 30 * 86_400, resetsAt: nil, reportsLength: false,
                        amounts: .init(used: used, remaining: limit - used, limit: limit))
        }
        let usage = ProviderUsage(
            account: AccountKey(.qoder),
            windows: [
                window("qoder.credits", .credits, used: 6_119, limit: 14_700),
                window("qoder.plan", .planCredits, used: 157, limit: 6_000),
                window("qoder.pack", .topUp, used: 1_951, limit: 2_700),
                window("qoder.dedicated", .dedicatedCredits, used: 4_011, limit: 6_000),
            ],
            observedAt: Date(), state: .live, plan: "Pro", creditBalance: nil
        )
        // The detailed card's credit section (`QoderCreditSection`), over a
        // made-up month.
        let calendar = Calendar.current
        let from = calendar.date(byAdding: .day, value: -30, to: calendar.startOfDay(for: Date()))!
        let records = (0..<31).map { day in
            QoderClient.HistoryReply.Record(
                beginAt: calendar.date(byAdding: .day, value: day, to: from)!.addingTimeInterval(36_000),
                credits: day % 4 == 0 ? 0 : Double(day % 7) * 1.5, originalCredits: Double((day * 37) % 260))
        }
        let credits = QoderCreditDays(records: records, from: from, calendar: calendar)

        let languages: [(String, AppLanguage)] = [
            ("en", .english), ("zh-Hans", .chineseSimplified), ("zh-Hant", .chineseTraditional),
            ("ja", .japanese), ("ko", .korean), ("ru", .russian),
        ]
        let wasDetailed = PanelMetrics.showsDetailedCard
        PanelMetrics.showDetailedCard(true)
        defer { PanelMetrics.showDetailedCard(wasDetailed) }
        for (name, language) in languages {
            LocalizationSource.use(language)
            var remainingBody: Data?
            for remaining in [true, false] {
                let view = UsageDetailCard(
                    usage: usage, edge: .right, showsRemaining: remaining, showsAmounts: true,
                    parts: [.figures, .chart], qoderCredits: credits,
                    pointerCenter: DetailCardLayout.estimatedHeight / 2
                )
                .padding(20)
                .background(.gray)
                .environment(\.colorScheme, .dark)
                let url = folder.appendingPathComponent("\(name)-\(remaining ? "left" : "used").png")
                let body = try capture(view, to: url)
                if remaining { remainingBody = body }
                else { #expect(body != remainingBody, "The scrollable rows must change direction in \(name)") }
            }
        }
    }

    /// ImageRenderer omits the AppKit scroll view and can export a header
    /// over an empty card. Host it offscreen and compare the middle rows.
    private func capture(_ view: some View, to url: URL) throws -> Data {
        let host = NSHostingView(rootView: view)
        let window = NSWindow(contentRect: CGRect(origin: .zero, size: host.fittingSize),
                              styleMask: .borderless, backing: .buffered, defer: false)
        window.appearance = NSAppearance(named: .darkAqua)
        window.contentView = host
        defer { window.contentView = nil }
        host.layoutSubtreeIfNeeded()
        RunLoop.current.run(until: Date().addingTimeInterval(0.3))
        window.setContentSize(host.fittingSize)
        host.layoutSubtreeIfNeeded()
        let rep = try #require(host.bitmapImageRepForCachingDisplay(in: host.bounds))
        host.cacheDisplay(in: host.bounds, to: rep)
        try #require(rep.representation(using: .png, properties: [:])).write(to: url)
        let third = rep.pixelsHigh / 3
        let middle = CGRect(x: 0, y: third, width: rep.pixelsWide, height: third)
        let rows = try #require(rep.cgImage?.cropping(to: middle))
        return try #require(NSBitmapImageRep(cgImage: rows).representation(using: .png, properties: [:]))
    }
}
