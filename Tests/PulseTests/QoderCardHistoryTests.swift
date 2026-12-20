import Foundation
import Testing
@testable import Pulse

/// Holds each Qoder history request until the test answers it, so the order
/// two reads finish can be chosen rather than raced.
private actor QoderFetchStub {
    struct Ask: Equatable, Sendable {
        let cookie: String
        let site: QoderSite
    }

    private var requests: [Ask] = []
    private var pending: [(Ask, CheckedContinuation<QoderCreditDays?, Never>)] = []
    private var waiters: [(Int, CheckedContinuation<Void, Never>)] = []

    func fetch(cookie: String, site: QoderSite) async -> QoderCreditDays? {
        let ask = Ask(cookie: cookie, site: site)
        requests.append(ask)
        let count = requests.count
        let ready = waiters.filter { $0.0 <= count }
        waiters.removeAll { $0.0 <= count }
        ready.forEach { $0.1.resume() }
        return await withCheckedContinuation { continuation in
            pending.append((ask, continuation))
        }
    }

    func waitForRequests(_ count: Int) async {
        guard requests.count < count else { return }
        await withCheckedContinuation { continuation in
            waiters.append((count, continuation))
        }
    }

    func asked() -> [Ask] { requests }

    @discardableResult
    func answer(cookie: String, site: QoderSite, with credits: QoderCreditDays?) -> Bool {
        guard let index = pending.firstIndex(where: {
            $0.0.cookie == cookie && $0.0.site == site
        }) else { return false }
        let continuation = pending.remove(at: index).1
        continuation.resume(returning: credits)
        return true
    }
}

private func qoderCredits(used: Double) -> QoderCreditDays {
    let now = Date()
    let calendar = Calendar.current
    let from = calendar.date(byAdding: .day, value: -(QoderCreditDays.span - 1),
                             to: calendar.startOfDay(for: now))!
    let record = QoderClient.HistoryReply.Record(beginAt: now, credits: 0, originalCredits: used)
    return QoderCreditDays(records: [record], from: from, now: now, calendar: calendar)
}

@MainActor
private func waitUntil(_ what: String, _ condition: @MainActor () -> Bool) async {
    for _ in 0..<500 {
        if condition() { return }
        try? await Task.sleep(for: .milliseconds(1))
    }
    Issue.record("Timed out waiting for \(what)")
}

@MainActor
private func settle() async {
    try? await Task.sleep(for: .milliseconds(20))
}

/// Qoder's history card and settings read: a read replaced by another source
/// is not swallowed, old figures do not survive a source change or a removed
/// session, and an answer arriving late cannot overwrite the current one.
@Suite("Qoder card and settings history")
@MainActor
struct QoderCardHistoryTests {
    @Test("Changing site replaces an in-flight card read and ignores the old answer")
    func siteChangeReplacesInFlightCardRead() async {
        let stub = QoderFetchStub()
        let ledgers = CardLedgers(qoderFetch: { cookie, site in
            await stub.fetch(cookie: cookie, site: site)
        })
        let a = qoderCredits(used: 11)
        let b = qoderCredits(used: 22)

        ledgers.readQoderCredits(cookie: "sid=a", site: .china)
        await stub.waitForRequests(1)
        // The same source while that read is out asks nothing more.
        ledgers.readQoderCredits(cookie: "sid=a", site: .china)
        await settle()
        let firstAsks = await stub.asked()
        #expect(firstAsks.count == 1)

        // Site changes while A is still out: B is asked now, not swallowed.
        ledgers.readQoderCredits(cookie: "sid=b", site: .international)
        await stub.waitForRequests(2)
        #expect(ledgers.qoderCredits == nil)
        let asked = await stub.asked()
        #expect(asked == [
            .init(cookie: "sid=a", site: .china),
            .init(cookie: "sid=b", site: .international),
        ])

        let answeredB = await stub.answer(cookie: "sid=b", site: .international, with: b)
        #expect(answeredB)
        await waitUntil("B's month") { ledgers.qoderCredits == b }

        // A's answer arrives late: it must not replace B's month.
        let answeredA = await stub.answer(cookie: "sid=a", site: .china, with: a)
        #expect(answeredA)
        await settle()
        #expect(ledgers.qoderCredits == b)

        // Same source, still fresh: asking again sends no third request.
        ledgers.readQoderCredits(cookie: "sid=b", site: .international)
        await settle()
        let finalAsked = await stub.asked()
        #expect(finalAsked.count == 2)
    }

    @Test("Another site drops the old month before its own answer")
    func siteChangeDropsOldFigures() async {
        let stub = QoderFetchStub()
        let ledgers = CardLedgers(qoderFetch: { cookie, site in
            await stub.fetch(cookie: cookie, site: site)
        })
        let a = qoderCredits(used: 11)
        let b = qoderCredits(used: 22)

        ledgers.readQoderCredits(cookie: "sid=a", site: .china)
        await stub.waitForRequests(1)
        let answeredA = await stub.answer(cookie: "sid=a", site: .china, with: a)
        #expect(answeredA)
        await waitUntil("A's month") { ledgers.qoderCredits == a }

        ledgers.readQoderCredits(cookie: "sid=b", site: .international)
        await stub.waitForRequests(2)
        #expect(ledgers.qoderCredits == nil)

        let answeredB = await stub.answer(cookie: "sid=b", site: .international, with: b)
        #expect(answeredB)
        await waitUntil("B's month") { ledgers.qoderCredits == b }
        #expect(ledgers.qoderCredits == b)
    }

    @Test("No session drops the card's month and fences off a read still out")
    func noSessionClearsOldFigures() async {
        let stub = QoderFetchStub()
        let ledgers = CardLedgers(qoderFetch: { cookie, site in
            await stub.fetch(cookie: cookie, site: site)
        })
        let old = qoderCredits(used: 11)

        // A month already shown goes when the session is removed.
        ledgers.readQoderCredits(cookie: "sid=a", site: .china)
        await stub.waitForRequests(1)
        let answeredOld = await stub.answer(cookie: "sid=a", site: .china, with: old)
        #expect(answeredOld)
        await waitUntil("the first month") { ledgers.qoderCredits == old }
        ledgers.clearQoderCredits()
        #expect(ledgers.qoderCredits == nil)

        // A read still out when the session goes is fenced off too.
        ledgers.readQoderCredits(cookie: "sid=b", site: .china)
        await stub.waitForRequests(2)
        ledgers.clearQoderCredits()
        let answeredRemoved = await stub.answer(cookie: "sid=b", site: .china, with: old)
        #expect(answeredRemoved)
        await settle()
        #expect(ledgers.qoderCredits == nil)

        // A new session read works after the clear.
        let fresh = qoderCredits(used: 33)
        ledgers.readQoderCredits(cookie: "sid=c", site: .china)
        await stub.waitForRequests(3)
        let answeredFresh = await stub.answer(cookie: "sid=c", site: .china, with: fresh)
        #expect(answeredFresh)
        await waitUntil("the new session's month") { ledgers.qoderCredits == fresh }
        #expect(ledgers.qoderCredits == fresh)
    }

    @Test("The settings pane ignores a late answer from the previous site or session")
    func settingsIgnoresLateAnswer() async {
        let stub = QoderFetchStub()
        let model = QoderCreditsModel(fetch: { cookie, site in
            await stub.fetch(cookie: cookie, site: site)
        })
        let a = qoderCredits(used: 11)
        let b = qoderCredits(used: 22)

        let old = Task { await model.load(cookie: "sid=a", site: .china) }
        await stub.waitForRequests(1)
        let new = Task { await model.load(cookie: "sid=b", site: .international) }
        await stub.waitForRequests(2)

        let answeredB = await stub.answer(cookie: "sid=b", site: .international, with: b)
        #expect(answeredB)
        await new.value
        #expect(model.read == .read(b))

        let answeredA = await stub.answer(cookie: "sid=a", site: .china, with: a)
        #expect(answeredA)
        await old.value
        #expect(model.read == .read(b))
    }

    @Test("The settings pane's no-session state is not overwritten by a late answer")
    func settingsNoSessionFencesLateAnswer() async {
        let stub = QoderFetchStub()
        let model = QoderCreditsModel(fetch: { cookie, site in
            await stub.fetch(cookie: cookie, site: site)
        })
        let old = Task { await model.load(cookie: "sid=a", site: .china) }
        await stub.waitForRequests(1)

        await model.load(cookie: nil, site: .china)
        #expect(model.read == .noSession)

        let answered = await stub.answer(cookie: "sid=a", site: .china, with: qoderCredits(used: 11))
        #expect(answered)
        await old.value
        #expect(model.read == .noSession)
    }
}
