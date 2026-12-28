#!/usr/bin/env python3
"""Makes the film for Windows users as one HTML file per language, in build.noindex/windows-film/. See README.md."""
import base64, importlib.util, json, subprocess, sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent
OUTPUT = ROOT / "build.noindex/windows-film"

sys.dont_write_bytecode = True
sys.path.insert(0, str(ROOT / "Scripts"))
spec = importlib.util.spec_from_file_location("build_site", ROOT / "Scripts/build-site.py")
site = importlib.util.module_from_spec(spec)
spec.loader.exec_module(site)


def between(path: str, start: str, end: str) -> str:
    text = (ROOT / path).read_text()
    if start not in text or end not in text:
        raise SystemExit(f"{path} no longer has {start!r} … {end!r}")
    return start + text.split(start, 1)[1].split(end, 1)[0]


def main() -> None:
    OUTPUT.mkdir(parents=True, exist_ok=True)
    sound = OUTPUT / "sound.m4a"
    if not sound.exists():
        raise SystemExit(f"{sound.relative_to(ROOT)} is missing. Run sound.py first.")
    listed = site.services()
    accounts = json.loads((ROOT / "site/accounts.json").read_text())
    spend = json.loads((ROOT / "site/spend.json").read_text())
    marks = sorted({mark for mark, _ in listed} | {each["icon"] for each in accounts} | {each["icon"] for each in spend["models"]})
    icon = OUTPUT / "icon.png"
    subprocess.run(["sips", "-Z", "512", str(ROOT / "AppIcon/pulse-icon-1024.png"), "--out", str(icon)], check=True, capture_output=True)

    # Taken from the website and the app, so the film shows their panel and robots.
    shared = {
        "PANEL": between("site/panel.js", "const RAIL = 64", "const still =") + between("site/panel.js", "const clamp =", "// MARK: Springs"),
        "ROBOTS": between("Sources/Pulse/YearRecap/robots/robots.js", "const MOODS =", "let coats;")
                  + between("Sources/Pulse/YearRecap/robots/robots.js", "const outlines =", "const robots ="),
    }
    script = (HERE / "film.js").read_text()
    for name, code in shared.items():
        script = script.replace(f"/*{{{{{name}}}}}*/", code)
    words = json.loads((HERE / "words.json").read_text())
    # The app's posters are the film's wide cover with words of their own; nothing else of the film is seen in them.
    posters = json.loads((HERE / "posters.json").read_text())
    pages = [(lang, sentences, f"pulse-windows-{'zh' if lang == 'zh-Hans' else lang}") for lang, sentences in words.items()]
    pages += [(lang, {**words["zh-Hans"], **sentences}, f"poster-{lang}") for lang, sentences in posters.items()]
    for lang, sentences, name in pages:
        app = site.app_strings(lang)
        data = {
            "words": sentences, "accounts": accounts, "services": listed, "clients": site.client_count(),
            "app": {key: app[key] for key in ("5-hour limit", "Weekly limit", "Monthly limit", "%@ left", "%@ used.", "Resets %@", "This limit has reset.",
                                              "%@ Usage", "Updated %@", "Estimated value %@ · %@ used", "Expected to last the window", "On this Mac", "Today", "7 days", "31 days", "Top model", "Cache hit rate")},
            "spend": {key: spend[key] for key in ("agents", "models", "projects", "sessions")},
            "sessions": json.loads((ROOT / "site/strings.json").read_text())[lang]["spend_sessions"],
            "review": ["data:image/webp;base64," + base64.b64encode((ROOT / f"site/review/{lang}/{name}.webp").read_bytes()).decode() for name in ("total", "night", "gold", "pixel")],
            "figures": json.loads((ROOT / "Sources/Pulse/Resources/open-bot-avatars.json").read_text()),
        }
        page = (HERE / "film.html").read_text()
        for slot, text in {
            "lang": lang, "title": sentences["title"], "play": sentences["play"], "sprite": "".join(map(site.symbol, marks)),
            "icon": "data:image/png;base64," + base64.b64encode(icon.read_bytes()).decode(),
            "sound": "data:audio/mp4;base64," + base64.b64encode(sound.read_bytes()).decode(),
            "style": (HERE / "film.css").read_text(), "data": json.dumps(data, ensure_ascii=False).replace("</", "<\\/"),
            "robot": site.robot_script(), "script": script,
        }.items():
            page = page.replace(f"{{{{{slot}}}}}", text)
        file = OUTPUT / f"{name}.html"
        file.write_text(page)
        print(file.relative_to(ROOT), f"{file.stat().st_size // 1024} KB")


main()
