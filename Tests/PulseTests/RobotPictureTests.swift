// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import AppKit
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
        stage.mood = .idle
        #expect(stage.state(at: 10) == .idle)
        #expect(stage.interval(at: 10) == 1.0 / 15)
        stage.shown = (.cheer, 12)
        #expect(stage.state(at: 11) == .done)
        #expect(stage.isHappy(at: 11))
        #expect(stage.interval(at: 11) == 1.0 / 30)
        #expect(stage.state(at: 12) == .idle)
        #expect(!stage.isHappy(at: 12))
        stage.mood = .working
        #expect(stage.interval(at: 13) == 1.0 / 30)
    }
}
