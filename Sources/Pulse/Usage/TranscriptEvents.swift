// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import CoreServices
import Foundation
import os

/// The paths FSEvents reports under the activity roots, collected between two
/// samples. It only says *where* to look: `AgentActivity.Discovery` still reads
/// each file itself, and walks the roots whenever this cannot be trusted.
///
/// Nil when the stream cannot be created or started; the discovery then walks
/// on every sample, exactly as before.
final class TranscriptEvents: @unchecked Sendable {
    struct Batch: Sendable, Equatable {
        var paths: Set<String> = []
        /// FSEvents dropped or merged events, a root moved, or a folder was
        /// moved in whole (its files raise no events of their own): the paths
        /// alone no longer say what changed.
        var needsWalk = false
    }

    let roots: [String]
    private let inbox: Inbox
    private let queue: DispatchQueue
    // `@unchecked Sendable` is for this pointer, touched only in init and deinit.
    private let stream: FSEventStreamRef

    /// `start` is replaceable so a test can make the start fail.
    init?(roots: [String], start: (FSEventStreamRef) -> Bool = { FSEventStreamStart($0) }) {
        guard !roots.isEmpty else { return nil }
        let inbox = Inbox()
        var context = FSEventStreamContext(
            version: 0, info: Unmanaged.passUnretained(inbox).toOpaque(),
            retain: nil, release: nil, copyDescription: nil
        )
        let flags = FSEventStreamCreateFlags(
            kFSEventStreamCreateFlagUseCFTypes | kFSEventStreamCreateFlagFileEvents | kFSEventStreamCreateFlagWatchRoot
                // The first write after a quiet spell arrives at once; later ones are
                // gathered for the latency, which keeps a busy session cheap.
                | kFSEventStreamCreateFlagNoDefer
        )
        guard let stream = FSEventStreamCreate(
            nil, Self.received, &context, roots as CFArray,
            FSEventStreamEventId(kFSEventStreamEventIdSinceNow), 0.5, flags
        ) else { return nil }
        let queue = DispatchQueue(label: "Pulse.TranscriptEvents")
        FSEventStreamSetDispatchQueue(stream, queue)
        // Started before any stored property is set: a failure returned after
        // that would run `deinit`, which releases the stream a second time.
        guard start(stream) else {
            FSEventStreamInvalidate(stream)
            FSEventStreamRelease(stream)
            return nil
        }
        self.roots = roots
        self.inbox = inbox
        self.queue = queue
        self.stream = stream
    }

    deinit {
        FSEventStreamStop(stream)
        FSEventStreamInvalidate(stream)
        // A callback already running still holds the inbox unretained.
        queue.sync {}
        FSEventStreamRelease(stream)
    }

    /// Everything reported since the last call.
    func take() -> Batch { inbox.take() }

    private static let received: FSEventStreamCallback = { _, info, count, paths, flags, _ in
        guard let info else { return }
        let inbox = Unmanaged<Inbox>.fromOpaque(info).takeUnretainedValue()
        let reported = unsafeBitCast(paths, to: NSArray.self) as? [String] ?? []
        let count = min(count, reported.count)
        inbox.add(batch(paths: reported, flags: (0..<count).map { flags[$0] }))
    }

    /// Internal so the tests can feed it flags without a live stream.
    static func batch(paths: [String], flags: [FSEventStreamEventFlags]) -> Batch {
        let lost = kFSEventStreamEventFlagMustScanSubDirs | kFSEventStreamEventFlagUserDropped
            | kFSEventStreamEventFlagKernelDropped | kFSEventStreamEventFlagRootChanged
        let movedFolder = kFSEventStreamEventFlagItemIsDir | kFSEventStreamEventFlagItemRenamed
        var batch = Batch()
        for (path, flag) in zip(paths, flags.map(Int.init)) {
            if flag & lost != 0 || flag & movedFolder == movedFolder {
                batch.needsWalk = true
            } else {
                batch.paths.insert(path)
            }
        }
        return batch
    }

    private final class Inbox: Sendable {
        private let pending = OSAllocatedUnfairLock(initialState: Batch())

        func add(_ batch: Batch) {
            pending.withLock {
                $0.paths.formUnion(batch.paths)
                $0.needsWalk = $0.needsWalk || batch.needsWalk
            }
        }

        func take() -> Batch {
            pending.withLock { pending in
                defer { pending = Batch() }
                return pending
            }
        }
    }
}
