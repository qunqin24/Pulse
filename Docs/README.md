# Docs

Maintained map. Change the topic file that owns a behaviour in the same patch as the code. [CLAUDE.md](../CLAUDE.md) is a short AI entry; [CONTRIBUTING.md](../CONTRIBUTING.md) is the human process.

`Docs/` is the only docs tree. Investigation notes that are not “how it works now” live under [history/](history/) rather than being folded into current architecture.

## Start here

Topic docs, at the top of this folder. Subfolders are under [Folders](#folders).

| Doc | Owns |
|---|---|
| [features.md](features.md) | Every feature in full, the long form of the README's list (English) |
| [supported-services.md](supported-services.md) | The 87 providers and how each is read, and the Token spend sources, as the README used to list them (English) |
| [architecture.md](architecture.md) | App shell, settings state, first-run / offer-once, login item, defaults domain |
| [rust-core/README.md](rust-core/README.md) | The Rust core shared with Windows, the Mac's default since 2027-01-02 ([mac.md](rust-core/mac.md) has how it is connected and switched off); the rest is how the move was planned — phases, parity with Swift, work packages, the briefs for the lead and the implementers (Chinese) |
| [windows-shell.md](windows-shell.md) | The Windows prototype (`windows/Pulse`, `windows/PulseSettings`, `pulse-shell`): how it is split, built and run. The rest is a plan, not current behaviour: the Windows-only work outside the Rust core (browser cookies, notifications, signing, updates) and the questions still open (Chinese) |
| [windows-packaging.md](windows-packaging.md) | The Windows CI build, installer and portable zip: layout, private .NET, smoke run, signing placeholder (Chinese) |
| [networking.md](networking.md) | System/manual proxy boundary, URLSession coverage, helper environment, Sparkle exception |
| [refresh-and-data.md](refresh-and-data.md) | Refresh loop, cache, connection diagnostics and server replies, activity, ledger, forecast, estimate, currency, chart hover |
| [token-spend.md](token-spend.md) | Token spend pane: agents read, model drill-down, pricing, what may be said about the figures |
| [token-spend-sources.md](token-spend-sources.md) | The complete agent/source catalog: default macOS location, format, counters reported, evidence level |
| [recap.md](recap.md) | The shareable month and year recap cards: which cards a recap gets, nil means left out, language rules, the review render |
| [brand-colors.md](brand-colors.md) | Pulse's own colours: the icon's three, the shades beside them, what each is for, and the website's dark ones (Chinese) |
| [year-recap-prototype.md](year-recap-prototype.md) | The animated year in review's pages: what each one is for, the letter, the robots, the sound, and how to preview and check them; how they run in the app is in recap.md (Chinese) |
| [notifications.md](notifications.md) | When Pulse posts a notification, and what it refuses to say |
| [development.md](development.md) | Localization, resources, layout budgets, how to add UI |
| [testing.md](testing.md) | What `swift test` covers, fixtures, why the gaps are gaps |
| [power.md](power.md) | What Pulse costs to keep running: measuring a change, the formula, the estimates for other chips, the power test in Settings |
| [json-output.md](json-output.md) | The `--json` contract for status lines and scripts |
| [integrations.md](integrations.md) | Raycast, tmux, sketchybar, shell prompt setup and account links |
| [extensions.md](extensions.md) | The extension contract: folder, manifest, how a program is run, what it prints |
| [window-starter.md](window-starter.md) | Starting Claude Code's and Codex's usage windows after a reset: the risk confirmation, when, and what is sent |
| [build-from-source.md](build-from-source.md) | Toolchain, `swift build`, `#Preview`, local run |
| [releasing.md](releasing.md) | Tag, bundle, Sparkle, DMG, CI |
| [update-message.md](update-message.md) | The maintainer's note shown after an update: when, from where, the window |
| [update-mirror.md](update-mirror.md) | update.qunqin.org: the Cloudflare mirror of the feed and downloads, deploying it, how the app picks GitHub or the mirror |
| [website.md](website.md) | The website in `site/`: how it is built, what it reads from the app, publishing it on GitHub Pages |
| [windows-film](../Prototypes/windows-film/README.md) | The film for Windows users, as a web page that plays by itself and as MP4: how to build, change and export it (Chinese) |
| [ollama-cloud.md](ollama-cloud.md) | The current contract for Ollama Cloud: how usage is read from a signed-in page (no quota API); [providers/ollama-cloud.md](providers/ollama-cloud.md) only places it in the matrix |

## Folders

| Folder | Holds |
|---|---|
| [ui/](ui/README.md) | Panel geometry, input, rail menu, shortcuts, glass/rings, settings window |
| [providers/](providers/README.md) | Per-provider routes, auth, cookies, extra accounts, service status pages. Current routes and sign-in behaviour live here; do not duplicate them in architecture or UI docs |
| [guide/](guide/) | The user's guides, one folder per language, published on the website ([website.md](website.md#documentation)). A change a user can see changes its guide in all six languages |
| [setup/](setup/) | One page per provider, for users: where the key or login comes from and where it goes in Pulse. Published on the website, and opened by **Setup help** in the app (`ConnectionRemedy.helpURL`), so a new provider needs one, and a changed settings label or failure message means updating its page, in English and in `setup/zh-Hans/`; no internals |
| [decisions/](decisions/README.md) | Why / failure lessons |
| [history/](history/) | Investigation notes and snapshots kept as evidence, not contracts; where one disagrees with a topic doc or the code, the doc and the code win. [grok-bot-usage.md](history/grok-bot-usage.md): the Grok Bot / Cursor “Sand” investigation. [entropy-audit.md](history/entropy-audit.md): 2026-09-26 snapshot of structural debt |
| [images/](images/) | Screenshots and animations used by the READMEs, [features.md](features.md), [token-spend.md](token-spend.md) and [ui/rings-and-surface.md](ui/rings-and-surface.md). `panel.png`, `glass.webp`, `detailed-card.png`, `rings.png`, `menu-bar.png`, `placement.png`, `utilities.png`, `recap.png` and `status-diagnostics.png` are drawn from the code by `ReadmeScreenshotRenderTests`, `settings.webp` by `SettingsScreenshotRenderTests`, and the `spend*.webp` and `account-*.webp` ones by `SpendScreenshotRenderTests`; to make them again, see [testing.md](testing.md#rendered-for-review) |
| [icons/](icons/) | The provider and agent marks (SVG) drawn in the tables of [supported-services.md](supported-services.md); generated by `Scripts/readme-icons.py`, see [development.md](development.md) |

## Outside this folder

- Release notes: what each release changed, and the source of both the GitHub release page and the Sparkle update text, is [../CHANGELOG.md](../CHANGELOG.md). How a release is cut: [releasing.md](releasing.md).
- [../README.md](../README.md) with [zh-CN](../README.zh-CN.md) / [zh-Hant](../README.zh-Hant.md) / [ja](../README.ja.md) / [ko](../README.ko.md) / [ru](../README.ru.md) — product pages. Keep all six in parity. They are not the architecture source of truth.
