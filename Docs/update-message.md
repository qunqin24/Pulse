# Message after an update

After an update Pulse can show a short window, "A note from the developer", with whatever the maintainer wants to say for that version. It is not the release notes: those are the CHANGELOG entry, which Sparkle already shows before the update. Writing one: [../Messages/README.md](../Messages/README.md).

Code: [`UpdateMessage.swift`](../Sources/Pulse/App/UpdateMessage.swift), [`UpdateMessageWindowController.swift`](../Sources/Pulse/Settings/UpdateMessageWindowController.swift).

Windows follows the same rules and reads the same files: [`message.rs`](../core/crates/pulse-shell/src/message.rs), described in [windows-shell.md](windows-shell.md).

## When it shows

- **Only after an update, on every launch, until "Don't show again".** `UpdateMessage.noteLaunch` records the version at each launch (`settings.lastLaunchedVersion`); a launch of a different version than the last one marks that version pending (`settings.updateMessagePending`). It is due while pending and not dismissed (`settings.updateMessageDismissed`, one version — the next update's message still shows). Closing the window without dismissing brings it back on the next launch: the maintainer's choice.
- **A fresh install shows nothing.** It is told apart from the first update to carry this feature, which also has no recorded version, by `settings.hasRun`. That key is written when settings are restored, even on a fresh install, so `noteLaunch` runs in `main` before the restore and after `LegacyDefaults.migrateIfNeeded()` (which decides the defaults domain).
- **Bundles only.** A `swift run` build has no version and records nothing.
- **No message, no window.** A version with no file, a reply other than 200, an empty file, or no answer within 15 seconds shows nothing and changes nothing; the version stays pending, so a message added after the release appears on the next launch.

## The Windows notice

One card that is **not** a message and not fetched: `WindowsNotice` ([`WindowsNotice.swift`](../Sources/Pulse/App/WindowsNotice.swift), [`WindowsNoticeWindowController.swift`](../Sources/Pulse/Settings/WindowsNoticeWindowController.swift)), which says that Pulse also runs on Windows, with a button for the download page and one that copies its address, since the PC is another computer.

- **Once for each Mac, and only for somebody who already used Pulse** (`settings.windowsNoticeWaits`, decided beside `noteLaunch`). It counts as seen once it is on screen. A fresh install never sees it.
- **One window at a time.** On a launch that has a message to show, or while services are still being chosen, it waits for the next launch.
- **The address is the list of prereleases** (`releases?q=prerelease:true`), which only the Windows previews are, so a newer preview needs no new Mac version. Change it when Windows leaves preview.
- A borderless, non-activating panel of clear Liquid Glass, dimmed more than the usage panel because it holds sentences; a blur before macOS 26. It floats, since with no title bar and no Dock icon there would be no way back to it. It is dragged by anything but its buttons, through a view of its own (`NoticeDragArea`): the hosting view takes the press that `isMovableByWindowBackground` waits for. Its poster is `Resources/windows-poster-<language>.webp`, the cover of the [Windows film](../Prototypes/windows-film/README.md) with words of its own; the icons on the taskbar are Microsoft's, so the card says so. `PULSE_WINDOWS_NOTICE_SHOT=<folder> swift test --filter WindowsNoticeTests` writes pictures of it.

## Where it comes from

`https://raw.githubusercontent.com/qunqin24/Pulse/main/Messages/<version>/<language>.md`, fetched once per launch off the launch path, ignoring the local cache so a corrected message is the one shown. The language is Pulse's own setting, or macOS's choice among the six when it follows the system; a language without a file falls back to `en.md`.

Through `NetworkSession`, so the Network setting applies as to any other request ([networking.md](networking.md)). It sends nothing but the request for the file: GitHub sees the address it comes from and the version in the path, as it already does for Sparkle's appcast.

## The window

A regular titled window, 440 × 360, centred, brought to the front **without taking the keyboard from the app in use** (`orderFrontRegardless`, no `NSApp.activate`): it comes by itself after a launch, which may be a login or an update that installed itself while someone was typing elsewhere. Its buttons answer the first click all the same. "Pulse <version>" as the heading, then the paragraphs (split on blank lines; inline Markdown — bold, italics, code, links — rendered, anything else shown as typed; selectable), then **Don't show again** and **Close** (the default button). Its title follows a change of language like the other windows.
