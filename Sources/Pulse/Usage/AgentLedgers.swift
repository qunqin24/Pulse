// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// One ledger per agent, however that agent keeps its records.
///
/// `UsageLedgerReader` reads the two CLIs that write JSONL transcripts and is
/// keyed by `Provider`, because what it was built for is the per-provider
/// history card. This is the other axis: every agent that has spent tokens on
/// this Mac, whether or not Pulse draws a ring for it.
///
/// **The two it already reads are delegated, not re-read.** Claude Code and
/// Codex go through the same reader and the same cache as before. The five
/// other legacy agents keep their own store readers (`OpenCodeStore`,
/// `GrokStore`, `KimiCLIStore`, `DevinCLIStore`). Everything added since is
/// handed to `AgentRecordReaders` and built by `AgentUsageLedger.build`, so
/// there is one pricing path for all of them. Devin Desktop additionally
/// receives the native databases being counted, to exclude matched mirrors.
///
/// **An agent can have more than one root.** Its inputs are resolved to the
/// ones that exist, the cache stamp is taken over that whole set, and the set
/// is resolved *again* after the read: a root appended to — or one that
/// disappeared — while Pulse was reading produces a ledger the before stamp no
/// longer describes, so it is kept for this view only and never written as
/// a stable disk cache.
///
/// **A partially decoded read is never a stable cache.** A reader can meet
/// history it cannot decode — a compressed transcript, say — and return fewer
/// records than the store holds. That ledger is still shown, but it is not
/// written to disk: a later build that *can* decode the same, unchanged files
/// would otherwise be blocked by the old partial cache. Only a read that had
/// no such limit and left the stores where it found them is persisted.
actor AgentLedgers {
    static let shared = AgentLedgers()

    struct Progress: Sendable {
        let agent: SpendAgent
        let index: Int
        let total: Int
    }

    /// A kept ledger already includes its archive. Reuse it only while both
    /// disk files, all source inputs, prices and the calendar zone still match.
    fileprivate struct Validation: Equatable, Sendable {
        let input: AgentCache.Stamp
        let cache: FileCache.Stamp
        let archive: FileCache.Stamp?
        let zone: TimeZone
    }

    struct Snapshot: Sendable {
        fileprivate var validations: [SpendAgent: Validation] = [:]
        var ledgers: [SpendAgent: UsageLedger] = [:]
        var notes: [SpendAgent: [String]] = [:]

        init(ledgers: [SpendAgent: UsageLedger] = [:], notes: [SpendAgent: [String]] = [:]) {
            self.ledgers = ledgers
            self.notes = notes
        }
    }

    /// The last finished scan, kept while Token spend is on so the pane opens
    /// on figures instead of a spinner (`SpendWarmer` keeps it current).
    ///
    /// **One snapshot, replaced, never a second copy.** The memory work on the
    /// readers was about peaks during a read; a finished snapshot is ledgers,
    /// not transcripts, and the floating panel's cards already hold the same
    /// kind of thing. Dropped the moment Token spend is switched off.
    private var kept: (snapshot: Snapshot, at: Date)?

    private var messageIndexes: [SpendAgent: OpenCodeStore.Index] = [:]

    /// One scan call can await prices, progress and the transcript reader, so
    /// the actor is re-entrant at those points. Callers asking for the same
    /// work join an existing flight instead of starting a second read.
    ///
    /// A refresh flight outranks a quiet one: a refresh starts a new flight
    /// and detaches any quiet flight, while a quiet call arriving during a
    /// refresh joins the refresh (its result is at least as fresh).
    private var activeScan: Flight?
    /// Number of callers that joined the current scan, including cancellations.
    var joinedScanCount: Int { activeScan?.waiters.count ?? 0 }
    /// Bumped by `forget()`. A scan started before switching Token spend off
    /// may still return to an uncancelled caller, but cannot repopulate state.
    private var forgetEpoch: UInt64 = 0

    /// Each joiner gets a one-result stream so its task can cancel the wait
    /// independently, including while the actor is busy reading a file.
    private final class Flight {
        let refresh: Bool
        var waiters: [AsyncThrowingStream<Snapshot, Error>.Continuation] = []

        init(refresh: Bool) {
            self.refresh = refresh
        }
    }

    private let home: URL
    private let environment: [String: String]
    private let cacheDirectory: URL?
    private let transcriptReader: UsageLedgerReader
    private let prices: @Sendable () async -> [String: ModelPrice]

    /// Injected locations/prices let cancellation tests run the real scan and
    /// cache boundary without opening a user's stores or contacting models.dev.
    init(
        home: URL = URL(fileURLWithPath: NSHomeDirectory()),
        environment: [String: String] = ProcessInfo.processInfo.environment,
        cacheDirectory: URL? = nil,
        prices: @escaping @Sendable () async -> [String: ModelPrice] = { await ModelPrices.shared.prices() }
    ) {
        self.home = home
        self.environment = environment
        self.cacheDirectory = cacheDirectory
        self.prices = prices
        transcriptReader = cacheDirectory == nil && home == URL(fileURLWithPath: NSHomeDirectory())
            ? .shared : UsageLedgerReader(home: home, environment: environment, cacheDirectory: cacheDirectory)
    }

    /// The last finished scan and when it finished, if Token spend is on and
    /// one has.
    func keptSnapshot() -> (snapshot: Snapshot, at: Date)? { kept }

    /// Lets the kept scan go — Token spend was switched off. Any scan already
    /// in flight is detached and its epoch is stale: it can still finish for
    /// its own uncancelled caller, but it cannot write `kept`, the whole-agent
    /// caches/archive or the shared row index afterwards.
    func forget() {
        forgetEpoch &+= 1
        kept = nil
        messageIndexes.removeAll()
        activeScan = nil
    }

    /// Runs in the leading caller's task: cancelling that task propagates into
    /// the synchronous file/row loops, and no detached worker outlives it.
    ///
    /// Concurrent calls with the same input share one flight. A refresh never
    /// joins a quiet flight (it must bypass the caches) and supersedes any
    /// quiet flight already running; a quiet call arriving during a refresh
    /// joins the refresh. Callers joining a flight get its result but do not
    /// duplicate its progress. Cancelling a joining caller only cancels its
    /// wait; if the leading caller is cancelled, the remaining waiters retry
    /// as a new flight.
    ///
    /// Only the current flight of the current epoch publishes the kept
    /// snapshot, so a late quiet scan cannot overwrite an explicit refresh and
    /// a scan from before `forget()` cannot repopulate it.
    func scan(
        refresh: Bool = false,
        progress: @MainActor @Sendable (Progress) -> Void = { _ in }
    ) async throws -> Snapshot {
        let epoch = forgetEpoch
        while true {
            try Task.checkCancellation()
            // A waiter from before switch-off must not start another scan
            // after its cancelled leader returns.
            guard epoch == forgetEpoch else { throw CancellationError() }
            if let flight = activeScan, !refresh || flight.refresh {
                let (stream, waiter) = AsyncThrowingStream<Snapshot, Error>.makeStream()
                flight.waiters.append(waiter)
                do {
                    for try await snapshot in stream {
                        try Task.checkCancellation()
                        return snapshot
                    }
                    throw CancellationError()
                } catch is CancellationError {
                    try Task.checkCancellation()
                    continue
                }
            }
            let flight = Flight(refresh: refresh)
            activeScan = flight
            do {
                let snapshot = try await performScan(refresh: refresh, flight: flight, progress: progress)
                finish(flight, result: .success(snapshot))
                return snapshot
            } catch {
                finish(flight, result: .failure(error))
                throw error
            }
        }
    }

    private func finish(_ flight: Flight, result: Result<Snapshot, Error>) {
        if activeScan === flight {
            activeScan = nil
            if case .success(let snapshot) = result, !Task.isCancelled { kept = (snapshot, Date()) }
        }
        for waiter in flight.waiters {
            waiter.yield(with: result)
            waiter.finish()
        }
    }

    private func performScan(
        refresh: Bool,
        flight: Flight,
        progress: @MainActor @Sendable (Progress) -> Void
    ) async throws -> Snapshot {
        try Task.checkCancellation()
        let prices = await prices()
        try Task.checkCancellation()
        let present = SpendAgent.present(home: home, environment: environment)
        let rates = AgentCache.priceFingerprint(prices)
        var result = Snapshot()
        for (index, agent) in present.enumerated() {
            try Task.checkCancellation()
            await progress(Progress(agent: agent, index: index, total: present.count))
            try Task.checkCancellation()

            if let provider = agent.provider {
                // Revalidate per-file stamps on each visit; unchanged transcripts
                // can reuse the ledger already in memory.
                result.ledgers[agent] = await transcriptReader.ledger(for: provider, refresh: true, prices: prices)
                try Task.checkCancellation()
                // Codex's archived rollouts that did not decode.
                let notes = await transcriptReader.notes(for: provider)
                if !notes.isEmpty { result.notes[agent] = notes }
            } else {
                let mayWrite = activeScan === flight
                let read = try autoreleasepool {
                    try readCached(
                        agent, prices: prices, refresh: refresh, rates: rates, mayWrite: mayWrite
                    )
                }
                result.ledgers[agent] = read.ledger
                result.validations[agent] = read.validation
                if !read.notes.isEmpty { result.notes[agent] = read.notes }
            }
            try Task.checkCancellation()
        }
        try Task.checkCancellation()
        return result
    }

    /// One agent's ledger, for the detailed hover card of the provider whose
    /// mark it borrows. The same readers and the same cache as `scan`, so the
    /// card and the Token spend pane cannot count one store two ways.
    func ledger(for agent: SpendAgent) async -> UsageLedger {
        let epoch = forgetEpoch
        let prices = await prices()
        guard !Task.isCancelled else { return .empty }
        if let provider = agent.provider {
            return await transcriptReader.ledger(for: provider, refresh: true, prices: prices)
        }
        let read = try? autoreleasepool {
            try readCached(agent, prices: prices, refresh: false, mayWrite: forgetEpoch == epoch)
        }
        return read?.ledger ?? .empty
    }

    /// The records an agent's store routes to one provider, as a ledger of
    /// their own: omp's Devin usage (`provider: "devin"` in its transcripts)
    /// for the Devin card, which has no Devin store to read where Devin's own
    /// clients are absent.
    ///
    /// **A view of a store, not another store.** It is read from the same
    /// roots, fingerprinted with the same stamp, and kept in its own cache
    /// file (`provider-<name>`), so the pane's whole ledger for the agent is
    /// untouched and nothing is counted twice there. The kept-history archive
    /// never applies: it belongs to the agent's whole ledger, not to a slice
    /// of it.
    func ledger(for agent: SpendAgent, provider: String) async -> UsageLedger {
        let epoch = forgetEpoch
        let prices = await prices()
        guard !Task.isCancelled else { return .empty }
        // A view exists only over a catalog-read store: the transcript pair
        // and the legacy readers keep no provider field to filter on.
        guard agent.provider == nil, !agent.isLegacy else { return .empty }
        let read = try? autoreleasepool {
            try readCached(
                agent, prices: prices, refresh: false, provider: provider, mayWrite: forgetEpoch == epoch
            )
        }
        return read?.ledger ?? .empty
    }

    private func readCached(
        _ agent: SpendAgent, prices: [String: ModelPrice], refresh: Bool,
        provider: String? = nil, rates: String? = nil, mayWrite: Bool = true
    ) throws -> ReadResult {
        let rates = rates ?? AgentCache.priceFingerprint(prices)
        let before = Self.stamp(agent, home: home, environment: environment, rates: rates)
        try Task.checkCancellation()
        let file = cacheDirectory.map { AgentCache.file(for: agent, directory: $0, view: provider.map { "provider-\($0)" }) }
        func validation() -> Validation? {
            guard provider == nil, let before, let cache = FileCache.Stamp(file ?? AgentCache.file(for: agent)) else {
                return nil
            }
            let archive = archiveDirectory.flatMap { FileCache.Stamp(AgentArchive.file(for: agent, directory: $0)) }
            return Validation(input: before, cache: cache, archive: archive, zone: .current)
        }
        if !refresh, let key = kept?.snapshot.validations[agent], key == validation(),
           let ledger = kept?.snapshot.ledgers[agent] {
            return ReadResult(ledger: ledger, notes: [], validation: key)
        }
        let saved = AgentCache.load(agent, at: file)
        if !refresh, let before, let saved, saved.stamp == before {
            try Task.checkCancellation()
            if provider != nil {
                return ReadResult(ledger: saved.ledger, notes: [])
            }
            let merged = kept(saved.ledger, stable: mayWrite, agent: agent, prices: prices)
            return ReadResult(ledger: merged, notes: [], validation: mayWrite ? validation() : nil)
        }

        let outcome: ReadResult
        if (agent == .openCode || agent == .kiloCLI), let store = agent.stores(home: home, environment: environment).first {
            let ledger: UsageLedger
            if mayWrite {
                if refresh { messageIndexes[agent] = nil }
                ledger = OpenCodeStore.ledger(at: store, prices: prices, vendor: agent.priceVendor,
                                              index: &messageIndexes[agent, default: .init()])
            } else {
                // A superseded or forgotten scan must not touch the shared
                // row index another flight may own.
                var local = OpenCodeStore.Index()
                ledger = OpenCodeStore.ledger(at: store, prices: prices, vendor: agent.priceVendor, index: &local)
            }
            outcome = ReadResult(ledger: ledger, notes: [])
        } else {
            outcome = Self.read(agent, prices: prices, home: home, environment: environment, provider: provider)
        }
        try Task.checkCancellation()
        let after = Self.stamp(agent, home: home, environment: environment, rates: rates)
        try Task.checkCancellation()
        let stable = Self.canPersist(notes: outcome.notes, before: before, after: after)
        var reusable = stable && mayWrite
        if stable, mayWrite, let before, saved?.stamp != before || saved?.ledger != outcome.ledger {
            reusable = AgentCache.save(outcome.ledger, stamp: before, for: agent, at: file)
        }
        if provider != nil {
            // A view is not the agent's history: the archive belongs to the
            // whole ledger and is skipped for slices.
            return ReadResult(ledger: outcome.ledger, notes: outcome.notes)
        }
        // The cache this read replaces was itself a stable read: what it held
        // and this one does not is what the store has deleted since. A stale
        // flight still shows the archive but does not raise its marks.
        let ledger = kept(
            outcome.ledger, previous: saved?.ledger, stable: stable && mayWrite,
            agent: agent, prices: prices
        )
        return ReadResult(ledger: ledger, notes: outcome.notes, validation: reusable ? validation() : nil)
    }

    /// Where an agent's kept history lives (`AgentArchive`): the cache folder
    /// handed in, or Pulse's own when this reads the real home. **Nowhere
    /// otherwise** — a reader pointed at another home must not mark its
    /// records into this Mac's history.
    private var archiveDirectory: URL? {
        cacheDirectory ?? (home.standardizedFileURL == URL(fileURLWithPath: NSHomeDirectory()).standardizedFileURL
            ? PulseStorage.directory : nil)
    }

    /// A live ledger with the agent's kept history added in, after a stable
    /// read has raised the marks (`AgentArchive`). An archive that cannot be
    /// read leaves the ledger as read and is not written over.
    private func kept(
        _ live: UsageLedger, previous: UsageLedger? = nil, stable: Bool,
        agent: SpendAgent, prices: [String: ModelPrice]
    ) -> UsageLedger {
        guard !Task.isCancelled, AgentArchive.keeps(agent), let directory = archiveDirectory,
              var archive = AgentArchive.load(for: agent, directory: directory) else { return live }
        if stable, archive.absorb(live, previous: previous) { archive.save(for: agent, directory: directory) }
        return archive.merged(into: live, prices: prices, vendor: agent.priceVendor)
    }

    /// Whether a read may be written to the disk cache.
    ///
    /// Three conditions, and all three are required: the reader reported no
    /// limit (a partial ledger would hide history a fixed reader could later
    /// recover), the stores existed before the read, and they are unchanged
    /// after it. Kept as a pure rule so the guard itself is testable without an
    /// actor or a store.
    static func canPersist(
        notes: [String],
        before: AgentCache.Stamp?,
        after: AgentCache.Stamp?
    ) -> Bool {
        guard notes.isEmpty, let before, let after else { return false }
        return after == before
    }

    /// The stamp for an agent's existing roots, or nil when it has none.
    private static func stamp(
        _ agent: SpendAgent,
        home: URL,
        environment: [String: String],
        rates: String
    ) -> AgentCache.Stamp? {
        let stores = agent.stores(home: home, environment: environment)
        guard !stores.isEmpty else { return nil }
        let source = AgentCache.sourceFingerprint(
            of: stores, excludingRootDirectories: [.codeBuddy, .workBuddy].contains(agent) ? ["binaries"] : []
        )
        return AgentCache.Stamp(source: source, prices: rates)
    }

    /// One agent's read: the ledger it produced, and any limit the reader met.
    struct ReadResult: Sendable {
        let ledger: UsageLedger
        let notes: [String]
        fileprivate var validation: Validation? = nil
    }

    // Internal so fixture tests exercise the production dispatch, including
    // which plan vendor each agent passes to its shared store reader.
    static func read(
        _ agent: SpendAgent,
        prices: [String: ModelPrice],
        home: URL,
        environment: [String: String],
        provider: String? = nil
    ) -> ReadResult {
        guard !Task.isCancelled else { return ReadResult(ledger: .empty, notes: []) }
        let stores = agent.stores(home: home, environment: environment)

        switch agent {
        // The legacy store readers, each with the one store it was built for
        // (Kimi's with its successor's beside it), and no reader-level limits
        // to report.
        case .openCode, .kiloCLI:
            guard let store = stores.first else { return ReadResult(ledger: .empty, notes: []) }
            return ReadResult(
                ledger: OpenCodeStore.ledger(at: store, prices: prices, vendor: agent.priceVendor), notes: []
            )
        case .grok:
            guard let store = stores.first else { return ReadResult(ledger: .empty, notes: []) }
            return ReadResult(ledger: GrokStore.ledger(at: store, prices: prices), notes: [])
        case .kimiCLI:
            guard !stores.isEmpty else { return ReadResult(ledger: .empty, notes: []) }
            return ReadResult(ledger: KimiCLIStore.ledger(at: stores, prices: prices), notes: [])
        case .devinCLI:
            guard let store = stores.first else { return ReadResult(ledger: .empty, notes: []) }
            return ReadResult(ledger: DevinCLIStore.ledger(at: store, prices: prices), notes: [])
        case .devinDesktop:
            let records = DevinDesktopReader.records(
                roots: stores,
                authoritativeDatabases: SpendAgent.devinCLI.stores(home: home, environment: environment)
            )
            return ReadResult(
                ledger: AgentUsageLedger.build(records, prices: prices, namespace: agent.rawValue), notes: []
            )
        // Read by `UsageLedgerReader`, and never routed here.
        case .claudeCode, .codex:
            return ReadResult(ledger: .empty, notes: [])
        // Every catalog client, from its family's normalized records.
        default:
            guard !stores.isEmpty else { return ReadResult(ledger: .empty, notes: []) }
            let read = AgentRecordReaders.read(client: agent.sourceID, roots: stores, home: home.path)
            let records = provider.map { wanted in read.records.filter { $0.provider == wanted } }
                ?? read.records
            let ledger = AgentUsageLedger.build(
                records,
                prices: prices,
                namespace: agent.rawValue,
                vendor: agent.priceVendor,
                // An export or capture is the account's movement, not
                // necessarily this Mac's own transcript; it can still be
                // priced, but it is not claimed as a local transcript.
                origin: agent.requiresUsageExport && !read.readsOwnLog
                    ? .importedRecords : .localTranscripts
            )
            // A source that reports no token counters has nothing to be a
            // *partial* read of; its note is a permanent "no counters" string
            // and is left to the zero-record list instead. Only a source that
            // does report counts can have a decode limit worth stating.
            let notes = agent.reportsTokenCounts
                ? read.notes
                : []
            return ReadResult(ledger: ledger, notes: notes)
        }
    }
}
