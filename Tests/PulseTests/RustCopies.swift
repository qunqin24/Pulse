import Foundation
import Testing
import PulseRust
@testable import Pulse

struct RustCopies {
    @Test(arguments: [true, false])
    func cancelledPassCannotReplaceOrRemoveCache(rust: Bool) async {
        let file = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: file) }
        let account = AccountKey(.codex)
        let cache = UsageCache(file: file, prepare: {})
        let live = ProviderUsage(account: account, windows: [], observedAt: Date(), state: .live,
                                 plan: nil, creditBalance: "21")
        _ = await cache.reconciled(live, rust: rust)
        await Task {
            withUnsafeCurrentTask { $0?.cancel() }
            let late = ProviderUsage(account: account, windows: [], observedAt: Date(), state: .live,
                                     plan: nil, creditBalance: "9")
            _ = await cache.reconciled(late, rust: rust)
            _ = await cache.reconciled(.unavailable(account, reason: .noPlan), rust: rust)
        }.value
        let restored = UsageCache(file: file, prepare: {})
        #expect(await restored.lastReading(for: account, rust: !rust)?.creditBalance == "21")
    }

    @Test @MainActor func switchingReaders() async throws {
        let file = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: file) }
        let account = AccountKey(.codex)
        let now = Date(timeIntervalSince1970: floor(Date().timeIntervalSince1970))
        let window = UsageWindow(id: "weekly", kind: .weekly, scope: nil, usedFraction: 0.3,
                                 windowSeconds: 604800, resetsAt: now.addingTimeInterval(3600))
        var usage = ProviderUsage(account: account, windows: [window], observedAt: now,
                                  state: .live, plan: nil, creditBalance: "12")
        let first = UsageCache(file: file, prepare: {})
        _ = await first.reconciled(usage, rust: false)
        let second = UsageCache(file: file, prepare: {})
        #expect(await second.lastReading(for: account, rust: true)?.windows == [window])
        usage.windows = [UsageWindow(id: "weekly", kind: .weekly, scope: nil, usedFraction: 0.7,
                                     windowSeconds: 604800, resetsAt: window.resetsAt)]
        _ = await second.reconciled(usage, rust: true)
        let last = UsageCache(file: file, prepare: {})
        #expect(await last.lastReading(for: account, rust: false)?.windows == usage.windows)
        let history = QuotaHistory(file: nil)
        history.observe(usage, as: account, now: now, rust: true)
        #expect(history.series(for: account, window: window, span: .day, now: now).latest?.usedFraction == 0.7)
        #expect(RustData.interval(.init(), watched: false, at: now) == 300)
    }

    @Test func compatibleFiles() throws {
        let fm = FileManager.default
        let dir = fm.temporaryDirectory.appending(path: UUID().uuidString)
        try fm.createDirectory(at: dir, withIntermediateDirectories: false, attributes: [.posixPermissions: 0o700])
        defer { try? fm.removeItem(at: dir) }
        if let copy = ProcessInfo.processInfo.environment["PULSE_COPY_DIR"] {
            let root = URL(fileURLWithPath: copy)
            for url in try fm.contentsOfDirectory(at: root, includingPropertiesForKeys: nil) {
                let name = url.lastPathComponent
                let data = try Data(contentsOf: url)
                if name == "keys.dat" {
                    try data.write(to: dir.appending(path: name))
                    let old = APIKeyStore.key(for: .openCodeGo, in: dir)
                    let host = RustHost { APIKeyStore.key(for: .openCodeGo, in: dir) }
                    let matches = host.credential() == old && old != nil
                    #expect(matches)
                } else if name.hasPrefix("ledger-"), name.hasSuffix(".bin") {
                    try compareLedger(data)
                } else if name.hasPrefix("archive-ledger") {
                    let archive = try JSONDecoder().decode(TranscriptArchive.self, from: data)
                    #expect(archiveData(json: data) != nil)
                    if let bytes = archiveData(json: data) {
                        let same = try JSONDecoder().decode(TranscriptArchive.self, from: bytes) == archive
                        #expect(same)
                    }
                } else if name == "last-readings.json" || name == "quota-history.json" {
                    let valid = validSnapshot(bytes: data, history: name == "quota-history.json")
                    #expect(valid)
                }
            }
        }
        let key = UUID().uuidString
        #expect(APIKeyStore.setKey(key, for: .openCodeGo, in: dir))
        let host = RustHost { APIKeyStore.key(for: .openCodeGo, in: dir) }
        let matches = host.credential() == key
        #expect(matches)
        var cache = FileCache()
        cache.files["fixture"] = .init(stamp: .init(size: 15, modified: 500), days: [:], checkedCounts: true)
        try compareLedger(TranscriptCacheCodec.encode(cache))
    }

    private func compareLedger(_ bytes: Data) throws {
        let before = try TranscriptCacheCodec.decode(bytes)
        guard let json = decodeLedger(bytes: bytes), let encoded = encodeLedger(json: json) else {
            Issue.record("Rust could not read the ledger copy")
            return
        }
        let decoded = try JSONDecoder().decode(FileCache.self, from: json)
        let after = try TranscriptCacheCodec.decode(encoded)
        let matches = decoded.files == before.files && after.files == before.files
        #expect(matches)
    }
}
