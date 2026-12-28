# Recap cards

Shareable 1080 × 1920 cards for a day, a week, a month or a year of Token spend: a one-page poster and a short deck. The facts are `Recap` (`Usage/Recap.swift`); this page owns how they are drawn and the window that shows and exports them. Views are `Settings/Recap*.swift`: the recap belongs to the settings side, not the panel.

Named **日报** / 周报 / **月报** / 年报 in Chinese and `Daily Recap` / `Weekly Recap` / `Monthly Recap` / `Yearly Recap` in English; Japanese (1 日のまとめ, 週間まとめ), Korean (일간 / 주간 리포트) and Russian (**Итоги дня** / **Итоги недели** / **Итоги месяца** / **Итоги года**) have their own words, written rather than converted.

The animated year in review is a window of its own, played from here: [The year in review](#the-year-in-review).

## The cards

| Card | Month | Year | Needs |
|---|---|---|---|
| Poster (`poster`) | yes | yes, with twelve month bars where the month has its calendar | any tokens |
| Opener (`opener`) | month number, headline, an agent lineup (the top agent a big ink tile, up to three more, a lime "in all" tile), a roster with each agent's days as a strip | the year, the same, the strip a cell per month | `agents` |
| Calendar (`calendar`) | the total with its change on the month before, every day a cell, three tiles (active days ring, streak chain, busiest day), the weeks, weekdays against the weekend | — | a day with tokens |
| Year calendar (`yearCalendar`) | — | the total, twelve small calendars, the same three tiles | a day with tokens |
| Months (`months`) | — | twelve rows (busiest in ink) and weekdays against the weekend | twelve months |
| Timetable (`timetable`) | peak hour, a 24-hour dial, when the day starts and ends, four parts of the day, 24 bars, seven weekdays | same | `hours` and `peakHour` |
| Payback (`payback`) | cost and multiple, a ruler (the used bar cut by model), three tiles, cache against no cache, spend by model with the maker's mark, money by day | the same, money by month | `cost` **and** a price |
| Scorecard (`scorecard`) | the total with its change, money with its daily line, days / sessions / peak hour / cache, a bar per day, tools, top model, persona | same, with a bar per month | any tokens |

The poster is not numbered; the others carry "01 / 05", counted over the cards the deck really has. The year calendar is twelve month grids; a 53-week strip was unreadable at 1080 wide.

### Days and weeks

A day and a week get the month's cards where they still mean something at that scale, and leave out what needs more days than they hold. Decided per card (`RecapDeck.cards`, and `deck.kind` in each view):

| Card | Day | Week | Why |
|---|---|---|---|
| Poster | the hero, sessions (no "active 1 of 1 day", no daily average), money and payback, the rhythm card alone in its row, models, agents and cache tiles, projects. **No** calendar, streak tile or busiest-day card | the hero, active days, daily average, money with its line, **a week strip** (seven cells in the week's own order, weekday above, date below, days to come dashed) beside the rhythm card, the streak tile, busiest day, projects | A day's busiest day and streak are the day itself |
| Opener | the day of the month big, weekday and `2026·09` by the lime square; the lead tile says "Top tool"; the summary tile counts sessions; the roster shows each tool's tokens, no strip | `14–20` big; each tool's strip is the week's seven days (days to come dashed) | A one-cell strip and "used 1 day" say nothing |
| Calendar | — | — | A day is one cell; a week is one row, its weeks one, its streak at most seven. The poster's week strip and the scorecard's bars draw it |
| Timetable | everything but the weekdays | the weekdays are **the week's own seven days**, in its order, each day's tokens rather than an average of one, "Busiest: Thu" | One day is one weekday |
| Payback | without "most expensive day", the average per active day and money by day | money by day has seven bars labelled by weekday | |
| Scorecard | "That was your day." (one sentence, see below), no active-days cell, no "per active day" note, no bar strip (the hours are in the busiest-hour cell); "Tokens · so far today" while running | "That was your week.", seven pips, seven bars labelled by weekday | |

**The headlines are whole sentences.** "That was your Oct 18." is not how a day is talked about, and in Russian the two lines would have to agree in gender ("Такой была ваша неделя"), so a day's and a week's scorecard headline is one key each; CJK translations carry their own line break. The sign-off is "See you tomorrow" / "See you next week", or "Check back when the day (week) is over" while running.

**The change chip.** A finished day is set against the day before; **a day still running has no chip**: the ledgers count by day, not by the hour of a day, so "the same period yesterday" cannot be cut, and every morning would read as a fall. A running week is set against the same days of the week before ("vs the same days last week"); a finished one against the whole week before, and says "per day" only where the two differ in days (records beginning inside the week before).

**Payback for a day or a week** is prorated by day whether or not it is over: each day it has seen is its own month's share of the price (`RecapDeck.paidMonths`), so an October day is 1/31 and the week of September 28 is 3/30 + 4/31. The footnote says "The plan price is the monthly price prorated by the days of this period." (or the to-date line while running). Leaving the card out was the other choice; a share of a monthly price is still what the reader paid for those days, and dividing one day's work by a whole month's price would say nothing.

**Streaks**: none for a day (`RecapDeck.streak`); a week's is counted inside the week, like a month's.

## Nil means left out

`RecapDeck` (`RecapDeck.swift`) returns the cards in order. **A card whose data is nil is not drawn, and a nil figure is never drawn as zero:**

- no agents, no opener; no hour shape, no timetable; no cost or no price (`monthlyPrice`, typed by the reader, in `Recap.currency`), no payback — and with no cost, no money figure anywhere (poster tiles, scorecard cells);
- an empty recap has no deck;
- the poster's rows appear only when their facts exist and share the height, so a thin recap is a shorter poster, not one with holes; the scorecard likewise drops a row, cell or chart it cannot fill;
- **a day or month still to come in a running period, or before the first record, is not a quiet one** (`RecapInsights.isMonthToCome` / `isMonthUnrecorded`): drawn hollow or dashed with no figure (opener strip, poster week and month cells, year calendar, payback money bars, Months card, scorecard) and never a point on a cost line. A recorded quiet day or month is still a real zero.

**The change chip** (poster, calendar, scorecard) reads "vs same period in August": `Recap.previousTokens` covers the same number of days of the period before. Pulse omits the chip when the comparison is missing or its rounded percentage cannot be represented as an integer.

**Payback** is `cost / (price × months)` (`RecapPayback`), one month for a month, twelve for a year, a share by day for a day or a week ([above](#days-and-weeks)). **A running period is prorated by days**: `months = (1 or 12) × elapsed days ÷ days in the month (or year)` — the 5th of a 31-day month is 5/31; March 1 of a 365-day year is 12 × 60/365 — and the card says "Figures are to date, and the plan price is prorated by the days so far." Below 1 it is shown as is; a positive multiple rounding to 0.0 reads "<0.1".

**Partly unpriced money.** `Recap.unpricedTokens` counts tokens with no published price. Above zero, `cost` is a floor, and the poster footer, payback footnote and scorecard say "Some work had no published price, so the money is a floor." Unpriced work does **not** remove the payback card (once it did above 1%, hiding it with no explanation for any heavy month with one unpublished model); the multiple is then a floor too. `cost` stays nil when nothing was priced.

**Cost lines and money bars** (`RecapDeck.costSeries`, the poster's cost line under the total, `RecapInsights.costliestDay` / `costBars`) are drawn only when every day or month *with work* has a cost: a recorded quiet day is a real zero, an unpriced one is a gap (`nil` breaks the line and draws an outline bar), and days or months before the first record are not points or bars at all — the line starts at `recordsBegin`, and earlier bars are `nil`. Cache savings (the sentence, the "cache saved you" row, the cache tile and bars) appear only from $0.50 (`RecapDeck.minimumSavings`, via `RecapDeck.cacheSavings`).

**Streaks belong to the period.** `currentStreak` and `longestStreak` (`Recap.streaks`) count the recap's own `days`: the longest run inside it, and the run ending on its last day — a past period's final day, or a running period's today (yesterday while today is quiet). Days before the first record are not part of a run or its chain. Only a running period's run is "still going"; a past one says **Longest streak** only.

`hidesProjects` replaces project names with "Project 1", "Project 2"… (`RecapDeck.projectName`). The footer says when figures are to date (`isInProgress`), when the total is a floor (`isPartial`), and that money is an estimate at API prices.

## The scorecard

`RecapScorecardView` (`RecapScorecardView.swift`); chart data `RecapScoreData.swift` (`RecapScoreDataTests`). Top to bottom:

1. Running head with an outlined stamp (`NO. 2026·10`, a year `NO. 2026`) and the page counter; headline.
2. **The total** on a lime bar, the dark change chip, the label (`Tokens · to Oct 5` only while running).
3. **The money** with a mini cost line per day (per month in a year).
4. A **2 × 2**: active days (pips — ink for work, grey for a recorded quiet day, hollow for a day to come or before the first record; a year's twelve months in two rows); sessions (average per day *with work*, rounded, left out where it rounds to nothing); peak hour (24 bars, peak in ink, hours with work lime); cache hit (thin meter).
5. **A bar per day** (per month in a year) against grey full-height slots, busiest in ink and named on the right, days to come or before the first record dashed.
6. **Tools** as one segmented bar (lime, ink, grey; past three, everything after the second is "Other") with share legend.
7. **Top model** with its share, **persona** as a dark chip, footnotes, footer.

A nil cell (no hour shape, no cache) is not drawn; an odd one out takes the whole row. Payback and streak are not repeated here. Pictures shrink before figures, figures before being dropped (`ViewThatFits`), so a long chip, a four-digit session count or a 6,240万 total never collide.

## The four redesigned cards

Opener, calendar, timetable and payback follow the approved mockups (lineup, dial, tiles, rulers). Files: `RecapOpenerView`, `RecapCalendarView`, `RecapTimetableView`, `RecapPaybackView`; shared pieces (tiles, section heads, segment ring, streak chain, brand marks) in `RecapTiles.swift`. Every figure `Recap` does not carry is computed in **`RecapInsights`** (`Usage/RecapInsights.swift`, `RecapInsightsTests`), never in a view:

- **Weekdays and weeks.** `weekdayTokens` (Monday first; **nil for a weekday the period never had** — unknown, not quiet); `workSplit` (weekday vs weekend tokens, days had and used; Saturday and Sunday are the weekend); `weeks` (Monday–Sunday, **clipped to the period and the first record**); `busiestWeek` / `busiestWeekday` (earliest of a tie).
- **The streak.** `longestRun` is the earliest of equal runs; `streakChain` is a nine-day window around it, kept inside the observed days (against the edge if it cannot be centred), run days marked. A run of nine or more shows its first nine; the label names where it ends.
- **Time of day.** `firstHour` ("Earliest start") is the earliest hour from 05:00 with work (the after-midnight tail belongs to the night before; nil when only it has work). `quarters` are the four six-hour shares, `leadingQuarter` the largest. Under one percent is `RecapFormat.percent`'s `<1%`, never zero.
- **Money.** `costPerMillion` is over **priced** tokens only; `costPerActiveDay`; `costliestDay` and `costBars` follow the cost-line rule above. "N× what you spent" appears only when the cache saving exceeds the spend.
- **Who worked when.** `Recap.AgentShare.activeDates` (also `days` in `--recap`) feed `dayMarks` (used / another agent / quiet weekend / quiet weekday; before the first record, `.toCome`, drawn dashed) for a month and `monthMarks` (used / another agent / quiet; before the first record or still to come, `.toCome`) for a year. No dates, no strip.

**Brand marks.** Agents: `SpendAgent.iconResource` through `LobeIconView` (template image tinted ink or lime). Models: `RecapVendorMark.resource(forModel:)`, a table of name fragments (claude, gpt and the o-series, gemini, glm, kimi, deepseek, qwen, mistral, minimax, grok, and a few more). **No mark is guessed**: no match gets a first-letter tile. `RecapVendorMarkTests` checks every named resource ships.

**Never squeeze a scaled label vertically**: a `Text` with a scale floor in a stack a few points short shrinks to the floor. Use `View.recapFit(_:)` (`lineLimit(1)` + `minimumScaleFactor` + `fixedSize(horizontal: false, vertical: true)`) for any label that may shrink.

## Drawing

Flat colour and type only: paper `#F5F5F1`, white cards with a hairline, ink `#1B1B1E`, lime `#C8F03C` (the icon's accent); the whole palette is in [brand-colors.md](brand-colors.md). **Lime is a fill, never text on paper.** No gradient, blur, shadow, material or emoji, and nothing `ImageRenderer` cannot draw. System face with its CJK fallback; labels and digits monospaced. The Pulse mark is `AppIcon/pulse-mark.svg`'s path.

Hero numbers are set tight and trimmed to their digits (`RecapFigureText.trimmed`; ascender and descender fractions measured against the system font). **Use `Text(tight:tracking:)`, never a negative `.tracking`**: SwiftUI tracks after the last glyph too, which clipped the last digit's right edge; `Text(tight:)` tracks all but the last character. `minimumScaleFactor` on a `Text` in an `HStack` with a `Spacer` can collapse to its floor; give the row a fixed frame or drop the factor.

`RecapRenderer.png(of:in:)` renders a card at scale 1.

## One calendar

Recaps are built, offered and named in `Recap.calendar` (Gregorian, weeks from Monday, system time zone), **not** `Calendar.current`: a Buddhist or Japanese system calendar numbers the year 2569 or Reiwa 8, so "2026" would cover another span than it names. `Recap.build`, `RecapPeriods`, `RecapNoticeRule` and `--recap` default to it; `RecapFormat.calendar(locale:)` is it with a locale. A `Recap` carries its calendar, and the year calendar derives its months from `start` by month offsets (`Recap.monthStarts`), not from the year number. Busiest-day highlights (poster, month calendar) mark only `recap.busiestDay`, the earliest of a tie.

**A week recap starts on the reader's own first weekday** (`RecapPeriods.firstWeekday`: `Calendar.current.firstWeekday`, which follows the region or the first day chosen in System Settings), the one thing taken from `Calendar.current`; its days are still counted in `Recap.calendar`. `RecapPeriods.weekStart` counts back in days from the day's own start rather than asking `dateInterval(of: .weekOfYear)`, whose answer also depends on the first-week rule. A week is named by its first day (`.week(year:month:day:)`), not by a week number, so it means the same seven days if the first weekday is later changed. **Days are counted, not hours**: a day ends at the next day's start and a week seven days on (`Recap.Period.bounds`), so the day the clocks change is 23 or 25 hours and a week across it is still seven days; where a zone changes its clocks at midnight (Chile) the day starts at its first instant, 01:00. A date not on the calendar (February 30) names no period. Weekday-against-weekend and Monday-first weekday headings elsewhere are unchanged.

## Language

Copy goes through `String.localized` ([development.md](development.md)), plus four rules:

- **Figures inside a sentence are marked, not split.** The value goes into the key wrapped in `RecapEmphasis.mark`, so each translation places it; `RecapRichText` sets it bold (on a lime bar where asked).
- **Numbers, hours and dates come from the locale** (`RecapFormat`). Token units: 万/亿 (Simplified Chinese), 萬/億 (Traditional), 万/億 (Japanese), 만/억 (Korean), K/M/B otherwise — by `TokenCount.parts`, the rule of `TokenCount.short`, so panel and cards agree. Weekdays start Monday; headings are one character in Chinese, Japanese and Korean. Hours are 24-hour except in English ("11 PM"), since CJK put the half-day before the hour, which a number with a unit cannot say. Money is the API-price estimate in dollars, shown in the currency chosen in Settings → General like every estimate ([refresh-and-data.md](refresh-and-data.md#currency)); the payback ruler converts before choosing its steps, so its labels are round numbers in that currency, and the "for every $1" line is a ratio, not converted. The `--recap` report stays in dollars.
- **Cards say "AI tools"; the pane says "Agent".** Card readers do not use the pane's *Agent* (エージェント, 에이전트, Агент), so cards use 工具 / ツール / 도구 / инструменты ("AI tools", "Tools", "Worked beside you"). Deliberate; do not "fix" it. Likewise an active day (the pane's 有记录的天数, дни с записями) has one recap term per language: 活跃日, 活躍日, 活動日, 활동일, активный день.
- **Longer copy must survive.** Headlines wrap or scale; long labels are one line with a scale floor, or two lines. Check every language after changing copy.

Persona names are written per language (`Recap.Persona.title`), not translated from one another. `allDay` is **Mixed hours** (多时段型): "No set hours" stood beside the hours most of the work fell in and contradicted them.

## Reviewing

```bash
PULSE_RECAP_PREVIEW=/tmp/recap swift test --filter RecapRenderTests
```

Writes every card of the sample day (September 17, 2026), week (September 14–20), month and year in every language to `/tmp/recap/<language>/<deck>-<n>-<card>.png`, a `sheet.png` per language, and `/tmp/recap/edge/` for recaps missing a field (no price, unpriced, bare, in progress, a year in progress, no hours, no cache, a floor, mostly unpriced) plus `edge/one-agent`, `two-agents`, `three-agents`, `six-weeks` (August 2026) and `started-mid-month` (September 2026 with records from the 15th), and `day-in-progress`, `day-bare`, `week-in-progress` (three days in), `week-sunday` (a week from Sunday) and `week-no-hours`. `in-progress`, `floor` and `mostly-unpriced` also render in `edge-zh-Hans`, `edge-ja` and `edge-ko`. Samples are `RecapSamples` (`#if DEBUG`), shared with `RecapRenderer.swift`'s `#Preview` blocks. No pixels are pinned; fit is judged by reading.

Pinned: `RecapInsightsTests` ([above](#the-four-redesigned-cards)); `RecapVendorMarkTests` (mark table); `RecapTests` (past and running streaks, `unpricedTokens`, a Buddhist-calendar build, a month whose records begin mid-month); `RecapDeckTests` (payback with unpriced share and proration, cost line, savings floor, streak wording, which cards a recap gets); `RecapScoreDataTests` (stamp, quiet / future / busiest slots, session average, tool grouping, a month whose records begin mid-month); `RecapFormatTests` (per-locale number split, dates and hours, the ruler); `RecapWindowTests` (price grammar, `RecapPeriods.earliest`, the read-generation race, `takesArrows`); `RecapDayWeekTests` (day and week bounds across clock changes, a skipped midnight, the year's end and a leap day; the first weekday; offered and default days and weeks; switching kind; keys; payback by day; which cards a day and a week get). Details: [testing.md](testing.md).

## The window

`RecapWindowController` (`Settings/RecapWindowController.swift`) owns an AppKit window, like Settings: an `.accessory` app must activate itself or the window opens behind everything. `RecapWindowModel` is its state, `RecapWindowView` its SwiftUI, `RecapExport` its way out.

**Entry points** (neither menu has one; the rail's and menu bar's menus stay to the panel, Settings and Quit):

- the Token spend pane's **Usage recaps** row: one **Open** button, on the month `RecapPeriods.defaultMonth` picks (`TokenSpendPane.recapPeriod`, the window's default rule); the window's own switch reaches day, week and year;
- a clicked "recap is ready" notification, on its month ([notifications.md](notifications.md#the-monthly-recap)).

Days and weeks have no entry point of their own: they are reached from the window's Day / Week segments. **Nor do they notify.** A daily "your recap is ready" would be a notification every morning about something the reader can open at any time, and a weekly one is the same at a lower rate; the monthly notice exists because a month's end is an occasion. `RecapNoticeRule` stays monthly only.

**Layout.** Left: one card at a time, drawn live and scaled to fit (`RecapCardView` at 1080 × 1920, `scaleEffect`), previous / next beside it, dots and "1 / 5" under it. Right: period, price, privacy switch, four buttons. The window follows system light or dark; only the cards are paper.

**Keys are the window's own.** `RecapWindow.sendEvent` takes a bare ← or → while the window is key, **no text field is being edited**, and the first responder does not use arrows itself — Day / Week / Month / Year segments, popup, slider, stepper, text view (`RecapWindow.takesArrows`). No global monitor and no `NSEvent.addLocalMonitorForEvents`. It also ends field editing on a click outside the field (`NSWindow.endFieldEditing(ifOutside:)`, shared with Settings).

### Which period

- **Offered:** every day, week, month and year from the earliest record to now, newest first (`RecapPeriods.offered`: `days` / `weeks` / `months` / `years`). The earliest comes from ledgers the Token spend pane may show (`Origin.supportsTokenSpend`, not providers' own statistics), clamped to 2020-01-01 (`RecapPeriods.floor`) so a bogus timestamp cannot add hundreds of empty months. Until the read finishes only the default is offered. The list is a popup with **‹ ›** beside it (`RecapWindowModel.stepPeriod`, "Earlier" / "Later"), since a year of days is a long menu; ← and → stay the deck's.
- **Opened on** (`RecapPeriods.defaultPeriod`): the month that **just ended during days 1–7** (October 1–7 opens September), **the running month from the 8th**; years likewise with January 1–7; **yesterday until 05:00** (`Recap.nightEndsAtHour`, the rule that gives work after midnight to the evening before) and today after it; **last week on a week's first day**, this week from its second. Moved up to the earliest record if before it; until the read knows that, the rule stands alone, so the Token spend button may say September and later October. A requested period (notification, button) beats the default. The window still opens on the month.
- **Day / Week / Month / Year** is a segmented control. Switching keeps **the period's last day, or today while it runs** (`RecapPeriods.switched(_:to:)`), and opens the period of the new kind holding it: a month becomes its year, a year its last month so far, a day its week, a week its last day so far, a past month the week holding its last day. The window title follows (日报 / 周报 / 月报 / 年报). Titles: "Sun, Oct 18, 2026" for a day, "Oct 12 – 18, 2026" for a week (`DateIntervalFormatter`, so each language joins the two its own way).

### The price and the privacy switch

- **Monthly price** in US dollars (subscriptions are priced in them), converted for the cards like every other amount, typed in the window ("$" before the field, one line saying it only feeds the payback card). `AppSettings.recapMonthlyPrice` (`Double?`): **empty and 0 both mean no price**, so no payback card. **Strict, locale-free parsing** (`RecapPrice.entry`): after trimming whitespace and one leading "$", either digits with an optional "." or "," and one or two decimals (`20`, `12.5`, `12,5` = 12.5), or "," groups of three with optional ".dd" (`1,200`, `1,200.50`). Anything else (`abc`, `free`, a lone `$`, `1e3`, `20 USD`, `-5`, `1,2,3`, `12.345`) or over `RecapPrice.maximum` (10,000) is refused and the field reverts. Taken on Return, on losing focus and before any export.
- **Hide project names** (`AppSettings.recapHidesProjects`, **off**) is `RecapDeck.hidesProjects`. It covers the cards, not [the year in review](#the-year-in-review).
- Both persist app-wide and change the deck live.

### States

| State | Left side | Right side |
|---|---|---|
| Token spend reading **off** (`needsReading`) | Icon, "The recap needs “Read local usage records”", a sentence saying it is made from the records the AI tools keep on this Mac and where to turn reading off again, and **Turn on and continue**, which switches reading on and starts it there (`RecapStatusView.turnOnReading`; it used to send people to the Token spend pane, so the first thing Play showed was an empty page). **Nothing is switched on without that click.** Switched on in Settings while the window is up, it starts too. | Controls visible, export disabled |
| Reading (`loading`) | Progress through the agents (`Reading Claude Code…`, `4/12`, as in the pane), a spinner before that, and "The first read of a long history can take a minute or two." (about forty seconds on a large history; a fresh kept `SpendWarmer` scan skips it) | Export disabled |
| Working out a period (`isBuilding`) | Small spinner. Built off the main actor, cached per period while open. Records are re-read on showing the window or choosing a period when the last read is half an hour old or from another day (`RecapWindowModel.isStale`). | |
| **No records** | "No records for September 2026" and a line saying nothing in this Mac's records falls in the period. | Export disabled |
| Could not read (`failed`) | A message and **Retry**. | |
| Ready | The card. | All four buttons |

**Cancellation.** Each read carries a generation (`RecapWindowModel.loadGeneration`), so a cancelled read finishing late neither clears the newer read's reference nor hands over its result. One read serves every period; changing period only rebuilds a `Recap`, and a rebuild for a period no longer shown is dropped. **Closing the window cancels a read in progress** and drops the ledgers and built recaps (`RecapWindowModel.windowDidClose`); nothing is read while closed. Switching Token spend reading off under an open window drops them too.

### The ledgers

`RecapSource.load` (`Usage/RecapSource.swift`) is the one path, shared with `--recap`: the scan `SpendWarmer` keeps while Token spend is on if younger than `SpendWarmer.paneFreshness`, otherwise `AgentLedgers.scan` with progress, plus the price table. It does not check the setting; callers do.

### Export

Every export re-renders at full size with `RecapRenderer`, never a screenshot of the preview. `ImageRenderer` is main-actor, so rendering stays on main (well under a second per card; **Save all** yields between cards).

| Button | Does |
|---|---|
| **Save image** | The card on screen → `NSSavePanel` (window sheet), `pulse-recap-2026-09-02-opener.png` |
| **Save all** | `NSOpenPanel` for a folder, then every card including the poster as `pulse-recap-<period>-<nn>-<card>.png` in deck order (`<period>` is `Recap.Period.key`: `2026-10-18`, `week-2026-10-12`, `2026-09`, `2026`). **Overwrites** same-named files; nothing else in the folder is touched |
| **Copy image** | PNG (and TIFF, for apps that read only that) on `NSPasteboard.general`; "Copied" |
| **Share image** | One PNG in its own temporary folder `…/Pulse Recap/<UUID>/` (a later share never removes an earlier one the receiving app may still read), handed to `NSSharingServicePicker` anchored to the button. The whole `Pulse Recap` folder is deleted when the window closes (`RecapExport.removeShareFolder`) |

A line under the buttons says "Saved", "Copied" or "Couldn't make the image." for three seconds; cancelling a panel or opening the share sheet says nothing.

### The Dock icon

Shared with Settings through one owner, `DockPresence` (`App/DockPresence.swift`): Pulse shows a Dock icon while **any** of its windows is on screen and `AppSettings.showsDockIconInSettings` allows it (one controller per window let closing Settings remove the icon from an open recap). Label: "Show Dock icon while Settings or a recap is open". See [architecture.md](architecture.md).

## The year in review

`YearRecapWindowController` plays a year: up to thirteen animated 9 : 16 pages with sound, a robot drawn at random, a letter from the developer and a hidden ending. How the pages are designed is [year-recap-prototype.md](year-recap-prototype.md); this section owns how they run in the app.

- **It is offered from 1 December to 30 January** (`YearRecapPage.year`): in December for the year that is ending, in January for the one that has just ended, and not at all in between. Two ways in, both gone outside those dates: **2026 Year in Review**, first in the menu bar's menu and the panel's own, and a lime banner at the top of every settings pane (`YearRecapBanner`). Closing the banner puts it away for that year (`settings.yearRecapBannerClosed`); the menu item stays. It is not in the recap window: there it could only be found by somebody who had already chosen a year.
- **The window opens at once and reads there.** It has a `RecapWindowModel` of its own and shows what the recap window shows while it waits (`RecapStatusView`): reading switched off, the store being read, no records for the year. The page takes over when the year has been worked out, and the records are let go of then.
- **The pages are web pages, played offline.** `Sources/Pulse/YearRecap/` (plain ES modules, no build step) is copied into the resource bundle and shown in a `WKWebView`. `YearRecapFiles` answers the `pulse-recap:` scheme with those files, the vendor marks (`/marks/*.svg`) and the bundled Open Bot Avatar, and nothing else; the content policy allows no other source, the data store is not persistent, and the window follows no navigation. A clicked link goes to the system, `https`, `orpheus` and `music` only (`YearRecapPage.opens`).
- **The figures are `YearStory`** (`Usage/YearStory.swift`), built from the year's recap and the ledgers behind it: facts only, `nil` for what is not known. It is set as `PULSE_YEAR` before the page's first script, as JSON, and is never written to disk. `shared/data.js` derives everything the pages show from it; the sentences are in `shared/words/`. Its `models` are the year's five heaviest, so what concerns all of them is worked out in Swift: each month's leader (`leaders`) and how many there were (`modelCount`). A night that went on past noon is left out of the latest ones.
- **A page that fails does not stop the story.** `paint` in `posters/main.js` clears the canvas's state and reports the error, and the pages after it are drawn as usual.
- **A page without its facts is not shown** (`HAS` in `shared/data.js`): no hours known, no clock page; no late night, no eye; one model, no race; no monthly price, no payback. A figure that is `nil` leaves its place out, a month before the first record says "No records" and not "No usage".
- **Project names are always shown**, whatever the recap window's **Hide project names** says: that switch is for the cards (the user's decision, 2026-12-26). The subscription is the price typed in that window (`RecapDeck.payback`), so the story and the cards cannot disagree about it.
- **It speaks the app's language** (`YearRecapPage.language`), all six: one file for each in `shared/words/` for the pages and in `posters/letter/words/` for the letter, with the same keys, which `YearRecapPageTests` compares. These words are not in `Localizable.strings`, so `check-localization.sh` does not see them. Counts, dates, hours and money are written by functions in the same files, as the app writes them. The author's own letter is the simplified Chinese one.
- **Two things come back from the page** (`yearRecap` message handler): the last page as a 1080 × 1920 PNG, which goes on the clipboard (`YearRecapWindowController.copy`), and the line the reader writes to themselves, kept in `settings.yearRecapLine.<year>` for the next year and never sent.
- **The letter belongs to 2026** and is left out of any other year. Its sixth sheet is the reader's heaviest day since Pulse was published on which the author committed too, by the reader's own clock (`busiest`, and `posters/letter/commits.js` from the public history, in UTC+8); without one the sheet is left out. Refresh that table before a release.
- **Two pages ask before they tell** (`posters/asks.js`): the latest night and the payback, each with two wrong answers beside the right one. A wrong evening never ends after 5:50; for a night that itself went on much later, both are earlier ones.
- Closing the window ends the page and its sound. Reviewing it without sound: [testing.md](testing.md#rendered-for-review).

## Before the first record

`Recap.recordsBegin` is the first day this Mac has any record (`RecapPeriods.earliest`), when it falls inside the period after its first day. `SpendSummary` pads the day series from the period's start, so earlier days are present with zero tokens; **before the first record Pulse saw nothing, which is not a quiet day** (a 2026 recap with records from May once read "active 88 of 282 days"). Therefore:

- `Recap.observedDays` (days from `recordsBegin`) is the denominator for active days, the daily average and the workday/weekend split; `weekdayAverages`, `workSplit`, `weeks`, `longestRun` and `streakChain` leave earlier days out, and the plan price counts from that day (`RecapDeck.paidMonths`); footers say where records begin. The "same period" comparison keeps `elapsedDays`.
- In the cards, earlier days are unrecorded like days or months to come (`RecapInsights.isMonthUnrecorded`, `Mark.toCome`, `RecapSlot.future`): the poster's week and month cells, the year calendar, the opener's day marks and the scorecard's pips and bars draw them dashed or hollow with no figure. `costBars` and `costSeries` have no point for them — the line starts at the first record — while `RecapInsights.dayMarks` never calls them quiet.
- **A recorded quiet day stays a real zero** (grey pip, solid slot, zero point on a cost line, zero money bar), and **a worked day with no published price stays a gap** (dashed money bar, `nil` point breaking the line); neither is confused with the unrecorded days before the first record.

**Pruned history does not move it.** The ledgers keep work from transcripts the tools have since deleted ([token-spend.md](token-spend.md#history-the-tools-have-deleted)), so days, money, hours and `recordsBegin` survive Claude Code's `cleanupPeriodDays` or another agent's cleanup. A record deleted before Pulse first read it is gone, so `recordsBegin` can be later than the tool's first use.

The month calendar draws every day without work the same way, a dashed outline, weekend or not, and its legend says so.

## Windows

The Windows version draws the same cards from the same rules, ported to
`core/crates/pulse-shell/src/recap/`, days and weeks included: `data.rs` (the
figures), `periods.rs` (what is offered and opened), `deck.rs` (which cards, and the shared
sentences), `cards.rs` (what each card draws) and `format.rs`. A change to a
rule or a sentence here needs the same change there.

`service/recap.rs` builds the recap from what Token spend has read — nothing
is read twice — and sends it as a line of its own (`{"recap":…}`) while the
window is open. The window sends `{"do":"recap","id":…}`: `open` (with a
period such as `2026-11`, or empty), `close`, `kind`, `period`, `price`,
`hide`, `turnOn`, `retry`. A week starts on the first day of the week in the
Windows regional format: the tray program reads it from the culture when it
starts and hands it to the core (`firstWeekday`, 0 for Sunday), so a change
there takes effect at the next start. The core keeps the period it opened on
once the records are read.

The window is `windows/PulseSettings/RecapWindow.cs`. It opens from the Open
button on the Token spend page, or from the monthly notification. The cards are
drawn at 1080 × 1920 by `RecapPoster.cs`, `RecapStory.cs`, `RecapCalendar.cs`
and `RecapNumbers.cs`, with the shared parts in `RecapKit.cs`; `Recap.cs` names
the fields of the JSON, and a test in `recap/tests.rs` holds the two together.
The cards are paper in light and in dark.

`RecapPictures.cs` saves one card, saves all of them into a folder, and copies
one to the clipboard, at 1080 × 1920. A picture holds the card and nothing else.
**Share image** (`RecapShare.cs`) writes the card to its own folder under
`%TEMP%\Pulse Recap\` and opens the Windows share sheet on the file and the
picture, through `IDataTransferManagerInterop`, which a desktop window needs.
The folder is deleted when the recap window closes, and the button is not shown
where Windows cannot share. `--shots` saves every card of the sample month and
year as `recap-*.png`, of yesterday as `recap-day-*.png` and of its week as
`recap-week-*.png`, and the window on each as `recap-window-*.png`.

**The year in review plays there too**, from the same files: the build copies
`Sources/Pulse/YearRecap/`, the marks and the robots into `Settings/YearRecap/`,
so a change to a page reaches both. `recap/year_story.rs` is `YearStory` and
`service/year_recap.rs` its window's states, sent as `{"year":…}`; the window
sends `{"do":"yearRecap","id":…}` with `open`, `close`, `dismiss`, `keep`,
`turnOn` or `retry`. `core/parity/year-story.json` holds one made-up year with the Mac's
story of it, and both sides are tested against it
([testing.md](testing.md#recap)).

`YearRecapWindow.cs` plays it in a WebView2 with a profile made for that window
and removed with it. Every request is answered from that folder or refused, and
links go to Windows under the Mac's rules. `YearRecap.cs` gives the page the
message handler it expects of the Mac's web view, so the pages know no
difference. It is offered on the same days, from the tray menu, the rings' menu
and a banner above every settings page. From the menu it opens without the
settings window. The letter is set in Noto Serif where Windows has it, and otherwise in the
plain face of its script. Sample data offers it all year, and `--shots` saves some of its
pages as `year-*.png`.

The notification follows `recap_notice.rs`. Its switch, "When a recap is
ready", is on the Notifications page and is off by default. Pressing the
notification opens that month.

Differences from the Mac:

- "This Mac" reads "this PC".
- Fonts are Segoe UI and Consolas, so line breaks and widths differ slightly.
- Cards have square corners and no shadow in the window.
- A heading that is a little too wide is made smaller, and a card whose lines
  need more height than it has is drawn smaller as a whole, so that nothing is
  cut off.
- The recap window belongs to the settings program: opening it from the
  notification also opens Settings, and closing Settings closes it.
