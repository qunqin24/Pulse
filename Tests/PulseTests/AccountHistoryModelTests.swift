import Foundation
import Testing
@testable import Pulse

/// Which read a pane's history is allowed to show: a late answer must not
/// overwrite a newer login, a source or login change must not leave the
/// previous account's figures visible, and a reread for the same source keeps
/// them on screen while it runs. Driven through the injected Z.ai/Zhipu
/// read, so no key, network or real log is touched.
@MainActor
@Suite("Account history model")
struct AccountHistoryModelTests {
    /// The saved key the model would read from `APIKeyStore` in the app.
    @MainActor
    private final class KeyBox {
        var value: String?
        init(_ value: String?) { self.value = value }
    }

    /// Suspends each Z.ai history read until the test resolves it by key.
    private actor ControlledZaiReads {
        private var keys: [String] = []
        private var waiting: [(key: String, continuation: CheckedContinuation<ZaiUsageService.HistoryRead, Never>)] = []

        func read(key: String?) async -> ZaiUsageService.HistoryRead {
            let name = key ?? ""
            keys.append(name)
            return await withCheckedContinuation { continuation in
                waiting.append((name, continuation))
            }
        }

        func count(_ key: String?) -> Int {
            keys.filter { $0 == (key ?? "") }.count
        }

        func resolve(_ key: String?, with read: ZaiUsageService.HistoryRead) {
            let name = key ?? ""
            guard let index = waiting.firstIndex(where: { $0.key == name }) else { return }
            waiting.remove(at: index).continuation.resume(returning: read)
        }
    }

    private static func ledger(_ tokens: Int) -> UsageLedger {
        let date = Date(timeIntervalSince1970: 1_790_000_000)
        let day = LedgerDay(date: date, tokens: tokens, cost: 0, unpricedTokens: tokens, models: [:])
        return UsageLedger(days: [day], earliest: date, unpricedModels: [], modelNames: [:], slots: [])
    }

    private static func answered(_ read: ZaiUsageService.HistoryRead?) -> UsageLedger? {
        guard case .answered(let ledger)? = read else { return nil }
        return ledger
    }

    private func makeHistory(
        key: KeyBox,
        reads: ControlledZaiReads,
        label: String
    ) -> (history: AccountHistoryModel, cleanup: () -> Void) {
        let (defaults, cleanupDefaults) = TestDefaults.make("AccountHistoryModel.\(label)")
        let account = AccountKey(.zai)
        let settings = AppSettings(enabledAccounts: [account.id], defaults: defaults)
        let navigation = SettingsNavigation()
        navigation.pane = .account(account)
        let cache = FileManager.default.temporaryDirectory
            .appending(path: "pulse-account-history-\(UUID().uuidString).json")
        let store = UsageStore(settings: settings, cache: UsageCache(file: cache))
        let history = AccountHistoryModel(
            store: store, settings: settings, navigation: navigation,
            zaiKey: { _, _ in key.value },
            zaiHistory: { _, credential in await reads.read(key: credential) }
        )
        return (history, {
            cleanupDefaults()
            try? FileManager.default.removeItem(at: cache)
        })
    }

    private func waitFor(_ key: String, count: Int = 1, in reads: ControlledZaiReads) async {
        for _ in 0..<500 {
            if await reads.count(key) >= count { return }
            try? await Task.sleep(for: .milliseconds(10))
        }
        Issue.record("Timed out waiting for Z.ai read \(key) #\(count)")
    }

    @Test("GLM history and quota respect a pinned key source even when that key is missing")
    func pinnedKey() {
        #expect(ZaiUsageService.key(for: .savedLogin, enteredKey: "a", saved: "b") == "b")
        #expect(ZaiUsageService.key(for: .savedLogin, enteredKey: "a", saved: nil) == nil)
        #expect(ZaiUsageService.key(for: .apiKey, enteredKey: nil, saved: "b") == nil)
        #expect(ZaiUsageService.key(for: .automatic, enteredKey: "a", saved: "b") == "a")
        #expect(ZaiUsageService.key(for: .automatic, enteredKey: "", saved: "b") == "b")
    }

    @Test("A late answer from an older login cannot overwrite its replacement")
    func staleLoginReadIsDropped() async {
        let key = KeyBox("first")
        let reads = ControlledZaiReads()
        let (history, cleanup) = makeHistory(key: key, reads: reads, label: "staleLogin")
        defer { cleanup() }
        let first = Self.ledger(11)
        let second = Self.ledger(22)

        let oldTask = Task { await history.load() }
        await waitFor("first", in: reads)

        key.value = "second"
        let newTask = Task { await history.load() }
        await waitFor("second", in: reads)

        await reads.resolve("second", with: .answered(second))
        await newTask.value
        #expect(history.ledgers[.zai] == second)
        #expect(Self.answered(history.historyReads[.zai]) == second)

        await reads.resolve("first", with: .answered(first))
        await oldTask.value
        #expect(history.ledgers[.zai] == second)
        #expect(Self.answered(history.historyReads[.zai]) == second)
        #expect(history.loadingHistory == nil)
    }

    @Test("An older read finishing late neither writes nor clears the replacement's progress")
    func staleProgressIsFenced() async {
        let key = KeyBox("first")
        let reads = ControlledZaiReads()
        let (history, cleanup) = makeHistory(key: key, reads: reads, label: "staleProgress")
        defer { cleanup() }

        let oldTask = Task { await history.load() }
        await waitFor("first", in: reads)

        key.value = "second"
        let newTask = Task { await history.load() }
        await waitFor("second", in: reads)
        let replacement = Self.ledger(22)

        await reads.resolve("first", with: .answered(Self.ledger(11)))
        await oldTask.value
        #expect(history.ledgers[.zai] == nil)
        #expect(history.historyReads[.zai] == nil)
        #expect(history.loadingHistory == .zai)

        await reads.resolve("second", with: .answered(replacement))
        await newTask.value
        #expect(history.ledgers[.zai] == replacement)
        #expect(history.loadingHistory == nil)
    }

    @Test("A cancelled read commits nothing, even when no replacement has started")
    func cancelledReadIsDropped() async {
        let key = KeyBox("first")
        let reads = ControlledZaiReads()
        let (history, cleanup) = makeHistory(key: key, reads: reads, label: "cancelled")
        defer { cleanup() }

        let task = Task { await history.load() }
        await waitFor("first", in: reads)
        task.cancel()
        await reads.resolve("first", with: .answered(Self.ledger(11)))
        await task.value

        #expect(history.ledgers[.zai] == nil)
        #expect(history.historyReads[.zai] == nil)
        #expect(history.loadingHistory == nil)
    }

    @Test("A read whose request key changed before it answers is dropped")
    func changedRequestKeyIsDropped() async {
        let key = KeyBox("first")
        let reads = ControlledZaiReads()
        let (history, cleanup) = makeHistory(key: key, reads: reads, label: "changedKey")
        defer { cleanup() }

        let task = Task { await history.load() }
        await waitFor("first", in: reads)
        history.sourceRevision += 1
        await reads.resolve("first", with: .answered(Self.ledger(11)))
        await task.value

        #expect(history.ledgers[.zai] == nil)
        #expect(history.historyReads[.zai] == nil)
        #expect(history.loadingHistory == nil)
    }

    @Test("The same source keeps its figures while reading again; a new login or source clears them first")
    func sameSourceIsKeptAndChangedSourceClears() async {
        let key = KeyBox("first")
        let reads = ControlledZaiReads()
        let (history, cleanup) = makeHistory(key: key, reads: reads, label: "scope")
        defer { cleanup() }
        let initial = Self.ledger(11)
        let sameSource = Self.ledger(12)
        let newLogin = Self.ledger(22)
        let newSource = Self.ledger(33)

        let initialTask = Task { await history.load() }
        await waitFor("first", in: reads)
        await reads.resolve("first", with: .answered(initial))
        await initialTask.value
        #expect(history.ledgers[.zai] == initial)

        // Reading again for the same key retains the card under the spinner.
        let sameTask = Task { await history.load() }
        await waitFor("first", count: 2, in: reads)
        #expect(history.ledgers[.zai] == initial)
        #expect(Self.answered(history.historyReads[.zai]) == initial)
        #expect(history.loadingHistory == .zai)
        await reads.resolve("first", with: .answered(sameSource))
        await sameTask.value
        #expect(history.ledgers[.zai] == sameSource)

        // A new login drops the previous account's figures before it asks.
        key.value = "second"
        let loginTask = Task { await history.load() }
        await waitFor("second", in: reads)
        #expect(history.ledgers[.zai] == nil)
        #expect(history.historyReads[.zai] == nil)
        #expect(history.loadingHistory == .zai)
        await reads.resolve("second", with: .answered(newLogin))
        await loginTask.value
        #expect(history.ledgers[.zai] == newLogin)

        // A source revision is a different account state too.
        history.sourceRevision += 1
        let sourceTask = Task { await history.load() }
        await waitFor("second", count: 2, in: reads)
        #expect(history.ledgers[.zai] == nil)
        #expect(history.historyReads[.zai] == nil)
        #expect(history.loadingHistory == .zai)
        await reads.resolve("second", with: .answered(newSource))
        await sourceTask.value
        #expect(history.ledgers[.zai] == newSource)
        #expect(history.loadingHistory == nil)
    }
}
