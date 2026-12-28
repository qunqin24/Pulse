#!/usr/bin/env python3
"""A preview of Pulse for Windows: whether it may be released, and its page.

Usage:
    Scripts/windows-release.py check 1.24.0-preview.1   # exits 1 and says why not
    Scripts/windows-release.py notes 1.24.0-preview.1   # the GitHub release page

What a preview brought is written in windows/CHANGELOG.md, in the grammar of
CHANGELOG.md, whose entries are the Mac's and reach every Mac's update window.
The page has the same shape as the Mac's, which the Windows app reads its notes
from (`notes` in core/crates/pulse-shell/src/updates.rs).
See Docs/windows-packaging.md.
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

import changelog

ROOT = Path(__file__).resolve().parent.parent
CHANGELOG = ROOT / "windows" / "CHANGELOG.md"
PROBLEMS = f"{changelog.REPOSITORY}/issues/98"

# The Mac's sections, with the words that are true on Windows.
WORDS = {
    "cn": {
        "title": "Windows 预览版",
        "upgrade": "**已经在运行 {previous}？** 会自动提示更新，也可在 **设置 → 关于 → 版本** 手动检查。",
        "install": (
            "下载 **{setup}** 并运行，不需要管理员权限。安装包没有代码签名，"
            "Windows 会显示「Windows 已保护你的电脑」：点击 **更多信息**，再点击 **仍要运行**。"
            "如果 Windows 11 开启了「智能应用控制」，Pulse 会被直接阻止，系统不提供单独放行，目前无法在这样的电脑上使用。"
            "不想安装时，可以下载 **{portable}**，解压后运行 `Pulse.exe`；便携版不会自动更新。"
            "\n\n需要 64 位的 Windows 10（1809 或更高版本）或 Windows 11。"
            "\n\n遇到问题请在 [#98]({problems}) 中反馈。如果 Pulse 意外退出，请附上临时文件夹（`%TEMP%`）中的 "
            "`Pulse-error.txt` 或 `PulseSettings-error.txt`；发送前请先查看，删去不想公开的内容，例如文件路径中的用户名。"
        ),
    },
    "en": {
        "title": "Windows preview",
        "upgrade": (
            "**Already running {previous}?** Pulse will offer {version} on its own — "
            "or check in **Settings → About → Version**."
        ),
        "install": (
            "Download and run **{setup}**; it needs no administrator rights. The installer has no code "
            "signature, so Windows shows “Windows protected your PC”: select **More info**, then **Run anyway**. "
            "With Smart App Control on, Windows 11 blocks Pulse and offers no exception for one app, so it can't be "
            "used on such a PC for now. "
            "To use Pulse without installing it, download **{portable}**, unpack it and run `Pulse.exe`; "
            "the portable copy does not update itself."
            "\n\nRequires 64-bit Windows 10 (version 1809 or later) or Windows 11."
            "\n\nPlease report problems in [#98]({problems}). If Pulse quit by itself, attach `Pulse-error.txt` or "
            "`PulseSettings-error.txt` from the temporary folder (`%TEMP%`); read it first and remove what you would "
            "rather not publish, such as your user name in a file path."
        ),
    },
}


def numbers(version: str) -> tuple[int, ...]:
    return tuple(int(part) for part in version.split("-")[0].split("."))


def versions(text: str) -> list[str]:
    """Newest first, as the file has them."""
    return re.findall(r"^## (\S+)\s*$", text, re.M)


def entry(version: str, text: str) -> str:
    match = re.search(rf"^## {re.escape(version)}\s*$(.*?)(?=^## |\Z)", text, re.M | re.S)
    return match.group(1).strip() if match else ""


def problem(version: str, text: str, mac: str) -> str | None:
    """Why this version can't be released."""
    if not re.fullmatch(r"\d+\.\d+\.\d+-preview\.[1-9]\d*", version):
        return f"{version} is not a preview's version, such as 1.24.0-preview.1"
    # A preview comes before the final version of the same number: with that
    # one out already, it would be older than what it was built from.
    if numbers(version) <= numbers(mac):
        return f"{version} does not come after VERSION ({mac})"
    if [language["id"] for language, body in changelog.split_languages(entry(version, text)) if body] != ["cn", "en"]:
        return f"windows/CHANGELOG.md needs an entry for {version} with **中文** and **English**"
    return None


def page(version: str, text: str) -> str:
    listed = versions(text)
    older = listed[listed.index(version) + 1 :]
    sections = changelog.split_languages(entry(version, text))
    parts = [" | ".join(f"[{language['name']}](#{language['id']}-pulse-{version})" for language, _ in sections)]
    for index, (language, body) in enumerate(sections):
        words = WORDS[language["id"]]
        if index:
            parts.append("---")
        parts.append(f"<h2 id=\"{language['id']}-pulse-{version}\">Pulse {version} · {words['title']}</h2>")
        if older:
            parts.append(words["upgrade"].format(previous=older[0], version=version))
        parts.append(changelog.promote_headings(body))
        parts.append(f"## {language['install_heading']}")
        parts.append(
            words["install"].format(
                setup=f"Pulse-Windows-{version}-x64-Setup.exe",
                portable=f"Pulse-Windows-{version}-x64-Portable.zip",
                problems=PROBLEMS,
            )
        )
    return "\n\n".join(parts)


def main() -> None:
    if len(sys.argv) != 3 or sys.argv[1] not in ("check", "notes"):
        sys.exit(__doc__)
    version = sys.argv[2]
    text = CHANGELOG.read_text(encoding="utf-8")
    wrong = problem(version, text, (ROOT / "VERSION").read_text(encoding="utf-8").strip())
    if wrong:
        sys.exit(wrong)
    if sys.argv[1] == "notes":
        print(page(version, text))


if __name__ == "__main__":
    main()
