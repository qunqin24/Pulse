// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import AppKit
import SwiftUI
import Testing
@testable import Pulse

/// The robots' frames as pictures for a layer (issue #149).
@Suite("Robot pictures")
struct RobotPictureTests {
    private static let body = RobotInk(rgb: 0x4285F4), eyes = RobotInk(rgb: 0x151515)

    private func pictures(_ state: BotAvatarEngine.State, count: Int, from start: Double = 100,
                          figure: String = "cat", key: String = UUID().uuidString) async -> [RobotPicture] {
        await BotAvatarEngine.shared.pictures(
            key: key, figure: figure,
            moments: (0..<count).map { .init(state: state, happy: false, time: start + Double($0) / 15, now: start + Double($0) / 15) },
            reducedMotion: false, size: 27, room: 32, body: Self.body, eyes: Self.eyes, material: .flat, pixelScale: 2
        )
    }

    private func pixels(_ image: CGImage) -> [UInt8] { image.dataProvider?.data.map { [UInt8]($0 as Data) } ?? [] }

    @Test("One picture for each moment, the size of the ring's inside, and they move")
    func moves() async throws {
        let images = await pictures(.idle, count: 15).compactMap(\.image)
        #expect(images.count == 15)
        #expect(images.allSatisfy { $0.width == 64 && $0.height == 64 })
        #expect(Set(images.map { pixels($0) }).count > 10)
    }

    @Test("The body is the robot's colour, the eyes are in it above the middle, and the corners are empty")
    func painted() async throws {
        let image = try #require(await pictures(.idle, count: 1).first?.image)
        let bytes = pixels(image), row = image.bytesPerRow
        func at(_ x: Int, _ y: Int) -> [Int] { (0..<4).map { Int(bytes[y * row + x * 4 + $0]) } }
        var body = 0, eyeRows: [Int] = []
        for y in 0..<64 { for x in 0..<64 {
            let p = at(x, y)
            if p[3] == 255, abs(p[0] - 0x42) < 3, abs(p[1] - 0x85) < 3, abs(p[2] - 0xF4) < 3 { body += 1 }
            if p[3] == 255, p[0] < 0x20, p[1] < 0x20, p[2] < 0x20 { eyeRows.append(y) }
        } }
        #expect(body > 600)
        #expect(!eyeRows.isEmpty)
        // The first row is the top: the right way up.
        #expect(eyeRows.reduce(0, +) < eyeRows.count * 34)
        for (x, y) in [(0, 0), (63, 0), (0, 63), (63, 63)] { #expect(at(x, y)[3] == 0) }
    }

    @Test("An outline sent once is still there for another drawing of the figure")
    func outlinesAreKept() async throws {
        let first = try #require(await pictures(.idle, count: 1, from: 300, figure: "star").first?.image)
        let second = try #require(await pictures(.idle, count: 1, from: 300, figure: "star").first?.image)
        #expect(pixels(first) == pixels(second))
    }

    @Test("What just happened shows over the mood, and then gives way")
    @MainActor func stage() {
        let stage = RobotStage()
        stage.set(mood: .idle, gesture: nil, now: 10)
        #expect(stage.state(at: 10) == .idle)
        #expect(stage.interval(at: 10) == 1.0 / 15)
        stage.set(mood: .idle, gesture: .cheer, now: 12 - RobotGesture.cheer.duration)
        // Told again of the same one, it does not start over.
        stage.set(mood: .idle, gesture: .cheer, now: 11)
        #expect(stage.state(at: 11) == .done)
        #expect(stage.isHappy(at: 11))
        #expect(stage.interval(at: 11) == 1.0 / 30)
        #expect(stage.state(at: 12) == .idle)
        #expect(!stage.isHappy(at: 12))
        stage.set(mood: .working, gesture: nil, now: 13)
        #expect(stage.interval(at: 13) == 1.0 / 30)
    }

    @MainActor private final class Shown {
        let window: NSWindow
        let host: NSHostingView<AnyView>

        init(_ view: AnyView) {
            host = NSHostingView(rootView: view)
            host.frame = NSRect(x: 0, y: 0, width: 40, height: 40)
            window = NSWindow(contentRect: NSRect(origin: WindowCapture.offscreen, size: host.frame.size),
                              styleMask: .borderless, backing: .buffered, defer: false)
            window.isReleasedWhenClosed = false
            window.contentView = host
            window.setFrameOrigin(WindowCapture.offscreen)
            host.layoutSubtreeIfNeeded()
        }

        var picture: CGImage? {
            func find(_ view: NSView) -> RobotStageNSView? {
                view as? RobotStageNSView ?? view.subviews.lazy.compactMap(find).first
            }
            return find(host)?.shownPicture
        }

        func settle(_ seconds: Double) async throws { try await Task.sleep(for: .seconds(seconds)) }

        /// Until it is so, ten seconds at most: the engine draws for every test at once.
        func wait(until isSo: () -> Bool) async throws -> Bool {
            for _ in 0..<200 where !isSo() { try await settle(0.05) }
            return isSo()
        }
    }

    @MainActor private static func robot(_ mood: RobotMood, still: Bool) -> AnyView {
        AnyView(RobotMarkView(mood: mood, gesture: nil, size: 27, room: 32, isLive: true, ink: body, figure: "cat")
            .environment(\._accessibilityReduceMotion, still)
            // The tests count pixels, and a build machine's display may have a quarter of them.
            .environment(\.displayScale, 2))
    }

    @Test("Under Reduce Motion a figure shows the mood it is in, not the one before")
    @MainActor func still() async throws {
        // Spent is an exclamation mark in place of the body: far less of it is painted.
        func isMark(_ shown: Shown) -> Bool? {
            guard let picture = shown.picture else { return nil }
            let bytes = pixels(picture)
            return stride(from: 3, to: bytes.count, by: 4).filter { bytes[$0] == 255 }.count < 400
        }
        _ = await pictures(.idle, count: 1)
        let shown = Shown(Self.robot(.spent, still: true))
        #expect(try await shown.wait { isMark(shown) == true })
        for (mood, mark) in [(RobotMood.idle, false), (.spent, true), (.idle, false)] {
            shown.host.rootView = Self.robot(mood, still: true)
            #expect(try await shown.wait { isMark(shown) == mark }, "\(mood)")
        }
    }

    @Test("A panel hidden since Pulse was opened has a first picture and no more, until it is shown")
    @MainActor func hiddenFromTheStart() async throws {
        _ = await pictures(.idle, count: 1)
        let shown = Shown(Self.robot(.idle, still: false))
        #expect(try await shown.wait { shown.picture != nil })
        // The frames asked for before it was known to be hidden.
        try await shown.settle(1)
        let first = try #require(shown.picture)
        for _ in 0..<3 {
            try await shown.settle(0.3)
            #expect(shown.picture === first)
        }
        shown.window.orderFrontRegardless()
        defer { shown.window.orderOut(nil) }
        #expect(try await shown.wait { shown.picture !== first })
        let moving = shown.picture
        #expect(try await shown.wait { shown.picture !== moving })
        shown.window.orderOut(nil)
        try await shown.settle(1.5)
        let last = shown.picture
        try await shown.settle(0.6)
        #expect(shown.picture === last)
    }
}
