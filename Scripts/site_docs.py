# Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
"""The website's documentation: Docs/guide and Docs/setup, turned into pages.

The Markdown the guides use, and no more: a construct this does not know stops
the build instead of being published as it stands. Docs/website.md.
"""

import html
import json
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
GUIDE = ROOT / "Docs/guide"
SETUP = ROOT / "Docs/setup"
IMAGES = ROOT / "Docs/images"

# In the order they are read.
GUIDES = ["index", "accounts", "panel", "menu-bar", "notifications", "token-spend", "recap", "window-starter",
          "troubleshooting", "privacy", "extensions", "integrations", "command-line"]


class Page:
    """One Markdown file as HTML: its title, its summary, its sections."""

    def __init__(self, source: Path, link):
        self.source, self.link = source, link
        self.anchors, self.sections = {}, []
        # A note to whoever keeps the page, not to its reader.
        text = re.sub(r"[ \t]*<!--.*?-->", "", source.read_text(), flags=re.S)
        self.lines = text.split("\n")
        if not self.lines[0].startswith("# "):
            self.stop(0, "does not begin with a # title")
        self.title = plain(self.lines[0][2:])
        self.body = self.blocks(self.lines[1:])
        first = next((line for line in self.lines[1:] if line.strip()), "")
        self.summary = plain(first)

    def stop(self, line, why):
        raise SystemExit(f"{self.source.relative_to(ROOT)}: {why}: {line!r}")

    def anchor(self, heading: str) -> str:
        """GitHub's, so a link works there as well."""
        name = re.sub(r"[^\w\- ]", "", plain(heading).lower()).strip().replace(" ", "-")
        again = self.anchors.get(name, 0)
        self.anchors[name] = again + 1
        return f"{name}-{again}" if again else name

    def inline(self, text: str) -> str:
        kept = []

        def keep(made: str) -> str:
            kept.append(made)
            return f"\0{len(kept) - 1}\0"

        text = re.sub(r"(`+)(.+?)\1", lambda m: keep(f"<code>{html.escape(m[2].strip(), quote=False)}</code>"), text)
        text = re.sub(r"\\([\\`*_{}\[\]()#+\-.!|<>~])", lambda m: keep(html.escape(m[1])), text)
        text = re.sub(r"<(https://[^>\s]+)>", lambda m: keep(f'<a href="{html.escape(m[1])}">{html.escape(m[1])}</a>'), text)
        text = html.escape(text, quote=False)
        text = re.sub(r"\[([^\]]+)\]\(([^)\s]+)\)", lambda m: keep(f'<a href="{html.escape(self.link(self, m[2]))}">') + m[1] + keep("</a>"), text)
        text = re.sub(r"\*\*(.+?)\*\*", r"<strong>\1</strong>", text)
        text = re.sub(r"(?<![\w*])\*([^\s*][^*]*)\*(?![\w*])", r"<em>\1</em>", text)
        if re.search(r"\*\*|\]\(", text):
            self.stop(text, "Markdown the site does not know")
        while "\0" in text:
            text = re.sub(r"\0(\d+)\0", lambda m: kept[int(m[1])], text)
        return text

    def cells(self, row: str) -> list:
        inner = row.strip().strip("|") if row.strip().endswith("|") else row.strip().lstrip("|")
        return [cell.strip().replace("\\|", "|") for cell in re.split(r"(?<!\\)\|", inner)]

    def blocks(self, lines: list) -> str:
        out, at = [], 0
        while at < len(lines):
            line = lines[at]
            if not line.strip():
                at += 1
            elif line.startswith("```"):
                end = next((i for i in range(at + 1, len(lines)) if lines[i].startswith("```")), None)
                if end is None:
                    self.stop(line, "a code block has no end")
                out.append(f"<pre><code>{html.escape(chr(10).join(lines[at + 1:end]), quote=False)}</code></pre>")
                at = end + 1
            elif heading := re.match(r"(#{2,4}) (.+)", line):
                depth, words = len(heading[1]), heading[2].strip()
                name = self.anchor(words)
                if depth == 2:
                    self.sections.append((name, plain(words)))
                out.append(f'<h{depth} id="{name}">{self.inline(words)}</h{depth}>')
                at += 1
            elif line.startswith("|"):
                end = at
                while end < len(lines) and lines[end].startswith("|"):
                    end += 1
                rows = [self.cells(row) for row in lines[at:end]]
                if len(rows) < 3 or not all(re.fullmatch(r":?-+:?", cell) for cell in rows[1]):
                    self.stop(line, "a table without a header")
                if any(len(row) != len(rows[0]) for row in rows):
                    self.stop(line, "a table whose rows differ in length")
                head = "".join(f"<th>{self.inline(cell)}</th>" for cell in rows[0])
                body = "".join("<tr>" + "".join(f"<td>{self.inline(cell)}</td>" for cell in row) + "</tr>" for row in rows[2:])
                out.append(f'<div class="table"><table><thead><tr>{head}</tr></thead><tbody>{body}</tbody></table></div>')
                at = end
            elif line.startswith(">"):
                end = at
                while end < len(lines) and lines[end].startswith(">"):
                    end += 1
                out.append(f"<blockquote>{self.blocks([re.sub(r'^> ?', '', each) for each in lines[at:end]])}</blockquote>")
                at = end
            elif picture := re.fullmatch(r"!\[([^\]]*)\]\(([^)\s]+)\)", line.strip()):
                out.append(f'<img src="{html.escape(self.link(self, picture[2]))}" alt="{html.escape(picture[1])}" loading="lazy">')
                at += 1
            elif re.match(r"(-|\d+\.) ", line):
                at, made = self.items(lines, at)
                out.append(made)
            elif line.startswith((" ", "\t", "<", "#", "* ", "---", "===")):
                self.stop(line, "Markdown the site does not know")
            else:
                end = at
                while end < len(lines) and lines[end].strip() and not re.match(r"```|#|\||>|!\[|- |\d+\. ", lines[end] if end > at else ""):
                    end += 1
                out.append(f"<p>{self.inline(' '.join(each.strip() for each in lines[at:end]))}</p>")
                at = end
        return "\n".join(out)

    def items(self, lines: list, at: int):
        ordered = lines[at][0].isdigit()
        opening = re.compile(r"(\d+\.) +" if ordered else r"(-) +")
        first = int(re.match(r"\d+", lines[at])[0]) if ordered else 1
        made, loose = [], False
        while at < len(lines) and (mark := opening.match(lines[at])):
            inside, at = [lines[at][mark.end():]], at + 1
            while at < len(lines):
                if lines[at].startswith("  ") or lines[at].startswith("\t"):
                    inside.append(lines[at])
                elif not lines[at].strip() and at + 1 < len(lines) and lines[at + 1].startswith("  "):
                    inside.append("")
                elif lines[at].strip() and not re.match(r"```|#|\||>|!\[|- |\d+\. ", lines[at]) and inside[-1].strip():
                    inside.append("  " + lines[at])
                else:
                    break
                at += 1
            rest = [len(each) - len(each.lstrip()) for each in inside[1:] if each.strip()]
            indent = min(rest, default=0)
            body = self.blocks([inside[0], *(each[indent:] for each in inside[1:])])
            # One paragraph is the item's own words.
            made.append(re.sub(r"^<p>(.*?)</p>", r"\1", body, count=1, flags=re.S) if body.count("<p>") == 1 else body)
            ahead = at
            while ahead < len(lines) and not lines[ahead].strip():
                ahead += 1
            if ahead > at and ahead < len(lines) and opening.match(lines[ahead]):
                at = ahead
        tag = "ol" if ordered else "ul"
        start = f' start="{first}"' if first != 1 else ""
        return at, f"<{tag}{start}>" + "".join(f"<li>{each}</li>" for each in made) + f"</{tag}>"


def plain(text: str) -> str:
    text = re.sub(r"\[([^\]]+)\]\([^)]*\)", r"\1", text)
    return re.sub(r"\*\*|`", "", text).strip()


def setup_pages() -> list:
    """(slug, name) for every service page, in the order the folder's own list has them."""
    listed = re.findall(r"^- \[(.+?)\]\(([\w-]+)\.md\)", (SETUP / "README.md").read_text(), flags=re.M)
    slugs = [slug for _, slug in listed]
    there = {page.stem for page in SETUP.glob("*.md")} - {"README"}
    if set(slugs) != there or len(slugs) != len(there):
        raise SystemExit(f"Docs/setup/README.md and its folder differ in {sorted(set(slugs) ^ there)}")
    return [(slug, name) for name, slug in listed]


def sources(lang: str) -> dict:
    """address → (file, its language), for every page of one language's documentation.

    A service page nobody has translated is shown in English, and says so."""
    found = {("" if slug == "index" else f"{slug}/"): (GUIDE / lang / f"{slug}.md", lang) for slug in GUIDES}
    for slug, _ in setup_pages():
        own = SETUP / lang / f"{slug}.md"
        found[f"setup/{slug}/"] = (own, lang) if lang != "en" and own.exists() else (SETUP / f"{slug}.md", "en")
    return found


def write(output: Path, languages: dict, marks: dict, app, fill, shared: dict, url: str) -> int:
    """Writes <language>/docs/ for each language. `marks` is service name → the mark it is drawn with."""
    template = (ROOT / "site/docs.html").read_text()
    words = json.loads((ROOT / "site/docs.json").read_text())
    if words.keys() != languages.keys() or any(each.keys() != words["en"].keys() for each in words.values()):
        raise SystemExit("site/docs.json: the languages do not have the same words")
    for lang in languages:
        extra = {page.stem for page in (GUIDE / lang).glob("*.md")} ^ set(GUIDES)
        if extra:
            raise SystemExit(f"Docs/guide/{lang} and GUIDES differ in {sorted(extra)}")
    used, count, services = set(), 0, setup_pages()

    def drawn(name: str) -> str:
        """Three pages are named a little differently from their row in supported-services.md."""
        near = [mark for own, mark in marks.items() if own == name] or [mark for own, mark in marks.items() if own.startswith(name) or name.startswith(own)]
        if not near:
            raise SystemExit(f"{name} has a page in Docs/setup and no row in Docs/supported-services.md")
        return near[0]

    for lang, own in languages.items():
        files, checks = sources(lang), []

        def link(page: Page, target: str, address: str) -> str:
            """A link as it stands in the repository, as one between these pages."""
            if target.startswith("https://"):
                return target
            if re.match(r"\w+:", target):
                raise SystemExit(f"{page.source.relative_to(ROOT)}: links to {target}")
            path, _, anchor = target.partition("#")
            back = "../" * address.count("/")
            if not path:
                checks.append((page, address, anchor))
                return f"#{anchor}"
            file = (page.source.parent / path).resolve()
            if file.is_relative_to(IMAGES) and file.exists():
                used.add(file)
                return f"{back}{'../' if own['path'] else ''}../docs-images/{file.name}"
            slug = file.stem
            if file.is_relative_to(SETUP):
                to = "setup/" if slug == "README" else f"setup/{slug}/"
            elif file.is_relative_to(GUIDE):
                to = "" if slug == "index" else f"{slug}/"
            elif file.exists() and file.is_relative_to(ROOT):
                # A document for developers, which is only in the repository.
                return f"{shared['repo']}/blob/main/{file.relative_to(ROOT)}" + (f"#{anchor}" if anchor else "")
            else:
                to = None
            if not file.exists() or (to not in files and to != "setup/"):
                raise SystemExit(f"{page.source.relative_to(ROOT)}: links to {target}, which is not on the site")
            if anchor:
                checks.append((page, to, anchor))
            return (back + to or "./") + (f"#{anchor}" if anchor else "")

        pages = {address: (Page(file, lambda page, target, address=address: link(page, target, address)), spoken)
                 for address, (file, spoken) in files.items()}
        for page, address, anchor in checks:
            if anchor not in pages[address][0].anchors:
                raise SystemExit(f"{page.source.relative_to(ROOT)}: no heading #{anchor} in {files[address][0].relative_to(ROOT)}")

        titles = {address: page.title for address, (page, _) in pages.items()}
        titles |= {f"setup/{slug}/": name for slug, name in services}
        titles["setup/"] = words[lang]["services_title"]
        guides = [address for address in files if not address.startswith("setup/")]
        order = [*guides, "setup/"]

        def entry(address: str, here: str) -> str:
            back = "../" * here.count("/")
            current = " aria-current=page" if address == here else ""
            return f'<li><a href="{back + address or "./"}"{current}>{html.escape(titles[address])}</a></li>'

        for address in [*files, "setup/"]:
            back = "../" * address.count("/")
            root = back + ("../../" if own["path"] else "../")
            if address == "setup/":
                rows = "".join(
                    f'<li><a href="{slug}/"><svg aria-hidden="true"><use href="#{drawn(name)}"/></svg>{html.escape(name)}</a></li>'
                    for slug, name in services)
                title, summary, spoken, sections = titles[address], words[lang]["services_lead"], lang, []
                body = f'<p>{html.escape(summary)}</p><ul class="services-list">{rows}</ul>'
            else:
                page, spoken = pages[address]
                title, summary, body, sections = page.title, page.summary, page.body, page.sections
            note = "" if spoken == lang else f'<p class="untranslated">{html.escape(words[lang]["untranslated"])}</p>'
            place = order.index(address) if address in order else None
            turns = "" if place is None else "".join(
                f'<a class="{kind}" href="{back + order[to] or "./"}"><span>{html.escape(words[lang][kind])}</span>{html.escape(titles[order[to]])}</a>'
                for kind, to in (("previous", place - 1), ("next", place + 1)) if 0 <= to < len(order))
            made = fill(template, {
                **own, **words[lang], **shared,
                "lang": lang, "spoken": spoken, "root": root, "url": url, "address": f"{own['path']}docs/{address}",
                "docs_home": back or "./", "page_title": html.escape(title), "summary": html.escape(summary),
                "app_appearance": app(lang)["Appearance"], "app_system": app(lang)["System"], "app_light": app(lang)["Light"],
                "alternates": "\n".join(
                    f'<link rel="alternate" hreflang="{code}" href="{url}{other["path"]}docs/{address}">'
                    for code, other in [*languages.items(), ("x-default", languages["en"])]),
                "languages": "".join(
                    f'<li><a href="{root}{other["path"]}docs/{address}" hreflang="{code}" lang="{code}"'
                    f'{" aria-current=page" if code == lang else ""}>{other["language_name"]}</a></li>'
                    for code, other in languages.items()),
                "guides": "".join(entry(each, address) for each in guides),
                "services": entry("setup/", address) + "".join(entry(f"setup/{slug}/", address) for slug, _ in services),
                "sections": "".join(f'<li><a href="#{name}">{html.escape(words_)}</a></li>' for name, words_ in sections),
                "has_sections": "" if len(sections) > 1 else " hidden",
                "sprite": shared["marks_sprite"] if address == "setup/" else "",
            })
            # The text last: a guide may well have braces of its own.
            made = made.replace("<!--note-->", note).replace("<!--turns-->", turns).replace("<!--body-->", body)
            target = output / own["path"] / "docs" / address / "index.html"
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_text(made)
            count += 1

    (output / "docs-images").mkdir(exist_ok=True)
    for image in used:
        (output / "docs-images" / image.name).write_bytes(image.read_bytes())
    return count
