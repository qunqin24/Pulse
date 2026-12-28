#!/usr/bin/env python3
# Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
"""Assembles the website, site/, into build.noindex/site.

One page per language from site/index.html and site/strings.json, in the README's
six languages. What the app already knows is read from it rather than written
again: the version from the feed (so the download exists by the time the page
offers it), the services from Docs/supported-services.md, checked against
`Provider`, and the marks and the panel's wording from Sources/Pulse/Resources.

    ./Scripts/build-site.py
"""

import hashlib
import html
import json
import re
import shutil
import sys
from pathlib import Path

import site_docs

ROOT = Path(__file__).resolve().parent.parent
SITE = ROOT / "site"
OUTPUT = ROOT / "build.noindex/site"

URL = "https://qunqin24.github.io/Pulse/"
REPO = "https://github.com/qunqin24/Pulse"
MIRROR = "https://update.qunqin.org/download"
# The Windows version is out as pre-releases, which "latest" never shows.
WINDOWS = f"{REPO}/releases?q=prerelease%3Atrue"


def version() -> str:
    found = re.search(r"<sparkle:shortVersionString>([\d.]+)<", (ROOT / "appcast.xml").read_text())
    if not found:
        raise SystemExit("appcast.xml offers no version")
    return found.group(1)


def provider_count() -> int:
    source = (ROOT / "Sources/Pulse/Usage/UsageProvider.swift").read_text()
    body = source.split("enum Provider:", 1)[1].split("\n    var ", 1)[0]
    cases = re.findall(r"^    case (\w+)", body, flags=re.M)
    if "pulseExtension" not in cases:
        raise SystemExit("could not read the provider list from UsageProvider.swift")
    return len(cases) - 1


def services() -> list:
    """(mark, name) for every provider, as the documentation's tables list them."""
    tables = (ROOT / "Docs/supported-services.md").read_text().split("\n## Token spend sources", 1)[0]
    rows = re.findall(r"^\|([^|]*)\| \*\*(.+?)\*\*", tables, flags=re.M)
    found = [(re.search(r"icons/(\w+)\.svg", cell), name) for cell, name in rows]
    if len(found) != provider_count():
        raise SystemExit(f"supported-services.md lists {len(found)} providers, the app has {provider_count()}")
    return [(mark.group(1) if mark else "extension", name) for mark, name in found]


def client_count() -> str:
    found = re.search(r"what (\d+) local clients have used", (ROOT / "README.md").read_text())
    if not found:
        raise SystemExit("README.md no longer says how many local clients Token spend reads")
    return found.group(1)


# What the page says about the robots of the year in review: these three, and their odds. The rarest one, what a robot can
# turn into and the group photo are for the reader to find.
EGGS = ("pixel", "glow", "gold")


def egg_odds() -> dict:
    """The base odds of each egg the page names, as the app draws them, in percent."""
    source = (ROOT / "Sources/Pulse/YearRecap/posters/bot.js").read_text()
    table = re.search(r"^export const EGGS = \{(.+)\};$", source, flags=re.M)
    odds = dict(re.findall(r"(\w+): \{ odds: ([\d.]+)", table.group(1))) if table else {}
    if not odds.keys() >= set(EGGS):
        raise SystemExit("could not read the eggs' odds from posters/bot.js")
    return {egg: f"{float(odds[egg]) * 100:g}%" for egg in EGGS}


def status_count() -> str:
    found = re.search(r"\*\*Service status\*\* — (\d+) providers", (ROOT / "README.md").read_text())
    if not found:
        raise SystemExit("README.md no longer says how many status pages Service status reads")
    return found.group(1)


def app_strings(lang: str) -> dict:
    text = (ROOT / f"Sources/Pulse/Resources/{lang}.lproj/Localizable.strings").read_text()
    return {key: value.replace('\\"', '"') for key, value in
            re.findall(r'^"((?:[^"\\]|\\.)*)" = "((?:[^"\\]|\\.)*)";', text, flags=re.M)}


def symbol(name: str) -> str:
    svg = (ROOT / f"Sources/Pulse/Resources/{name}.svg").read_text()
    opening = re.search(r"<svg\b([^>]*)>", svg)
    attributes = dict(re.findall(r'([\w:-]+)="([^"]*)"', opening.group(1)))
    # Its size is the page's to decide; the rest is how it is drawn.
    kept = "".join(f' {key}="{value}"' for key, value in attributes.items() if key not in ("width", "height", "style", "xmlns"))
    body = re.sub(r"<title>.*?</title>", "", svg[opening.end():svg.rindex("</svg>")], flags=re.S)
    # DimAgent's is drawn in white, for the panel's black; the list is on paper.
    body = body.replace('fill="#FFFFFF"', 'fill="currentColor"')
    return f'<symbol id="{name}"{kept}>{body}</symbol>'


def robot_figures() -> list:
    """(id, name key) for each robot figure, in the order the app offers them."""
    source = (ROOT / "Sources/Pulse/Panel/Robot/RobotMood.swift").read_text().split("enum RobotFigures {", 1)[1]
    order = re.findall(r'"([\w-]+)"', source.split("static let automatic = [", 1)[1].split("]", 1)[0])
    titles = dict(re.findall(r'case "([\w-]+)": \.localized\("([^"]+)"\)', source))
    return [(figure, titles[figure]) for figure in order]


def robot_script() -> str:
    """The bundled robot renderer, with the licence its header points to."""
    notices = (ROOT / "THIRD_PARTY_NOTICES.md").read_text().split("\n## Open Bot Avatar\n", 1)[1]
    licence = notices.split("```text\n", 1)[1].split("```", 1)[0]
    return f"/*\n{licence}*/\n" + (ROOT / "Sources/Pulse/Resources/open-bot-avatar.js").read_text()


# The menu's own icons, which the app takes from a package.
MENU_ICONS = "".join(
    f'<symbol id="{name}" viewBox="0 0 24 24"><path fill="none" stroke="currentColor" stroke-width="2" '
    f'stroke-linecap="round" stroke-linejoin="round" d="{path}"/></symbol>'
    for name, path in {
        "overview": "M6 4h12a3 3 0 0 1 3 3v10a3 3 0 0 1-3 3H6a3 3 0 0 1-3-3V7a3 3 0 0 1 3-3zM12 4v16M3 12h18",
        "refresh": "M20 12a8 8 0 1 1-2.6-5.9L20 8.5M20 3.5v5h-5",
        "compass": "M12 3a9 9 0 1 1 0 18 9 9 0 0 1 0-18zM15.8 8.2l-2.1 5.5-5.5 2.1 2.1-5.5z",
    }.items()
)


# Where each language's flag stands on the map: longitude, latitude, the pole's
# height in the flag's type size, whether the flag flies to the left of it, and how many degrees around it
# are lit. A place where the language
# is spoken, not a list of countries; East Asia's are spread so none covers another;
# a later one stands in front.
FLAGS = [
    ("en", -98, 39, 4.1, False, 13), ("en", -1, 52, 4.1, True, 5), ("en", 134, -25, 4.1, False, 13),
    ("ru", 60, 58, 4.6, False, 15), ("zh-Hans", 104, 33, 4.5, True, 12),
    ("ko", 127.5, 37, 8, False, 5), ("ja", 138.5, 36, 4.6, False, 8), ("zh-Hant", 121, 24, 3.2, False, 5),
]


def world() -> dict:
    return json.loads((SITE / "world.json").read_text())


def flags(lang: str, languages: dict, root: str) -> str:
    """The first flag of a language is its link; the others repeat it for the eye."""
    area, seen, items = world(), set(), []
    for code, east, north, pole, left, _ in FLAGS:
        x = 100 * (east - area["west"]) / (area["east"] - area["west"])
        y = 100 * (area["north"] - north) / (area["north"] - area["south"] + area["step"])
        again = ' class="again" aria-hidden="true"' if code in seen else ""
        items.append(
            f'<li{again} data-side="{"left" if left else "right"}" style="--x:{x:.2f}%;--y:{y:.2f}%;--pole:{pole}em">'
            f'<a href="{root}{languages[code]["path"]}#world" hreflang="{code}" lang="{code}"'
            f'{" aria-current=page" if code == lang else ""}{" tabindex=-1" if again else ""}>'
            f'<b>{languages[code]["language_name"]}</b><span></span></a></li>'
        )
        seen.add(code)
    if seen != languages.keys():
        raise SystemExit(f"FLAGS has no flag for {sorted(languages.keys() - seen)}")
    return "".join(items)


def fill(text: str, values: dict) -> str:
    """Fills {{name}}. Twice, because a sentence can carry a value of its own."""
    for _ in range(2):
        text = re.sub(r"\{\{(\w+)\}\}", lambda match: values[match.group(1)], text)
    return text


def main() -> int:
    offered = version()
    asset = f"v{offered}/Pulse-{offered}.dmg"
    template = (SITE / "index.html").read_text()
    languages = json.loads((SITE / "strings.json").read_text())
    accounts = json.loads((SITE / "accounts.json").read_text())
    spend = json.loads((SITE / "spend.json").read_text())
    listed = services()
    marks = sorted({mark for mark, _ in listed} | {each["icon"] for each in [*accounts, *spend["agents"], *spend["models"]]})

    shutil.rmtree(OUTPUT, ignore_errors=True)
    OUTPUT.mkdir(parents=True)
    shutil.copy(SITE / "icon.png", OUTPUT)
    # GitHub Pages lets a browser keep a file for ten minutes: without a new address,
    # a page just published would run with the script it replaced.
    parts = {name: (SITE / name).read_text() for name in ("style.css", "docs.css", "chrome.js", "panel.js", "page.js", "docs.js")}
    parts |= {name: (ROOT / "Sources/Pulse/YearRecap/robots" / name).read_text() for name in ("robots.js", "fluffy.js")}
    stamp = hashlib.sha256("".join(parts.values()).encode()).hexdigest()[:10]
    for name, text in parts.items():
        (OUTPUT / name).write_text(re.sub(r'((?:from|import) "\./\w+\.js)"', rf'\1?{stamp}"', text))
    shutil.copytree(SITE / "recap", OUTPUT / "recap", ignore=shutil.ignore_patterns(".*"))
    shutil.copytree(SITE / "review", OUTPUT / "review", ignore=shutil.ignore_patterns(".*"))
    shutil.copytree(SITE / "utilities", OUTPUT / "utilities", ignore=shutil.ignore_patterns(".*"))
    # The app's own poster for the Windows version.
    (OUTPUT / "windows").mkdir()
    for lang in languages:
        shutil.copy(ROOT / f"Sources/Pulse/Resources/windows-poster-{lang}.webp", OUTPUT / f"windows/{lang}.webp")
    odds = egg_odds()

    (OUTPUT / "open-bot-avatar.js").write_text(robot_script())
    shutil.copy(ROOT / "Sources/Pulse/Resources/open-bot-avatars.json", OUTPUT)

    translated = {folder.stem for folder in (ROOT / "Sources/Pulse/Resources").glob("*.lproj")}
    if translated != languages.keys():
        raise SystemExit(f"strings.json and the app differ in {sorted(translated ^ languages.keys())}")
    english = languages["en"].keys()
    documentation = json.loads((SITE / "docs.json").read_text())
    for lang, strings in languages.items():
        if strings.keys() != english:
            raise SystemExit(f"strings.json: {lang} differs from en in {sorted(strings.keys() ^ english)}")
        if len(strings["spend_sessions"]) != len(spend["sessions"]):
            raise SystemExit(f"strings.json: {lang} does not name every session in spend.json")
        app = app_strings(lang)
        root = "../" if strings["path"] else "./"
        before, after = app["%@ left"].split("%@")
        cards = sorted((SITE / "recap" / lang).glob("*.webp"))
        page = fill(template, {
            **strings,
            "docs": documentation[lang]["docs"],
            "lang": lang,
            "root": root,
            "stamp": stamp,
            "url": URL,
            "repo": REPO,
            "version": offered,
            "count": str(len(listed)),
            "clients": client_count(),
            "windows_url": WINDOWS,
            "download": f"{REPO}/releases/download/{asset}",
            "mirror": f"{MIRROR}/{asset}",
            "left_before": before[:1].upper() + before[1:],
            "left_after": after,
            "app_weekly": app["Weekly limit"],
            "app_five": app["5-hour limit"],
            "app_used": app["%@ used."].replace("%@", "89%"),
            "app_reset": app["This limit has reset."],
            "app_spent": app["This limit is spent."],
            "app_position": app["Position"],
            "app_left": app["Left"],
            "app_right": app["Right"],
            "app_top": app["Top"],
            "app_bottom": app["Bottom"],
            "app_black": app["Black"],
            "app_light": app["Light"],
            "app_glass": app["Liquid Glass"],
            "app_appearance": app["Appearance"],
            "app_system": app["System"],
            "app_search": app["Search"],
            "app_recaps": app["Usage recaps"],
            "app_contents": app["Card contents"],
            "app_forecast": app["Forecast"],
            "app_value": app["Estimated value"],
            "app_mac": app["On this Mac"],
            "app_credits": app["Limit reset credits"],
            "app_prompt_cache": app["Prompt cache"],
            "app_share": app["Share of this week's usage"],
            "app_clock": app["Time until reset"],
            "app_second": app["Second limit inside the ring"],
            "app_remaining": app["Show what's left"],
            "app_figure": app["Robot figure"],
            "app_material": app["Material"],
            "app_flat": app["Flat"],
            "app_fluffy": app["Fluffy"],
            "app_menu_style": app["Menu bar style"],
            "app_menu_figure": app["Figure"],
            "app_menu_ring": app["Ring"],
            "app_menu_split": app["Split"],
            "app_accounts": app["Accounts"],
            "app_refresh": app["Refresh"],
            "app_show_panel": app["Show floating panel"],
            "app_settings": app["Settings…"],
            "app_quit": app["Quit Pulse"],
            "app_span": app["Span"],
            "app_spend": app["Token spend"],
            "app_by_agent": app["By agent"],
            "app_by_model": app["By model"],
            "app_by_project": app["By project"],
            "app_by_session": app["By session"],
            "app_last_7": app["Last %@ days"].replace("%@", "7"),
            "app_last_30": app["Last %@ days"].replace("%@", "30"),
            "app_last_90": app["Last %@ days"].replace("%@", "90"),
            "app_activity": app["Token activity"],
            "app_daily": app["Daily"],
            "app_weekly_view": app["Weekly"],
            "app_cumulative": app["Cumulative"],
            "app_less": app["Less"],
            "app_more": app["More"],
            "app_by_kind": app["By kind"],
            "app_by_hour": app["By hour"],
            "app_pattern": app["Pattern"],
            "app_starter": app["Start windows automatically"],
            "app_developers": app["Developer integrations"],
            "app_extensions": app["Extensions"],
            "app_status": app["Service status"],
            "app_curve": app["Usage curve"],
            "app_diagnostics": app["Connection diagnostics"],
            "app_currency": app["Currency"],
            "app_display": app["Follow the active display"],
            "app_shortcuts": app["Shortcuts"],
            "app_screenshots": app["Hide from screenshots"],
            "app_full_screen": app["Hide in full screen"],
            "app_check_every": app["Check every"],
            "app_proxy": app["Proxy"],
            "app_login": app["Open at login"],
            "mirror_host": MIRROR.split("/")[2],
            "robot_count": str(len(robot_figures())),
            "status_count": status_count(),
            "figures": "".join(
                f'<button type="button" data-figure="{figure}" aria-pressed="false" aria-label="{html.escape(app[title])}" title="{html.escape(app[title])}"><canvas></canvas></button>'
                for figure, title in robot_figures()
            ),
            "alternates": "\n".join(
                f'<link rel="alternate" hreflang="{code}" href="{URL}{other["path"]}">'
                for code, other in [*languages.items(), ("x-default", languages["en"])]
            ),
            "languages": "".join(
                f'<li><a href="{root}{other["path"]}" hreflang="{code}" lang="{code}"'
                f'{" aria-current=page" if code == lang else ""}>{other["language_name"]}</a></li>'
                for code, other in languages.items()
            ),
            "flags": flags(lang, languages, root),
            "sprite": "".join(symbol(mark) for mark in marks) + MENU_ICONS,
            "services": "".join(
                f'<li><button type="button" aria-pressed="false" data-name="{html.escape(name)}" data-icon="{mark}">'
                f'<svg aria-hidden="true"><use href="#{mark}"/></svg>{html.escape(name)}</button></li>'
                for mark, name in listed
            ),
            "recaps": "".join(
                f'<img src="{root}recap/{lang}/{card.name}" width="720" height="1280" alt="" loading="lazy">' for card in cards
            ),
            "review_eggs_list": "".join(
                f"<button type=\"button\" data-set='{{\"egg\":\"{egg}\"}}' aria-pressed=\"{str(egg == EGGS[-1]).lower()}\">"
                f'<b>{odds[egg]}</b><span>{strings[f"review_{egg}"]}</span></button>' for egg in EGGS
            ),
            "review_prints": "".join(
                f'<img src="{root}review/{lang}/{name}.webp" width="720" height="1280" alt="" loading="lazy"'
                f'{f" data-egg={name}" if name in EGGS else ""}{" class=up" if name == EGGS[-1] else ""}>'
                for name in ("total", "night", *EGGS)
            ),
            "page": json.dumps({
                "lang": lang,
                "example": strings["example_limit"],
                "text": {"usage": app["%@ Usage"], "left": app["%@ left"], "resets": app["Resets %@"],
                         "used": app["%@ Used"], "updated": app["Updated just now"], "runsOut": app["Runs out in %@"],
                         "hours": app["about %@ hours"], "lasts": app["Expected to last the window"],
                         "value": app["Estimated value %@ · %@ used"], "mac": app["On this Mac"], "today": app["Today"],
                         "week": app["7 days"], "month": app["31 days"], "model": app["Top model"],
                         "cache": app["Cache hit rate"], "promptCache": app["Prompt cache (%@)"], "timeLeft": app["%@ left"],
                         "share": app["Share of this week's usage"], "credits": app["Limit reset credits"],
                         "available": app["%@ available"], "expiry": app["Next expiry"], "balance": app["Balance"],
                         "sinceTopUp": app["since top-up"], "tokens": app["%@ tokens"], "overview": app["Overview"],
                         "allAgents": app["All agents"], "activeDays": app["Active days"], "of": app["%@ of %@"],
                         "busiest": app["Busiest"], "agents": app["Agents"], "sessions": app["%@ sessions · last used %@"],
                         "year": app["%@ tokens in the last 12 months"], "input": app["Input"], "cached": app["Cached"],
                         "output": app["Output"], "streak": app["Current streak"], "longest": app["Longest streak"],
                         "days": app["%@ days"], "peak": app["Peak hour"], "most": app["Most tokens"],
                         "short": app["Short: week"], "leftFirst": app["%@ Left"], "usagePage": app["Open %@ usage page"]},
                "spend": {**spend, "sessions": [{**session, "title": title} for session, title in zip(spend["sessions"], strings["spend_sessions"])]},
                "world": {**world(), "lit": [[east, north, reach] for _, east, north, _, _, reach in FLAGS]},
                "accounts": [{**account, "limits": [
                    {**limit, "title": " · ".join(filter(None, (app[limit["title"]], limit.get("scope"))))}
                    for limit in account["limits"]
                ]} for account in accounts],
            }, ensure_ascii=False).replace("<", "\\u003c"),
        })
        target = OUTPUT / strings["path"] / "index.html"
        target.parent.mkdir(exist_ok=True)
        target.write_text(page)
    pages = site_docs.write(
        OUTPUT, languages, {name: mark for mark, name in listed}, app_strings, fill, url=URL,
        shared={"repo": REPO, "stamp": stamp, "count": str(len(listed)),
                "marks_sprite": "".join(symbol(mark) for mark in sorted({mark for mark, _ in listed}))})
    print(f"Wrote {OUTPUT.relative_to(ROOT)}: Pulse {offered}, {len(listed)} services, {len(languages)} languages, {pages} pages of documentation")
    return 0


if __name__ == "__main__":
    sys.exit(main())
