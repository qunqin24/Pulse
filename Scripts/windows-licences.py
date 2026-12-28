#!/usr/bin/env python3
"""Writes the licences of the libraries that travel inside Pulse for Windows.

The Rust crates in pulse_shell.dll and pulse-json.exe, and the NuGet packages
of the settings program, each ask for their notice in every copy. Their texts
are taken from the packages this very build used, so nothing has to be kept in
step by hand. What THIRD_PARTY_NOTICES.md already carries is not repeated here.

Usage:
    Scripts/windows-licences.py <output> [--nuget <project.assets.json>]

Stops when a library has no licence text and none is named for it below. Needs
Python 3.9 and cargo; downloads nothing that the build has not.
"""

from __future__ import annotations

import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CORE = ROOT / "core"
TARGET = "x86_64-pc-windows-msvc"
SHIPPED = "pulse-shell"
NAMES = re.compile(r"^(un)?licen[sc]e|^copying|^copyright|^notice|^third.?party", re.I)
KINDS = ("", ".txt", ".md", ".rtf")
# In THIRD_PARTY_NOTICES.md, with the C sources they carry.
NOTICED = ("rquickjs-core", "rquickjs-sys")
# Tools of the build, of which nothing is shipped.
TOOLS = "Microsoft.Windows.SDK.BuildTools"
# Published without its licence file. The other crate is by the same authors, under the same one.
SAME_AS = {"alloc-stdlib": "alloc-no-stdlib"}


def cargo(*arguments: str) -> str:
    return subprocess.run(
        ("cargo", *arguments, "--locked"), cwd=CORE, check=True, capture_output=True, text=True, encoding="utf-8"
    ).stdout


def texts(folder: Path) -> list[str]:
    """The licence files at the top of a package, and all in a folder it has for them."""
    files = []
    for entry in sorted(folder.iterdir()):
        if not NAMES.match(entry.name):
            continue
        # A licence such as LICENSE-MIT has no suffix that says it is text.
        if entry.is_dir():
            files += sorted(file for file in entry.iterdir() if file.is_file() and file.suffix.lower() in KINDS)
        elif entry.suffix.lower() not in (".html", ".pdf", ".rs"):
            files.append(entry)
    return [file.read_text(encoding="utf-8-sig", errors="replace").replace("\r\n", "\n").strip() for file in files]


def crates() -> list[tuple[str, str, Path]]:
    """Name with version, licence and folder of each crate that is linked in."""
    tree = cargo(
        "tree", "-p", SHIPPED, "--target", TARGET, "-e", "normal", "--prefix", "none", "--format", "{p}",
    )
    # A procedural macro runs in the compiler and is not in the program.
    linked = {
        tuple(line.split()[:2]) for line in tree.splitlines() if line.strip() and "(proc-macro)" not in line
    }
    found = []
    for package in json.loads(cargo("metadata", "--format-version", "1", "--filter-platform", TARGET))["packages"]:
        if package["source"] and (package["name"], f"v{package['version']}") in linked:
            name = f"{package['name']} {package['version']}"
            found.append((name, package["license"] or "", Path(package["manifest_path"]).parent))
    return sorted(found)


def nuget(assets: Path) -> list[tuple[str, str, Path]]:
    listed = json.loads(assets.read_text(encoding="utf-8-sig"))
    folders = [Path(folder) for folder in listed["packageFolders"]]
    found = []
    for name, library in listed["libraries"].items():
        if library["type"] != "package" or name.startswith(TOOLS):
            continue
        folder = next(at for at in (base / library["path"] for base in folders) if at.is_dir())
        found.append((name.replace("/", " "), "", folder))
    return sorted(found)


def main() -> None:
    arguments = sys.argv[1:]
    if not arguments or len(arguments) not in (1, 3) or len(arguments) == 3 and arguments[1] != "--nuget":
        sys.exit(__doc__)
    libraries = crates()
    if len(arguments) == 3:
        libraries += nuget(Path(arguments[2]))
    # Many share one text word for word, which is printed once under all their names.
    shared: dict[str, list[str]] = {}
    bare = []
    folders = {name.split()[0]: folder for name, _, folder in libraries}
    for name, licence, folder in libraries:
        crate = name.split()[0]
        if crate in NOTICED:
            continue
        own = texts(folders.get(SAME_AS.get(crate, ""), folder))
        if not own:
            bare.append(f"{name} ({licence})")
        for text in own:
            shared.setdefault(text, []).append(f"{name} ({licence})" if licence else name)
    if bare:
        sys.exit("No licence text came with:\n  " + "\n  ".join(bare))
    parts = ["Pulse for Windows includes the libraries below. Each is under the licence that follows its name."]
    parts += ["\n".join(names) + "\n\n" + text for text, names in sorted(shared.items(), key=lambda pair: pair[1])]
    Path(arguments[0]).write_text(("\n\n" + "=" * 80 + "\n\n").join(parts) + "\n", encoding="utf-8", newline="\n")
    print(f"{len(libraries)} libraries, {len(shared)} licence texts")


if __name__ == "__main__":
    main()
