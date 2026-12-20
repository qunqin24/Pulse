import Foundation
import Testing
@testable import Pulse

/// Pointer sampling starts only while AppKit reports the panel's window on
/// screen, stops on `orderOut`, and reports again once when it returns.
/// These drive the sampling state directly: no real pointer, timer, window
/// or SwiftUI update is involved.
@Suite("Panel pointer watcher")
@MainActor
struct PanelPointerWatcherTests {
    private let point = CGPoint(x: 120, y: 80)

    @Test("A hidden or occluded window does not sample")
    func windowVisibility() {
        #expect(PanelPointerWatcher.WatcherView.shouldSample(orderedIn: true, onScreen: true))
        #expect(!PanelPointerWatcher.WatcherView.shouldSample(orderedIn: false, onScreen: true))
        #expect(!PanelPointerWatcher.WatcherView.shouldSample(orderedIn: true, onScreen: false))
        #expect(!PanelPointerWatcher.WatcherView.shouldSample(orderedIn: false, onScreen: false))
    }

    @Test("Hidden sampling never reports")
    func hiddenSamplingIsQuiet() {
        var state = PointerSampleState()

        #expect(!state.isActive)
        #expect(state.setActive(false) == false)
        #expect(state.sample(point) == .skipped)
        #expect(state.sample(nil) == .skipped)
    }

    @Test("Hiding stops sampling and showing reports the same point afresh once")
    func hideAndResume() {
        var state = PointerSampleState()
        #expect(state.setActive(true) == true)

        #expect(state.sample(point) == .report(point))
        #expect(state.sample(point) == .skipped)

        #expect(state.setActive(false) == true)
        #expect(!state.isActive)
        #expect(state.sample(point) == .skipped)

        #expect(state.setActive(true) == true)
        #expect(state.sample(point) == .report(point))
        #expect(state.sample(point) == .skipped)
    }

    @Test("Resuming after leaving while hidden reports the exit")
    func leavingWhileHidden() {
        var state = PointerSampleState()
        #expect(state.setActive(true) == true)
        #expect(state.sample(point) == .report(point))

        #expect(state.setActive(false) == true)
        #expect(state.sample(nil) == .skipped)
        #expect(state.setActive(true) == true)

        #expect(state.sample(nil) == .report(nil))
        #expect(state.sample(nil) == .skipped)
    }

    @Test("Duplicate visibility signals do not restart or clear deduplication")
    func duplicateVisibilitySignals() {
        var state = PointerSampleState()
        #expect(state.setActive(true) == true)
        #expect(state.setActive(true) == false)
        #expect(state.sample(point) == .report(point))

        // A repeated "visible" must not make the resting pointer report again.
        #expect(state.setActive(true) == false)
        #expect(state.sample(point) == .skipped)

        #expect(state.setActive(false) == true)
        #expect(state.setActive(false) == false)
        #expect(state.setActive(true) == true)
        #expect(state.sample(point) == .report(point))
    }

    @Test("A resting pointer stays quiet, including off the panel")
    func deduplication() {
        var state = PointerSampleState()
        #expect(state.setActive(true) == true)

        #expect(state.sample(point) == .report(point))
        #expect(state.sample(CGPoint(x: point.x + 0.9, y: point.y - 0.9)) == .skipped)
        #expect(state.sample(CGPoint(x: point.x + 1, y: point.y)) == .report(CGPoint(x: point.x + 1, y: point.y)))
        #expect(state.sample(nil) == .report(nil))
        #expect(state.sample(nil) == .skipped)
        #expect(state.sample(point) == .report(point))
    }

    @Test("reportAgain makes one fresh report without a move")
    func reportAgain() {
        var state = PointerSampleState()
        #expect(state.setActive(true) == true)
        #expect(state.sample(point) == .report(point))
        #expect(state.sample(point) == .skipped)

        state.reportAgain()
        #expect(state.sample(point) == .report(point))
        #expect(state.sample(point) == .skipped)
    }

    @Test("Teardown stops the state and forgets the last report")
    func teardown() {
        var state = PointerSampleState()
        #expect(state.setActive(true) == true)
        #expect(state.sample(point) == .report(point))

        state.stop()
        #expect(!state.isActive)
        #expect(state.sample(point) == .skipped)
        // A fresh view starts sampling from a clean deduplication state.
        #expect(state.setActive(true) == true)
        #expect(state.sample(point) == .report(point))
    }
}
