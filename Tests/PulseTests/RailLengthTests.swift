import CoreGraphics
import Foundation
import Testing
@testable import Pulse

/// A rail that gains or loses a ring keeps its middle, and so its sliver.
///
/// The place is stored as a ratio of the room left over, which is another spot for
/// another length: a rail parked in the upper half slid down with every utility or
/// service switched on.
@Suite("A rail that changes length")
struct RailLengthTests {
    private let screen = CGRect(x: 0, y: 0, width: 1440, height: 860)

    private func size(_ length: CGFloat, _ axis: PanelEdge.Axis) -> CGSize {
        axis == .vertical ? CGSize(width: 64, height: length) : CGSize(width: length, height: 64)
    }

    /// The rail's extent along its run, for a rail of `length`.
    private func span(_ placement: PanelPlacement, _ length: CGFloat) -> ClosedRange<CGFloat> {
        let axis = placement.dock.axis
        let origin = placement.layout(
            in: screen, topEdge: screen.maxY, panel: CGSize(width: 500, height: 600), rail: size(length, axis)
        ).railOrigin
        return axis == .vertical ? (origin.y - length)...origin.y : origin.x...(origin.x + length)
    }

    private func middle(_ span: ClosedRange<CGFloat>) -> CGFloat { (span.lowerBound + span.upperBound) / 2 }

    private func placed(_ dock: PanelDock, at ratio: Double, length: CGFloat) -> PanelPlacement {
        let placement = PanelPlacement(dock: dock)
        placement.record(dock: dock, horizontalRatio: ratio, verticalRatio: ratio, display: nil,
                         rail: size(length, dock.axis))
        return placement
    }

    private static let docks: [PanelDock] = [
        .edge(.left), .edge(.right), .edge(.top), .edge(.bottom), .floating(.vertical), .floating(.horizontal),
    ]

    @Test("It grows and shrinks around its middle", arguments: docks)
    func keepsItsMiddle(dock: PanelDock) {
        for ratio in [0.3, 0.5, 0.7] {
            let placement = placed(dock, at: ratio, length: 300)
            let before = middle(span(placement, 300))
            for length in [CGFloat(180), 240, 360, 420] {
                #expect(abs(middle(span(placement, length)) - before) < 0.01, "\(dock), \(ratio), \(length)")
            }
        }
    }

    @Test("Without the room for that it stays on the screen, and comes back", arguments: docks)
    func staysOnTheScreen(dock: PanelDock) {
        for ratio in [0.02, 0.98] {
            let placement = placed(dock, at: ratio, length: 200)
            let before = span(placement, 200)
            let long = span(placement, 700)
            let room = dock.axis == .vertical ? screen.minY...screen.maxY : screen.minX...screen.maxX
            #expect(long.lowerBound >= room.lowerBound && long.upperBound <= room.upperBound)
            #expect(span(placement, 200) == before)
        }
    }

    @Test("Parked at an end it stays at that end", arguments: docks)
    func staysAtAnEnd(dock: PanelDock) {
        let start = placed(dock, at: 0, length: 300), end = placed(dock, at: 1, length: 300)
        // Down the screen the ratio runs from the top, and the coordinates up from the bottom.
        let (low, high) = dock.axis == .vertical ? (end, start) : (start, end)
        let room = dock.axis == .vertical ? screen.minY...screen.maxY : screen.minX...screen.maxX
        for length in [CGFloat(200), 300, 400] {
            #expect(span(low, length).lowerBound == room.lowerBound)
            #expect(span(high, length).upperBound == room.upperBound)
        }
    }

    @Test("A place stored before lengths were does not move, and is remembered with one")
    func anEarlierPlace() {
        let (defaults, cleanup) = TestDefaults.make("railLength")
        defer { cleanup() }
        defaults.set(0.25, forKey: "panel.verticalRatio")
        let earlier = PanelPlacement.restored(from: defaults)
        #expect(earlier.railLength == nil)
        let before = span(earlier, 300)
        #expect(before.upperBound == screen.maxY - 0.25 * (screen.height - 300))

        earlier.adoptRailLength(of: size(300, .vertical))
        #expect(span(earlier, 300) == before)
        earlier.adoptRailLength(of: size(420, .vertical))

        let next = PanelPlacement.restored(from: defaults)
        #expect(next.railLength == 300, "the first is kept")
        #expect(abs(middle(span(next, 420)) - middle(before)) < 0.01)
    }

    @Test("Another display keeps the length, and a turn forgets it")
    func whatForgetsTheLength() {
        let placement = placed(.edge(.right), at: 0.3, length: 300)
        #expect(placement.move(toDisplay: "Other"))
        placement.update(dock: .edge(.left))
        #expect(placement.railLength == 300)
        placement.update(dock: .edge(.top))
        #expect(placement.railLength == nil)
    }
}
