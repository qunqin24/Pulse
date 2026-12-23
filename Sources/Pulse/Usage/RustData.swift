// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation
import os
import PulseRust

/// Background ledger workers must never reach into the main actor's settings.
enum RustMode {
    private static let selected = OSAllocatedUnfairLock(initialState: false)
    /// One task's own choice, so tests compare both sides without moving the
    /// switch under each other.
    @TaskLocal static var override: Bool?
    /// Where a test collects which calculations the core answered.
    @TaskLocal static var trace: RustTrace?

    static var enabled: Bool {
        get { override ?? selected.withLock { $0 } }
        set { selected.withLock { $0 = newValue } }
    }

    static func used(_ name: String) {
        trace?.add(name)
    }
}

final class RustTrace: Sendable {
    private let seen = OSAllocatedUnfairLock(initialState: Set<String>())
    var names: Set<String> { seen.withLock { $0 } }
    func add(_ name: String) {
        _ = seen.withLock { $0.insert(name) }
    }
}

enum RustData {
    static func interval(_ signals: AdaptiveRefresh.Signals, watched: Bool, at now: Date) -> Double? {
        adaptive(input: RefreshSignals(activity: signals.lastAgentActivity?.timeIntervalSince1970,
                                       changed: signals.lastChange?.timeIntervalSince1970,
                                       looked: signals.lastLooked?.timeIntervalSince1970,
                                       visible: signals.isPanelVisible, constrained: signals.isConstrained,
                                       watched: watched, now: now.timeIntervalSince1970))
    }

    static func decode(_ data: Data) throws -> FileCache {
        if RustMode.enabled, let json = decodeLedger(bytes: data),
           let cache = try? JSONDecoder().decode(FileCache.self, from: json) { return cache }
        return try TranscriptCacheCodec.decode(data)
    }

    static func encode(_ cache: FileCache) -> Data {
        if RustMode.enabled, let json = try? JSONEncoder().encode(cache),
           let data = encodeLedger(json: json) { return data }
        return TranscriptCacheCodec.encode(cache)
    }

    static func archive(_ data: Data) -> Data {
        RustMode.enabled ? archiveData(json: data) ?? data : data
    }
}
