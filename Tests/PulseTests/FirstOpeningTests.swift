import Foundation
import Testing
@testable import Pulse

/// The day Pulse was first opened. See `Docs/architecture.md`.
struct FirstOpeningTests {
    private let now = FirstOpening.published.addingTimeInterval(120 * 86400)
    private func day(_ n: Double) -> Date { FirstOpening.published.addingTimeInterval(n * 86400) }

    @Test("The earliest trace that can be true, or now")
    func earliest() {
        #expect(FirstOpening.earliest(of: [day(30), day(2)], now: now) == day(2))
        #expect(FirstOpening.earliest(of: [nil, day(30)], now: now) == day(30))
        #expect(FirstOpening.earliest(of: [nil, nil], now: now) == now)
        #expect(FirstOpening.earliest(of: [day(-1), day(130)], now: now) == now, "a wrong clock is no evidence")
        #expect(FirstOpening.earliest(of: [day(-1), day(9)], now: now) == day(9))
    }

    @Test("Pulse is published on 30 August 2026 wherever that day begins first")
    func published() {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(secondsFromGMT: 14 * 3600)!
        #expect(calendar.dateComponents([.year, .month, .day, .hour], from: FirstOpening.published)
            == DateComponents(year: 2026, month: 8, day: 30, hour: 0))
    }

    @Test("A fresh copy records today, once; later launches do not move it")
    func fresh() {
        let (defaults, cleanup) = TestDefaults.make("FirstOpening")
        defer { cleanup() }
        let missing = URL.temporaryDirectory.appending(path: "Pulse-\(UUID().uuidString)")
        FirstOpening.note(now: now, folder: missing, defaults: defaults)
        #expect(FirstOpening.date(in: defaults) == now)
        FirstOpening.note(now: now.addingTimeInterval(86400), folder: missing, defaults: defaults)
        #expect(FirstOpening.date(in: defaults) == now)
    }

    @Test("An older copy is dated by its folder, or by the star request where that is earlier")
    func older() throws {
        let folder = URL.temporaryDirectory.appending(path: "Pulse-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        try FileManager.default.setAttributes([.creationDate: day(3)], ofItemAtPath: folder.path)
        for (since, expected) in [(nil, day(3)), (day(40), day(3)), (day(1), day(1))] as [(Date?, Date)] {
            let (defaults, cleanup) = TestDefaults.make("FirstOpening")
            defer { cleanup() }
            if let since { defaults.set(since, forKey: StarRequest.Key.since) }
            FirstOpening.note(now: now, folder: folder, defaults: defaults)
            let noted = try #require(FirstOpening.date(in: defaults))
            #expect(abs(noted.timeIntervalSince(expected)) < 1)
        }
    }
}
