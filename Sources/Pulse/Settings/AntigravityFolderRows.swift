// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import AppKit
import SwiftUI

/// Extra local folders only. Automatically discovered stores and manual
/// symlinks are not settings that can be removed here.
struct AntigravityFolderRows: View {
    let changed: @MainActor () -> Void
    @State private var folders: [URL] = []
    @State private var message: String?
    @State private var busy = false

    var body: some View {
        Group {
            SettingsRow(
                String.localized("Antigravity ACP folders"),
                subtitle: String.localized("Add missing sessions here. ACP usage counts toward Antigravity CLI."),
                symbol: .folderPlus
            ) {
                Button(String.localized("Add Folder…")) { choose() }
                    .fixedSize()
            }
            .pageTask { await update() }
            .onPageLeft { message = nil }
            if let message {
                Text(verbatim: message)
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, 14)
                    .padding(.bottom, 10)
            }
            ForEach(folders, id: \.path) { folder in
                SettingsRowDivider()
                HStack(spacing: 12) {
                    PulseIcon(symbol: .folder, size: 16, color: .secondary)
                    Text(verbatim: (folder.path as NSString).abbreviatingWithTildeInPath)
                        .lineLimit(1)
                        .truncationMode(.middle)
                        .help(folder.path)
                    Spacer(minLength: 0)
                    Button(String.localized("Remove")) {
                        Task { await update(.remove(folder)) }
                    }
                    .help(String.localized("Stop scanning this folder. Files on disk and previously recorded usage are kept."))
                }
                .padding(.horizontal, 14)
                .frame(minHeight: 44)
            }
        }
        .disabled(busy)
    }

    private func choose() {
        let panel = NSOpenPanel()
        panel.canChooseFiles = false
        panel.canChooseDirectories = true
        panel.canCreateDirectories = false
        panel.showsHiddenFiles = true
        panel.prompt = String.localized("Add")
        panel.message = String.localized("Choose a conversations folder, its parent, or a folder containing separate chats. For Paperclip, choose acpx.")
        panel.begin { response in
            guard response == .OK, let folder = panel.url else { return }
            Task { await update(.add(folder)) }
        }
    }

    private func update(_ change: AntigravityFolderStore.Change? = nil) async {
        busy = true
        defer { busy = false }
        message = nil
        do {
            folders = try await AntigravityFolderStore.shared.folders(change)
            if change != nil { changed() }
        } catch AntigravityFolderStore.Failure.noProfiles {
            message = String.localized("No conversations folder found. Choose a folder with local Antigravity sessions.")
        } catch AntigravityFolderStore.Failure.duplicate {
            message = String.localized("This folder is already on the list.")
        } catch {
            message = String.localized("Pulse couldn’t read or save the folder list.")
        }
    }
}
