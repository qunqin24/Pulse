// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import AppKit
import KubaiIcons
import SwiftUI

typealias PulseSymbol = KubaiLineName

/// The default Kubai line initializer plays on pointer entry and respects
/// Reduce Motion. Only AppKit menu items need a static template.
struct PulseIcon: View {
    @Environment(\.isEnabled) private var enabled
    @Environment(\.backgroundProminence) private var prominence
    let symbol: PulseSymbol
    var size: CGFloat = 16
    var color: Color = .primary

    var body: some View {
        KubaiLineIcon(
            symbol, size: size, strokeWidth: size < 14 ? 2.6 : (size < 18 ? 2 : 1.8),
            variant: .outline, color: prominence == .increased ? .white : color
        )
        .opacity(enabled ? 1 : 0.38)
    }

    static func template(_ symbol: PulseSymbol, size: CGFloat = 16) -> NSImage? {
        let renderer = ImageRenderer(content: KubaiLineIcon(symbol, progress: 0, size: size, color: .black))
        renderer.scale = 2
        let image = renderer.nsImage
        image?.isTemplate = true
        return image
    }
}
