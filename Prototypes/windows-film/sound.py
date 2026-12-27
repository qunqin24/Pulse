#!/usr/bin/env python3
"""Mixes the film's sound from ready-made files into build.noindex/windows-film/sound.m4a. See README.md."""
import re, subprocess, sys, urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
OUTPUT = ROOT / "build.noindex/windows-film"
FILES = OUTPUT / "audio"
LENGTH, RATE, LOUDNESS = 132, 48000, -14.0

# What About Action?, Diego Nava: Mixkit's number, its tempo, its first beat. At 120 beats a minute a bar is two seconds.
TRACK, TEMPO, FIRST = 474, 121, .249
# (from, to in the film; from in the track; level in dB; how long it fades in and out)
# The track's beat is full from 16, rests from 48, builds from 60 and is full again from 64.
MUSIC = [
    (14, 46, 14, 0, 2, .01),       # comes in with the panel
    (46, 56, 38, 0, .01, .01),     # four bars again, for the notifications and the edges
    (56, 110, 54, 0, .01, .01),    # rests for the robots, full again at 66 with the 86, lighter from 97
    (110, 132, 52, 0, .01, 4),     # rests for "no account" and the stars, full again at 122 with Windows, and fades out from 128
]
# The music steps back for a sound that has to be heard: (when, for how long, by how much)
DUCKS = [(25.45, .3, .3), (46.7, .55, .55), (48.95, .5, .5), (58.95, .3, .4), (65.95, .4, .4), (98.15, .3, .35), (121.95, .3, .3)]
# (Mixkit's number, what it is, when it is heard, where in the file that is, level in dB, from and length if only a part)
EFFECTS = [
    (2537, "keyboard", .4, .03, 13, (6.59, 1.62)),
    *((1120, "click: a step is done", at, .100, 1, None) for at in (2.27, 2.77, 3.27)),
    (772, "impact: the limit is reached", 5.62, .414, -7, None),
    *((3005, "pop: a window", at, .020, -5, None) for at in (9.52, 10.52, 11.52)),
    *((2364, "pop: a window", at, .040, -6, None) for at in (10.02, 11.02)),
    (790, "riser: too many windows", 14.0, 2.489, 4, None),
    (1465, "swoosh: into the edge", 14.95, 1.561, -2, None),
    (1490, "whoosh: the detailed card", 25.6, .718, -4, None),
    (2354, "notification: nearly used up", 46.77, .055, -1, None),
    (2354, "notification: reset", 49.02, .055, 2, None),
    (3005, "pop: the panel on the left", 52.05, .020, -3, None), (2364, "pop: the panel at the top", 53.05, .040, -4, None), (3005, "pop: the panel at the bottom", 54.05, .020, -3, None),
    (1490, "whoosh: to the robots", 59.1, .718, -4, None),
    (772, "impact: 86", 66.03, .414, -1, None),
    *((1120, "click: the next way to split", at, .100, 5, None) for at in (80.5, 82.5, 84.5)),
    (1490, "whoosh: the year in review", 98.3, .718, -3, None),
    *((3005, "pop: one more", at, .020, -7, None) for at in (104.52, 105.52, 106.52, 107.52)),
    *((2364, "pop: one more", at, .040, -8, None) for at in (105.02, 106.02, 107.02, 108.02)),
    (2350, "sparkle: 700 stars", 116.1, .454, 4, None),
    (1490, "whoosh: before Windows", 121.65, .718, -1, None),
    (1143, "impact: Windows", 122.03, .609, -3, None),
]


def source(kind: str, number: int) -> Path:
    file = FILES / f"{kind}-{number}.mp3"
    address = f"https://assets.mixkit.co/music/{number}/{number}.mp3" if kind == "music" else f"https://assets.mixkit.co/active_storage/sfx/{number}/{number}-preview.mp3"
    if not file.exists():
        if "--download" not in sys.argv:
            raise SystemExit(f"{file.relative_to(ROOT)} is missing. Run with --download to get it from {address}")
        FILES.mkdir(parents=True, exist_ok=True)
        with urllib.request.urlopen(urllib.request.Request(address, headers={"User-Agent": "Mozilla/5.0"})) as reply:
            file.write_bytes(reply.read())
    return file


def mix() -> None:
    inputs, graph, labels = [], [], []
    lowered = "*".join(f"(1-{by}*clip((t-{at})/0.05,0,1)*clip(({at + length}-t)/0.25+1,0,1))" for at, length, by in DUCKS)

    def add(file: Path, chain: str, at: float, music: bool = False) -> None:
        index = len(labels)
        inputs.extend(["-i", str(file)])
        graph.append(f"[{index}:a]aformat=channel_layouts=stereo,{chain},adelay={round(at * RATE)}S:all=1[a{index}]")
        labels.append(f"[a{index}]")
        if music:
            graph[-1] = graph[-1].replace(f"[a{index}]", f",asetnsamples=256,volume=volume='{lowered}':eval=frame[a{index}]")

    for start, end, bar, level, fade_in, fade_out in MUSIC:
        # A cut starts a hundredth early, so the beat on the bar line is whole.
        early = .01 if start else 0
        begin, length = FIRST * TEMPO / 120 + bar - early, end - start + early + (.01 if fade_out < .02 else 0)
        # Slowed by less than two percent like a record: no stretching, so nothing is smeared.
        add(source("music", TRACK), f"asetrate={44100 * 120 / TEMPO:.4f},aresample={RATE},atrim=start={begin:.5f}:duration={length:.5f},asetpts=PTS-STARTPTS,"
            f"afade=t=in:d={fade_in}:curve=qsin,afade=t=out:st={length - fade_out:.5f}:d={fade_out},volume={level}dB", start - early, True)
    for number, _, heard, inside, level, part in EFFECTS:
        cut = f"atrim=start={part[0]}:duration={part[1]},asetpts=PTS-STARTPTS,afade=t=in:d=0.02,afade=t=out:st={part[1] - .12}:d=0.12," if part else ""
        add(source("sfx", number), f"aresample={RATE},{cut}volume={level}dB", heard - inside)
    # Silence from beginning to end holds the length: without it the mix ends in the first gap between sounds.
    joined = ";".join(graph) + f";anullsrc=r={RATE}:cl=stereo,atrim=duration={LENGTH}[base];[base]" + "".join(labels) + f"amix=inputs={len(labels) + 1}:normalize=0:duration=first"

    def run(tail: str, *output: str) -> str:
        return subprocess.run(["ffmpeg", "-hide_banner", "-nostats", "-y", *inputs, "-filter_complex", f"{joined}{tail}[out]", "-map", "[out]", *output], check=True, capture_output=True, text=True, timeout=60).stderr

    loudness = lambda report: float(re.findall(r"I:\s+(-?[\d.]+) LUFS", report)[-1])
    gain = LOUDNESS - loudness(run(",ebur128", "-f", "null", "-"))
    file = OUTPUT / "sound.m4a"
    run(f",volume={gain:.2f}dB,alimiter=limit=.8:attack=4:release=80:level=0", "-ar", str(RATE), "-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart", str(file))
    report = subprocess.run(["ffmpeg", "-hide_banner", "-nostats", "-i", str(file), "-af", "ebur128=peak=true", "-f", "null", "-"], capture_output=True, text=True).stderr
    lasts = float(subprocess.run(["ffprobe", "-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", str(file)], check=True, capture_output=True, text=True).stdout)
    if abs(lasts - LENGTH) > .1:
        raise SystemExit(f"{file.name} lasts {lasts} s, not {LENGTH}")
    print(file.relative_to(ROOT), f"{file.stat().st_size // 1024} KB", f"{loudness(report)} LUFS", "peak", re.findall(r"Peak:\s+(-?[\d.]+)", report)[-1], "dB", f"(gain {gain:+.1f})")


mix()
