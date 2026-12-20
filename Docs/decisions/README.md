# Decisions

Why something is the way it is, what failed, and measurements taken at the time. **Historical, not newly verified.** Current behaviour lives in the topic docs; link here instead of retelling the whole story.

A decision records a reason, not proof the measurement still holds — a local probe logged here once disagreed with real input, so do not promote one to a verified claim. Evidence levels and what a probe cannot show: [../../CONTRIBUTING.md](../../CONTRIBUTING.md) (Evidence levels), [../testing.md](../testing.md).

| Decision | Current doc |
|---|---|
| [never-strip-previews.md](never-strip-previews.md) | [../build-from-source.md](../build-from-source.md) |
| [panel-frame.md](panel-frame.md) | [../ui/panel-geometry.md](../ui/panel-geometry.md) |
| [hover-and-drag.md](hover-and-drag.md) | [../ui/input.md](../ui/input.md) |
| [liquid-glass.md](liquid-glass.md) | [../ui/rings-and-surface.md](../ui/rings-and-surface.md) |
| [adaptive-refresh.md](adaptive-refresh.md) | [../refresh-and-data.md](../refresh-and-data.md) |
| [reported-figures.md](reported-figures.md) | [../refresh-and-data.md](../refresh-and-data.md) |
| [bundle-and-defaults.md](bundle-and-defaults.md) | [../architecture.md](../architecture.md), [../releasing.md](../releasing.md) |
| [release-notes-in-changelog.md](release-notes-in-changelog.md) | [../releasing.md](../releasing.md) |
| [sdk-stamp-and-appearance.md](sdk-stamp-and-appearance.md) | [../releasing.md](../releasing.md) |
| [localization.md](localization.md) | [../development.md](../development.md) |
| [bot-mark-removed.md](bot-mark-removed.md) — why the animated mark was removed, what a replacement had to be, and the CX ArtLab robot and then Open Bot Avatar's figures that replaced it | [../ui/rings-and-surface.md](../ui/rings-and-surface.md) |
| [settings-window-title-bar.md](settings-window-title-bar.md) — how System Settings' title bar was matched, and every variant that missed | [../architecture.md](../architecture.md) |
| [bundled-zstd-decoder.md](bundled-zstd-decoder.md) — why zstd's decoder is compiled in instead of loaded from the Mac | [../token-spend-sources.md](../token-spend-sources.md#compression) |
| [rust-core.md](rust-core.md) — why the readers move to a Rust core shared with a Windows version, and how parity with Swift is proven | [../rust-core/README.md](../rust-core/README.md) |

When the *reason* changes, edit the decision. When only the current fact changes (counts, intervals), edit the topic doc.
