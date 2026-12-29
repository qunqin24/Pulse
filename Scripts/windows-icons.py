#!/usr/bin/env python3
"""Writes the provider icons as text WPF can parse.

WPF reads path data, not SVG files, and does not accept every shorthand SVG
allows (arc flags without separators, for one). Each icon in
Sources/Pulse/Resources becomes one line per shape in windows/Pulse/icons.txt:

    name|x y width height|opacity|stroke width, 0 when filled|path data

Run it after adding or changing an icon. With --check it only says whether the
file is up to date.

--lines <folder of the kubai-icons-swift package> writes the line icons of the
settings window to windows/PulseSettings/lines.txt in the same form, for the
names in LINES. SwiftPM keeps the package in .build/checkouts, which not every
checkout has, so --check does not cover them.
"""
import json
import re
import sys
import zlib
import xml.etree.ElementTree as ET
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SOURCE = ROOT / "Sources/Pulse/Resources"
TARGET = ROOT / "windows/Pulse/icons.txt"
LINES_TARGET = ROOT / "windows/PulseSettings/lines.txt"
# The same symbols as on the Mac (PulseSymbol).
LINES = """
arrow-left-right arrow-up-down banknote battery battery-charging bell binary bluetooth bot calendar calendar-clock camera chart-area chart-bar
chart-donut chart-line chevron-down chevron-left chevron-right chevron-up circle-check circle-dashed
circuit-board circle-plus circle-x clock code columns compass cpu credit-card currency-dollar expand eye fuel gauge globe grid hash heart history
hourglass info keyboard layout-dashboard link loader log-in memory-stick monitor mouse-pointer-click move network
paintbrush palette pen-tool pill pipette power rotate-ccw rotate-cw ruler server-crash server-rack sidebar sliders
smile split-view star sync tag terminal text-size timer trash triangle-alert type
user-round wifi-off
""".split()
LINE_WIDTH = "1.8"
# The package hides a line behind a knob; here the line stops at its edge.
CUT = {"M4 7L20 7": "M4 7L13.25 7M18.75 7L20 7", "M4 17L20 17": "M4 17L5.25 17M10.75 17L20 17"}
COUNTS = dict(M=2, L=2, H=1, V=1, C=6, S=4, Q=4, T=2, A=7, Z=0)
NUMBER = re.compile(r"[-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?")


def number(value):
    text = f"{value:.4f}".rstrip("0").rstrip(".")
    return "0" if text in ("-0", "") else text


def absolute(data, scale):
    """The same path in absolute commands, one per segment."""
    out, at, x, y, start = [], 0, 0.0, 0.0, (0.0, 0.0)
    command = None

    def skip():
        nonlocal at
        while at < len(data) and data[at] in " ,\t\r\n":
            at += 1

    while True:
        skip()
        if at >= len(data):
            break
        if data[at].isalpha():
            command = data[at]
            at += 1
            if command.upper() not in COUNTS:
                raise ValueError(f"unknown command {command}")
        elif command is None or command in "zZ":
            raise ValueError("numbers without a command")
        kind, relative = command.upper(), command.islower()
        values = []
        for index in range(COUNTS[kind]):
            skip()
            if kind == "A" and index in (3, 4):
                if data[at] not in "01":
                    raise ValueError("bad arc flag")
                values.append(float(data[at]))
                at += 1
                continue
            found = NUMBER.match(data, at)
            if not found:
                raise ValueError(f"expected a number at {at}")
            values.append(float(found[0]))
            at = found.end()
        if kind == "Z":
            out.append("Z")
            x, y = start
            continue
        if kind == "H":
            values, kind = [values[0], 0.0 if relative else y], "L"
        elif kind == "V":
            values, kind = [0.0 if relative else x, values[0]], "L"
        if relative:
            pairs = [5] if kind == "A" else range(0, len(values), 2)
            for index in pairs:
                values[index] += x
                values[index + 1] += y
        x, y = values[-2:]
        if kind == "M":
            start = (x, y)
        scaled = [v if kind == "A" and i in (2, 3, 4) else v * scale for i, v in enumerate(values)]
        out.append(kind + " ".join(number(v) for v in scaled))
        # More pairs after a move are lines.
        command = {"M": "L", "m": "l"}.get(command, command)
    return " ".join(out)


def outline(tag, shape):
    get = lambda name, fallback=0.0: float(shape.get(name, fallback))
    if tag == "path":
        return shape.get("d")
    if tag == "circle":
        cx, cy, r = get("cx"), get("cy"), get("r")
        return f"M{cx - r} {cy} A{r} {r} 0 1 1 {cx + r} {cy} A{r} {r} 0 1 1 {cx - r} {cy} Z"
    if tag == "rect":
        x, y, w, h = get("x"), get("y"), get("width"), get("height")
        r = get("rx", shape.get("ry", 0))
        if not r:
            return f"M{x} {y} h{w} v{h} h{-w} Z"
        arc = f"a{r} {r} 0 0 1"
        return (
            f"M{x + r} {y} h{w - 2 * r} {arc} {r} {r} v{h - 2 * r} {arc} {-r} {r} "
            f"h{2 * r - w} {arc} {-r} {-r} v{2 * r - h} {arc} {r} {-r} Z"
        )
    raise ValueError(f"unsupported shape {tag}")


def shapes(element, inherited):
    tag = element.tag.split("}")[-1]
    if tag in ("title", "defs", "clipPath", "mask"):
        return
    style = dict(inherited)
    for name in ("fill", "stroke", "stroke-width", "fill-rule"):
        style[name] = element.get(name, style.get(name))
    style["opacity"] = style["opacity"] * float(element.get("opacity", 1))
    transform = element.get("transform")
    if transform:
        scale = re.fullmatch(r"scale\(([\d.]+)\)", transform.strip())
        if not scale:
            raise ValueError(f"unsupported transform {transform}")
        style["scale"] *= float(scale[1])
    if tag in ("svg", "g"):
        for child in element:
            yield from shapes(child, style)
        return
    data = absolute(outline(tag, element), style["scale"])
    if style["fill"] != "none":
        opacity = style["opacity"] * float(element.get("fill-opacity", 1))
        rule = "F0" if style["fill-rule"] == "evenodd" else "F1"
        yield f"{number(opacity)}|0|{rule} {data}"
    if style["stroke"] not in (None, "none"):
        width = float(style["stroke-width"] or 1) * style["scale"]
        yield f"{number(style['opacity'])}|{number(width)}|F1 {data}"


def lines():
    for file in sorted(SOURCE.glob("*.svg")):
        root = ET.parse(file).getroot()
        box = " ".join(number(float(part)) for part in root.get("viewBox").split())
        start = {"opacity": 1.0, "scale": 1.0}
        try:
            for shape in shapes(root, start):
                yield f"{file.stem}|{box}|{shape}\n"
        except ValueError as problem:
            sys.exit(f"{file.name}: {problem}")


def line_icons(package):
    data = (Path(package) / "Sources/KubaiIcons/Resources/line.json.deflate").read_bytes()
    found = {icon["name"]: icon for icon in json.loads(zlib.decompress(data, -zlib.MAX_WBITS))}
    for name in LINES:
        for shape in found[name]["w"]["2"]["o"]:
            if shape.get("ghost"):
                continue
            drawn = CUT.get(shape["d"], shape["d"]) if name == "sliders" else shape["d"]
            path = absolute(drawn, 1.0)
            width = "0" if shape["k"] == "solid" else LINE_WIDTH
            yield f"line-{name}|0 0 24 24|1|{width}|F1 {path}\n"


def main():
    if "--lines" in sys.argv[1:]:
        text = "".join(line_icons(sys.argv[sys.argv.index("--lines") + 1]))
        LINES_TARGET.write_text(text)
        print(f"{LINES_TARGET.relative_to(ROOT)}: {text.count(chr(10))} shapes")
        return
    text = "".join(lines())
    if "--check" in sys.argv[1:]:
        if not TARGET.exists() or TARGET.read_text() != text:
            sys.exit("windows/Pulse/icons.txt is out of date: run Scripts/windows-icons.py")
        print("The Windows icons are up to date.")
        return
    TARGET.parent.mkdir(parents=True, exist_ok=True)
    TARGET.write_text(text)
    print(f"{TARGET.relative_to(ROOT)}: {text.count(chr(10))} shapes")


if __name__ == "__main__":
    main()
