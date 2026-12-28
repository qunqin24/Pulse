# Website

The product page, in `site/`, published at <https://qunqin24.github.io/Pulse/>. English is at the root and the README's other languages are in `zh/`, `zh-hant/`, `ja/`, `ko/` and `ru/`. Static files with no dependencies: no framework, no web fonts, no analytics, nothing loaded from another host.

## Building

```bash
./Scripts/build-site.py
```

It writes `build.noindex/site`. Serve that folder to look at it (`python3 -m http.server`); opened as a file, the scripts do not load.

| File | Holds |
|---|---|
| `site/index.html` | The one template every language is made from |
| `site/strings.json` | The page's own sentences, per language. Every language has the same keys; the build stops when one differs |
| `site/accounts.json` | The example accounts in the panel |
| `site/spend.json` | The example agents, models, projects, sessions and hours behind Token spend, Token activity and the detailed card. The agents' year is made up in `page.js`, the same on every visit; the sessions' names are `spend_sessions` in `strings.json` |
| `site/style.css` | The look |
| `site/panel.js` | The panel |
| `Sources/Pulse/YearRecap/robots/robots.js` | The robots: runs the app's bundled Open Bot Avatar and paints its frames on canvases |
| `Sources/Pulse/YearRecap/robots/fluffy.js` | The robots' fluffy material: the same bundle's meshes and shaders, drawn with WebGL2 |
| `site/page.js` | What each section does with them |
| `site/chrome.js` | The top bar's menus, on every page |
| `site/docs.html`, `site/docs.css`, `site/docs.js` | The documentation's one template, its look, and its contents list |
| `site/docs.json` | The documentation's own few words, per language |
| `site/world.json` | The dotted map behind the languages, drawn by `Scripts/world-dots.py`, which holds its coastlines. Run it after changing them |
| `site/recap/<language>/` | The month's recap cards |
| `site/review/<language>/` | Pages of the year in review |
| `site/utilities/<language>.webp` | This Mac's figures on the panel, with their cards |

The style sheet and the scripts are linked with a stamp of their contents, because GitHub Pages lets a browser keep a file for ten minutes and a new page must not run an old script.

Read from the app, never written by hand:

- the **version**, from `appcast.xml`, which offers a version only once its download exists;
- the **services**, from the two provider tables in [supported-services.md](supported-services.md). The build stops when their number is not `Provider`'s;
- the number of **local clients**, from the README;
- the number of **status pages**, from the README;
- the **robot figures**, from `RobotFigures`, and their renderer, from `Sources/Pulse/Resources`, published with its MIT licence at the top of the file;
- the **odds** of the year in review's robots, from `EGGS` in `YearRecap/posters/bot.js`;
- the **marks**, and the **app's own wording** (limit names, "left", the notifications, the docking and surface names), from `Sources/Pulse/Resources`.

The sentences follow [development.md](development.md#writing-users-can-read) like the rest of what users read.

The recap cards are `RecapRenderTests`' month deck ([testing.md](testing.md#rendered-for-review)). After the cards change, render them again and convert each language's `month-<n>-<card>.png` with `cwebp -q 84 -resize 720 0` into `site/recap/<language>/<n>-<card>.webp`.

The utilities' pictures are drawn in all six languages at once: `PULSE_README_SHOTS=<folder> PULSE_README_ONLY=utilities-site swift test --filter ReadmeScreenshotRenderTests`, then `cwebp -q 86 utilities-<language>.png -o site/utilities/<language>.webp`. The Windows section uses the app's own posters (`windows-poster-<language>.webp`) and links to the pre-releases, which "latest" never shows.

The year in review's pictures come from `node Prototypes/year-recap/tools/website.mjs`, with the prototype's server and hidden browser running ([year-recap-prototype.md](year-recap-prototype.md)). It writes all six languages. Run it again after those pages change, or the odds, which are printed on them.

**The section names three robots, Pixel, Firefly and Golden, with their base odds, and nothing else that is hidden.** The rainbow, the upgrades and the downgrade, and the group photo at the end are for people to find: no text, picture or odds of them on the website (the maintainer's decision, 2026-12-26).

## Documentation

`docs/` in every language is the user's documentation, made from Markdown in the repository by `Scripts/site_docs.py`, which `build-site.py` runs. **The app's links open these pages** ([`Documentation`](../Sources/Pulse/App/Documentation.swift), and on Windows [`documentation.rs`](../core/crates/pulse-shell/src/documentation.rs)): Setup help, How to write an extension, and the integrations' Installation guide, each in the language Pulse is set to. A page has to be published before a version that links to it is released.

| Pages | Made from |
|---|---|
| `docs/`, `docs/<guide>/` | `Docs/guide/<language>/<guide>.md`, all thirteen in all six languages. `GUIDES` in `site_docs.py` is their order |
| `docs/setup/<service>/` | `Docs/setup/<service>.md` in English and `Docs/setup/zh-Hans/<service>.md`. In another language the page is the English one, and says so; a file in `Docs/setup/<language>/` replaces it |
| `docs/setup/` | The list in `Docs/setup/README.md` |

- **When the app changes, change the guide in all six languages in the same commit**, and a service's page in both. The guides are written for users; the documents beside them (`extensions.md`, `integrations.md`, `json-output.md`) are the contracts for developers, and the two have to agree.
- The files stay where they are and keep their names: versions before the website had documentation link to `Docs/setup/<service>.md`, `Docs/extensions.md` and `Docs/integrations.md` on GitHub.
- **The builder knows only the Markdown these pages use** and stops at anything else, at a link or an anchor that leads nowhere, at a guide missing in a language, and at a table with uneven rows. The first paragraph is the page's description.
- A link to another document of the repository goes to GitHub. The pictures are those of `Docs/images` that a page names.
- `DocumentationTests` checks the Mac's side, and the tests in `documentation.rs` the Windows one: the address of each language, and a page for every provider.

## Sections

In order: the reading, card contents, ring options, robots, notifications, menu bar, docking, surfaces, services, token spend, token activity, recaps, year in review, window starter, developers, the remaining features, languages, privacy, download. What can be switched in the app can be switched here: a button carries `data-set`, and `data-toggle` when it is a switch. `page.js` hands the choice to the section's panel, and to the section itself as a `choice` event.

Token spend and Token activity follow `TokenSpendView` and `TokenActivityView` in what they show and in their words: the spans, the four splits, one agent at a time, the year as days, weeks or a running total, and the split by kind, hours and streaks. The span and the agent chosen in the first apply to the second. Check them against the code rather than `Docs/images`, whose Token spend pictures are older than the pane.

The card's switches follow `CardPart.available`: a part the chosen account cannot show is dimmed, so the page does not promise Claude Code's prompt cache or Codex's reset credits to every service. The balance ring in the ring section is `BalanceRing` measured since the last top-up, on an account of its own that has no window, second limit or agent.

**The privacy section says it lists every connection Pulse makes.** When the app contacts a new host, add it there. The update mirror (`update.qunqin.org`, [update-mirror.md](update-mirror.md)) was missing until 2026-12-25.

The window starter's section says it is off by default, is not Anthropic's or OpenAI's feature and can put an account at risk, as the app's confirmation does ([window-starter.md](window-starter.md)). Keep that sentence with it.

The large ring stands on the page itself, in the light surface's colours. It has been a black disc and a magnified strip of the panel; both repeated the real panel beside it. The card stays shut in that section (`cardless`), where it would cover the ring.

The menu bar's menu follows `MenuDashboard` and `AppDelegate.populateMenu`, in the app's points (`--m`): change them together. Its Refresh, panel, Settings and Quit items are pictures.

The robots are flat or fluffy, as in the app. Without WebGL2 they stay flat, as the app's do without Metal.

The map's flags carry a language's name, not a national flag, and the map has no borders: Pulse is translated into languages, and one is spoken in many countries. `FLAGS` in `build-site.py` places them. Each is a link to the page in that language, and all show one number of tokens in that language's units. The build stops when the app's languages and the page's differ. In a narrow window the flags stand below the map.

A set phrase such as 「一目了然」 is used once on the page at most, in any language.

## Light and dark

The page follows the system's appearance, and the menu in the header can fix it to light or dark. The choice is kept in the browser (`localStorage`, `theme`); System removes it. The script in the page's head sets `data-theme` before anything is drawn, so the page does not flash.

Colours are the variables at the top of `style.css`, from [brand-colors.md](brand-colors.md); the dark ones are under `:root[data-theme=dark]`. A colour that is the same in either appearance has a name of its own (`--night`, `--on-lime`): `--ink` is text, and turns light. The robots, recaps, developers and languages sections and the surfaces' wallpaper are dark in both. The menu bar's menu has a dark version, as in macOS; the panel stays black, as in the app, with an outline, and lighter when it is folded to a line.

## The panel

Drawn in code, not a screenshot. Its sizes, outlines, colours and springs are copied from `DockLayout`, `DockBerthShape`, `DetailCardLayout`, `UsageBubbleShape`, `UsageRingView`, `ContinuousCorner` and `UsageTint`; when one of those changes, change `panel.js` with it. It shows what is left (the app's "Show what's left"). The figures are examples and the page says so; the reset times are worked out from the visitor's clock.

- **From 1000px wide** there is one panel, fixed to the window's edge. Each section's `data-panel` says how it stands there: `dock`, `surface`, `folds` (when idle), `pinned` (the card stays open), `select`, and the ring and card options in `PLAIN` (`panel.js`). A visitor's own choice in a section is kept for that section.
- **Narrower**, it docks at the end of the first section, and the sections that need a panel have their own in a `.stage`.

The glass is a blur behind the panel's outline; a browser has no Liquid Glass. The card and its tail are **one** outline: laid over each other, the tail's edge shows through the glass as a seam.

In a wide window the page comes to rest on whole sections (`rests` and `settled` in `page.js`): on in the direction scrolled from the section the reader was in, or to the nearest after a longer way. A section taller than the window scrolls freely inside. `scroll-snap-type` is not used because it returns one notch of a wheel to where it started. Narrow windows and Reduce Motion do without.

The page hides its scroll bar, which would stand between the panel and the window's edge.

The large reading follows the ring pointed at. It is hidden from screen readers, which get the heading and the labelled rings instead. With Reduce Motion on, nothing moves by itself and the recap cards scroll sideways by hand.

## Windows

The page says a Windows version is coming soon, in the first section and beside the download (`windows` in `strings.json`), with no date. Replace both when there is one to download.

## Publishing

`.github/workflows/pages.yml` publishes on a push to `main` that touches the site or what it reads, and after each successful release. It needs the repository's **Settings › Pages › Source** set to **GitHub Actions**, once.
