import Foundation
import Testing
@testable import Pulse

/// The Token spend pane opens on the last finished scan, which the background
/// read keeps while the switch is on and drops when it goes off. The same
/// actor also arbitrates concurrent scans and late results, tested here with a
/// price source the test can pause and a temporary home.
@Suite("Kept spend scan")
struct KeptSpendScanTests {
    private func temporary() throws -> URL {
        let root = URL.temporaryDirectory.appending(path: "PulseKeptSpend-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        return root
    }

    private func write(_ text: String, to url: URL) throws {
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try Data(text.utf8).write(to: url)
    }

    private func buddyRow(input: Int = 100, output: Int = 20) -> String {
        """
        {"id":"m1","type":"message","role":"assistant","timestamp":1780000000000,"sessionId":"s1","message":{"model":"gpt-5","usage":{"input_tokens":\(input),"output_tokens":\(output)}}}
        """
    }

    private var cheapPrices: [String: ModelPrice] {
        ["gpt-5": ModelPrice(input: 1, output: 2, cacheRead: nil, cacheWrite: nil, name: nil)]
    }

    private var expensivePrices: [String: ModelPrice] {
        ["gpt-5": ModelPrice(input: 10, output: 20, cacheRead: nil, cacheWrite: nil, name: nil)]
    }

    private func cost(_ snapshot: AgentLedgers.Snapshot) -> Double {
        snapshot.ledgers[.workBuddy]?.allTime.cost ?? -1
    }

    private func waitForJoin(_ ledgers: AgentLedgers, count: Int = 1) async {
        let deadline = ContinuousClock.now + .seconds(5)
        while await ledgers.joinedScanCount < count {
            guard ContinuousClock.now < deadline else {
                Issue.record("Expected \(count) callers to join the paused scan")
                return
            }
            await Task.yield()
        }
    }

    /// Returns prices to `scan`; with `holdFirst` the first call waits until
    /// the test releases it, so a scan can be held re-entrantly at its first
    /// suspension point.
    private actor PriceGate {
        private(set) var calls = 0
        private var waiters: [CheckedContinuation<Void, Never>] = []
        private var releases: [CheckedContinuation<Void, Never>] = []
        private var released = false
        private let holdFirst: Bool
        private let reply: @Sendable (Int) -> [String: ModelPrice]

        init(
            holdFirst: Bool = false,
            reply: @escaping @Sendable (Int) -> [String: ModelPrice] = { _ in [:] }
        ) {
            self.holdFirst = holdFirst
            self.reply = reply
        }

        func prices() async -> [String: ModelPrice] {
            calls += 1
            let call = calls
            let waiting = waiters
            waiters.removeAll()
            for waiter in waiting { waiter.resume() }
            if holdFirst, call == 1, !released {
                await withCheckedContinuation { continuation in
                    if released {
                        continuation.resume()
                    } else {
                        releases.append(continuation)
                    }
                }
            }
            return reply(call)
        }

        func waitUntilCalls(_ count: Int) async {
            while calls < count {
                await withCheckedContinuation { waiters.append($0) }
            }
        }

        func release() {
            released = true
            let waiting = releases
            releases.removeAll()
            for continuation in waiting { continuation.resume() }
        }
    }

    @Test("A finished scan is kept until forgotten")
    func keptAndForgotten() async throws {
        let root = URL.temporaryDirectory.appending(path: "PulseKeptSpend-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: root) }
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        let ledgers = AgentLedgers(home: root, environment: [:], cacheDirectory: root, prices: { [:] })

        #expect(await ledgers.keptSnapshot() == nil)

        let before = Date()
        _ = try await ledgers.scan()
        let kept = try #require(await ledgers.keptSnapshot())
        #expect(kept.at >= before)

        await ledgers.forget()
        #expect(await ledgers.keptSnapshot() == nil)
    }

    @Test("Forget drops a scan held at prices and keeps it out of the whole-agent cache")
    func forgetInvalidatesInFlightScan() async throws {
        let home = try temporary()
        defer { try? FileManager.default.removeItem(at: home) }
        let cache = home.appending(path: "cache")
        try FileManager.default.createDirectory(at: cache, withIntermediateDirectories: true)
        try write(buddyRow(), to: home.appending(path: ".workbuddy/projects/s.jsonl"))
        let gate = PriceGate(holdFirst: true)
        let ledgers = AgentLedgers(
            home: home, environment: [:], cacheDirectory: cache, prices: { await gate.prices() }
        )

        let read = Task { try await ledgers.scan() }
        await gate.waitUntilCalls(1)
        await ledgers.forget()
        await gate.release()

        let snapshot = try await read.value
        #expect(snapshot.ledgers[.workBuddy]?.allTime.tokens == 120)
        #expect(await ledgers.keptSnapshot() == nil)
        #expect(AgentCache.load(.workBuddy, at: AgentCache.file(for: .workBuddy, directory: cache)) == nil)
    }

    @Test("A new scan after forget neither joins nor is overwritten by the forgotten one")
    func forgetDetachesInFlightScan() async throws {
        let home = try temporary()
        defer { try? FileManager.default.removeItem(at: home) }
        let cache = home.appending(path: "cache")
        try FileManager.default.createDirectory(at: cache, withIntermediateDirectories: true)
        try write(buddyRow(), to: home.appending(path: ".workbuddy/projects/s.jsonl"))
        let cheap = cheapPrices
        let expensive = expensivePrices
        let gate = PriceGate(holdFirst: true) { call in call == 1 ? cheap : expensive }
        let ledgers = AgentLedgers(
            home: home, environment: [:], cacheDirectory: cache, prices: { await gate.prices() }
        )

        let old = Task { try await ledgers.scan() }
        await gate.waitUntilCalls(1)
        await ledgers.forget()
        let fresh = try await ledgers.scan()
        #expect(abs(cost(fresh) - 0.0014) < 1e-9)
        await gate.release()

        let oldSnapshot = try await old.value
        #expect(abs(cost(oldSnapshot) - 0.00014) < 1e-9)
        let kept = try #require(await ledgers.keptSnapshot())
        #expect(abs(cost(kept.snapshot) - 0.0014) < 1e-9)
        #expect(await gate.calls == 2)
    }

    @Test("Concurrent scans with the same input share one price read and one result")
    func concurrentScansCoalesce() async throws {
        let home = try temporary()
        defer { try? FileManager.default.removeItem(at: home) }
        let cache = home.appending(path: "cache")
        try FileManager.default.createDirectory(at: cache, withIntermediateDirectories: true)
        try write(buddyRow(), to: home.appending(path: ".workbuddy/projects/s.jsonl"))
        let gate = PriceGate(holdFirst: true)
        let ledgers = AgentLedgers(
            home: home, environment: [:], cacheDirectory: cache, prices: { await gate.prices() }
        )

        let first = Task { try await ledgers.scan() }
        await gate.waitUntilCalls(1)
        let second = Task { try await ledgers.scan() }
        await waitForJoin(ledgers)
        await gate.release()

        let a = try await first.value
        let b = try await second.value
        #expect(a.ledgers == b.ledgers)
        #expect(a.ledgers[.workBuddy]?.allTime.tokens == 120)
        #expect(await gate.calls == 1)
        #expect(await ledgers.keptSnapshot() != nil)
    }

    @Test("Concurrent refresh and quiet callers share one explicit refresh in flight")
    func quietCallerJoinsRefresh() async throws {
        let home = try temporary()
        defer { try? FileManager.default.removeItem(at: home) }
        let cache = home.appending(path: "cache")
        try FileManager.default.createDirectory(at: cache, withIntermediateDirectories: true)
        try write(buddyRow(), to: home.appending(path: ".workbuddy/projects/s.jsonl"))
        let prices = cheapPrices
        let gate = PriceGate(holdFirst: true) { _ in prices }
        let ledgers = AgentLedgers(
            home: home, environment: [:], cacheDirectory: cache, prices: { await gate.prices() }
        )

        let refresh = Task { try await ledgers.scan(refresh: true) }
        await gate.waitUntilCalls(1)
        let secondRefresh = Task { try await ledgers.scan(refresh: true) }
        let quiet = Task { try await ledgers.scan() }
        await waitForJoin(ledgers, count: 2)
        await gate.release()

        let a = try await refresh.value
        let b = try await secondRefresh.value
        let c = try await quiet.value
        #expect(a.ledgers == b.ledgers)
        #expect(a.ledgers == c.ledgers)
        #expect(await gate.calls == 1)
    }

    @Test("An explicit refresh supersedes an early quiet scan without losing kept or disk state")
    func refreshSupersedesQuietScan() async throws {
        let home = try temporary()
        defer { try? FileManager.default.removeItem(at: home) }
        let cache = home.appending(path: "cache")
        try FileManager.default.createDirectory(at: cache, withIntermediateDirectories: true)
        try write(buddyRow(), to: home.appending(path: ".workbuddy/projects/s.jsonl"))
        let cheap = cheapPrices
        let expensive = expensivePrices
        let gate = PriceGate(holdFirst: true) { call in call == 1 ? cheap : expensive }
        let ledgers = AgentLedgers(
            home: home, environment: [:], cacheDirectory: cache, prices: { await gate.prices() }
        )

        let early = Task { try await ledgers.scan() }
        await gate.waitUntilCalls(1)
        let refreshed = try await ledgers.scan(refresh: true)
        #expect(abs(cost(refreshed) - 0.0014) < 1e-9)
        let keptAfterRefresh = try #require(await ledgers.keptSnapshot())
        #expect(abs(cost(keptAfterRefresh.snapshot) - 0.0014) < 1e-9)

        await gate.release()
        let earlySnapshot = try await early.value
        #expect(abs(cost(earlySnapshot) - 0.00014) < 1e-9)
        let keptAfterEarly = try #require(await ledgers.keptSnapshot())
        #expect(abs(cost(keptAfterEarly.snapshot) - 0.0014) < 1e-9)
        let saved = try #require(AgentCache.load(.workBuddy, at: AgentCache.file(for: .workBuddy, directory: cache)))
        #expect(abs(saved.ledger.allTime.cost - 0.0014) < 1e-9)
        #expect(await gate.calls == 2)
    }

    @Test("Cancelling a joined caller does not cancel the scan it joined")
    func cancelledWaiterLeavesLeaderRunning() async throws {
        let home = try temporary()
        defer { try? FileManager.default.removeItem(at: home) }
        let cache = home.appending(path: "cache")
        try FileManager.default.createDirectory(at: cache, withIntermediateDirectories: true)
        try write(buddyRow(), to: home.appending(path: ".workbuddy/projects/s.jsonl"))
        let gate = PriceGate(holdFirst: true)
        let ledgers = AgentLedgers(
            home: home, environment: [:], cacheDirectory: cache, prices: { await gate.prices() }
        )

        let first = Task { try await ledgers.scan() }
        await gate.waitUntilCalls(1)
        let second = Task { try await ledgers.scan() }
        await waitForJoin(ledgers)
        second.cancel()
        await #expect(throws: CancellationError.self) { try await second.value }
        await gate.release()

        let snapshot = try await first.value
        #expect(snapshot.ledgers[.workBuddy]?.allTime.tokens == 120)
        #expect(await gate.calls == 1)
        #expect(await ledgers.keptSnapshot() != nil)
    }

    @Test("Waiters retry after leader cancellation only while the scan is still wanted", arguments: [true, false])
    func cancelledLeaderHandsOffToWaiter(forget: Bool) async throws {
        let home = try temporary()
        defer { try? FileManager.default.removeItem(at: home) }
        let cache = home.appending(path: "cache")
        try FileManager.default.createDirectory(at: cache, withIntermediateDirectories: true)
        try write(buddyRow(), to: home.appending(path: ".workbuddy/projects/s.jsonl"))
        let gate = PriceGate(holdFirst: true)
        let ledgers = AgentLedgers(
            home: home, environment: [:], cacheDirectory: cache, prices: { await gate.prices() }
        )

        let first = Task { try await ledgers.scan() }
        await gate.waitUntilCalls(1)
        let second = Task { try await ledgers.scan() }
        await waitForJoin(ledgers)
        first.cancel()
        if forget { await ledgers.forget() }
        await gate.release()

        await #expect(throws: CancellationError.self) { try await first.value }
        if forget {
            await #expect(throws: CancellationError.self) { try await second.value }
            #expect(await gate.calls == 1)
            #expect(await ledgers.keptSnapshot() == nil)
            return
        }
        let snapshot = try await second.value
        #expect(snapshot.ledgers[.workBuddy]?.allTime.tokens == 120)
        #expect(await gate.calls == 2)
        let kept = try #require(await ledgers.keptSnapshot())
        #expect(kept.snapshot.ledgers[.workBuddy]?.allTime.tokens == 120)
    }
}
