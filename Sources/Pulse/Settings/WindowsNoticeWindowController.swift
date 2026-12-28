// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import AppKit
import SwiftUI

/// The card `WindowsNotice` is shown in: a sheet of Liquid Glass with no window
/// around it, in the middle of the screen until it is closed.
@MainActor
final class WindowsNoticeWindowController {
    let window: NSPanel

    init(open: @escaping (URL) -> Void = { NSWorkspace.shared.open($0) }) {
        let window = NoticePanel(
            contentRect: NSRect(origin: .zero, size: WindowsNoticeView.canvas),
            styleMask: [.borderless, .nonactivatingPanel],
            backing: .buffered, defer: false
        )
        self.window = window
        window.isReleasedWhenClosed = false
        window.isOpaque = false
        window.backgroundColor = .clear
        // The glass brings its own; the window's would be drawn round the
        // light the card is made of.
        window.hasShadow = false
        window.hidesOnDeactivate = false
        // Without a title bar or a Dock icon there would be no way back to it
        // from behind another window.
        window.level = .floating
        window.becomesKeyOnlyIfNeeded = true
        window.contentView = FirstClickHostingView(rootView: WindowsNoticeView(
            close: { [weak window] in window?.close() },
            open: { [weak window] in
                open(WindowsNotice.page)
                window?.close()
            }
        ))
        refreshTitle()
    }

    /// In front, without taking the keyboard from the app in use, as the note
    /// after an update does (`UpdateMessageWindowController.show`).
    func show() {
        window.center()
        window.orderFrontRegardless()
    }

    /// Never drawn; it is what VoiceOver calls the window.
    func refreshTitle() {
        window.title = .localized("Pulse for Windows")
    }
}

/// Borderless windows refuse the keyboard, and with it Esc and VoiceOver.
private final class NoticePanel: NSPanel {
    override var canBecomeKey: Bool { true }

    override func cancelOperation(_ sender: Any?) { close() }
}

/// What the card is dragged by: everything on it but its buttons.
///
/// `isMovableByWindowBackground` does nothing here, since the hosting view
/// takes every press for SwiftUI. This lies under the card, whose words and
/// picture let the press through to it.
struct NoticeDragArea: NSViewRepresentable {
    final class Area: NSView {
        override func mouseDown(with event: NSEvent) { window?.performDrag(with: event) }
        override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
    }

    func makeNSView(context: Context) -> Area { Area() }
    func updateNSView(_ view: Area, context: Context) {}
}

struct WindowsNoticeView: View {
    let close: () -> Void
    let open: () -> Void
    @State private var copied = false

    static let width: CGFloat = 440
    /// Room for the glass's own shadow.
    static let margin: CGFloat = 36
    /// The window, which does not follow the words: high enough for the longest
    /// of the six languages, with the card in its middle.
    static let canvas = CGSize(width: width + 2 * margin, height: 600)

    private let shape = RoundedRectangle(cornerRadius: 30, style: .continuous)

    var body: some View {
        card.frame(width: Self.canvas.width, height: Self.canvas.height)
    }

    var card: some View {
        VStack(alignment: .leading, spacing: 0) {
            // It says again what the words under it say.
            WindowsPoster()
                .accessibilityHidden(true)
                .clipShape(RoundedRectangle(cornerRadius: 18, style: .continuous))
                .overlay {
                    RoundedRectangle(cornerRadius: 18, style: .continuous)
                        .strokeBorder(.white.opacity(0.18), lineWidth: 1)
                }
                .allowsHitTesting(false)

            Text(localized: "Pulse is now on Windows")
                .font(.system(size: 22, weight: .semibold))
                .padding(.top, 20)
                .allowsHitTesting(false)

            Text(localized: "The preview has the usage rings, every service's limits, token spend and the year in review. If you also use a Windows PC, give it a try.")
                .font(.system(size: 13))
                .foregroundStyle(.white.opacity(0.9))
                .lineSpacing(3)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.top, 8)
                .allowsHitTesting(false)

            Text(localized: "Requires 64-bit Windows 10 or Windows 11. Windows and the icons on its taskbar are trademarks of Microsoft.")
                .font(.system(size: 11))
                .foregroundStyle(.white.opacity(0.7))
                .fixedSize(horizontal: false, vertical: true)
                .padding(.top, 8)
                .allowsHitTesting(false)

            HStack(spacing: 10) {
                Button(action: open) {
                    Text(localized: "View the download page").frame(maxWidth: .infinity)
                }
                .modifier(NoticeButton(prominent: true))
                .keyboardShortcut(.defaultAction)

                // The PC is another computer, so the address has to get there.
                Button {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(WindowsNotice.page.absoluteString, forType: .string)
                    copied = true
                } label: {
                    Text(copied ? String.localized("Copied") : String.localized("Copy link"))
                        .frame(maxWidth: .infinity)
                }
                .modifier(NoticeButton(prominent: false))
            }
            .padding(.top, 20)
        }
        .foregroundStyle(.white)
        .padding(20)
        .frame(width: Self.width)
        .background { surface.allowsHitTesting(false) }
        .background { NoticeDragArea() }
        // On the corner, as a notification has it: inside, it would lie on the
        // poster.
        .overlay(alignment: .topLeading) { closeButton.offset(x: -8, y: -8) }
        // White on a dimmed glass whatever the Mac's appearance, as the panel
        // is and for the reason given there (`PanelSurface`).
        .environment(\.colorScheme, .dark)
    }

    private var closeButton: some View {
        Button(action: close) {
            Image(systemName: "xmark")
                .font(.system(size: 11, weight: .bold))
                .foregroundStyle(.white.opacity(0.9))
                .frame(width: 26, height: 26)
                .background(Color(white: 0.2), in: Circle())
                .overlay { Circle().strokeBorder(.white.opacity(0.25), lineWidth: 1) }
                .contentShape(Circle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(String.localized("Close"))
        .help(String.localized("Close"))
    }

    @ViewBuilder
    private var surface: some View {
        if #available(macOS 26, *) {
            Color.clear
                // Darker than the panel: these are sentences, to be read
                // whatever lies behind them.
                .glassEffect(.clear.tint(.black.opacity(0.62)), in: shape)
                .background(shape.fill(PanelGlass.claim))
        } else {
            shape.fill(.ultraThinMaterial).overlay { shape.strokeBorder(.white.opacity(0.14), lineWidth: 1) }
        }
    }
}

private struct NoticeButton: ViewModifier {
    let prominent: Bool

    func body(content: Content) -> some View {
        content
            .font(.system(size: 13, weight: .medium))
            .buttonStyle(NoticeButtonStyle(prominent: prominent))
    }
}

/// A capsule on the glass. Glass on glass is what Apple advises against, and
/// the system's prominent button turns grey in a window that is not key, which
/// this one is not when it appears.
private struct NoticeButtonStyle: ButtonStyle {
    let prominent: Bool

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .lineLimit(1)
            .minimumScaleFactor(0.8)
            .foregroundStyle(prominent ? Color.black : .white)
            .padding(.horizontal, 14)
            .frame(height: 36)
            .background(prominent ? Color.white : .white.opacity(0.16), in: Capsule())
            .contentShape(Capsule())
            .opacity(configuration.isPressed ? 0.7 : 1)
    }
}

/// The poster of Pulse for Windows in the reader's language, made from the
/// film's cover (`Prototypes/windows-film/render.mjs posters`).
struct WindowsPoster: View {
    var body: some View {
        if let image = Self.image(in: UpdateMessage.language()) {
            Image(nsImage: image)
                .resizable()
                .interpolation(.high)
                .aspectRatio(16 / 9, contentMode: .fit)
        }
    }

    static func image(in language: String) -> NSImage? {
        Bundle.module.url(forResource: "windows-poster-\(language)", withExtension: "webp").flatMap(NSImage.init(contentsOf:))
    }
}

#Preview {
    WindowsNoticeView(close: {}, open: {})
        .background(LinearGradient(colors: [.pink, .orange, .mint], startPoint: .top, endPoint: .bottom))
}
