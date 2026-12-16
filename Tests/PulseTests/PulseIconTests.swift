import AppKit
import Testing
@testable import Pulse

@MainActor
struct PulseIconTests {
    @Test("Menu artwork renders as nonempty Kubai templates")
    func menuTemplates() throws {
        for symbol in [PulseSymbol.rotateCw, .compass, .chartPie] {
            let template = try #require(PulseIcon.template(symbol))
            #expect(template.isTemplate)
            let data = try #require(template.tiffRepresentation)
            let pixels = try #require(NSBitmapImageRep(data: data))
            #expect((0..<pixels.pixelsWide).contains { x in
                (0..<pixels.pixelsHigh).contains { y in (pixels.colorAt(x: x, y: y)?.alphaComponent ?? 0) > 0 }
            })
        }
    }
}
