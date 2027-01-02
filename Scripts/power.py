#!/usr/bin/env python3
"""What Pulse costs to keep running. Docs/power.md says how to read the figures.

  Scripts/power.py app [--seconds 60]           the Pulse that is running now
  Scripts/power.py scenes [-o before.json]      its parts, one at a time, in a test
                          [--only robot,panel]
  Scripts/power.py compare before.json after.json
  Scripts/power.py estimate --every 2 --seen 3=12.4 --seen 1=33.4
                                                what was measured at two intervals, at a third
  Scripts/power.py estimate --every 1 --instructions 80
                                                something not built yet, from its work

Nothing needs a password: macOS counts energy for each process, and lets its
owner read it (`proc_pid_rusage`). A chip's factor on another Mac is not measured
here but in the app: Settings → About → Power test (`Pulse --power-test`).
"""
import argparse
import ctypes
import json
import os
import statistics
import subprocess
import sys
import tempfile
import time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
# unit, decimals, and the smallest difference worth a word: as it is, and as a share. Two runs of
# the same code came out up to 14% apart in energy and 3% in instructions.
MEASURES = {"energy": ("mW", 2, 0.5, 0.15), "cpu": ("ms/s", 2, 0.5, 0.15),
            "instructions": ("M/s", 1, 2.0, 0.05), "wakeups": ("/s", 1, 1.0, 0.25)}

# Where the next three come from, and how far to trust them: Docs/power.md.
# nJ an instruction on an M4, efficiency and performance cores.
SLOW, FAST = 0.06, 0.19
# The energy of the same work, an M4's being 1.
CHIPS = {"M1": (1.23, 1.23), "M1 Pro": (1.85, 1.85), "M2": (1.14, 1.26), "M2 Pro": (1.45, 1.72), "M3": (1.07, 1.07),
         "M4": (1, 1), "M4 Pro": (1.23, 1.47), "M4 Max": (1.65, 1.65), "M5": (1.04, 1.04), "M5 Pro": (1.42, 1.42), "M6": (0.89, 0.89)}
# The chips above whose figure was measured, with the app's power test. The rest are estimates
# from public reviews. Add a chip here only with a run on it (Docs/power.md).
MEASURED = {"M4"}
# What a 13-inch MacBook Air M4 draws browsing: 53.8 Wh over Apple's 15 hours.
LAPTOP = 3600


def spent(pid):
    """Milliseconds of processor, millijoules and wakeups since the process began."""
    lib = ctypes.CDLL("/usr/lib/libproc.dylib", use_errno=True)
    info = (ctypes.c_uint64 * 80)()  # rusage_info_v6, after a 16-byte uuid
    if lib.proc_pid_rusage(pid, 6, info):
        sys.exit(f"macOS gives no figures for process {pid}: {os.strerror(ctypes.get_errno())}")
    base = (ctypes.c_uint32 * 2)()
    ctypes.CDLL(None).mach_timebase_info(base)
    # Counted in 64-bit fields from the end of the uuid: <sys/resource.h>, struct rusage_info_v6.
    field = lambda index: info[2 + index]
    return {"cpu": (field(0) + field(1)) * base[0] / base[1] / 1e6,
            "energy": field(40) / 1e6, "wakeups": field(2) + field(3), "instructions": field(29) / 1e6}


def app(args):
    found = subprocess.run(["pgrep", "-x", "Pulse"], capture_output=True, text=True).stdout.split()
    pid = args.pid or (int(found[0]) if len(found) == 1 else None)
    if pid is None:
        sys.exit("Pulse is not running." if not found else f"Several are running ({', '.join(found)}): give one with --pid.")
    rounds = 6
    print(f"Pulse ({pid}), {args.seconds} s. Leave the panel as you want it measured.")
    rows = []
    for _ in range(rounds):
        before, start = spent(pid), time.monotonic()
        time.sleep(args.seconds / rounds)
        after, passed = spent(pid), time.monotonic() - start
        rows.append({key: (after[key] - before[key]) / passed for key in MEASURES})
    table(["Pulse"], {"Pulse": rows})
    if args.output:
        save(args.output, ["Pulse"], {"Pulse": rows})


def scenes(args):
    order, found = measure(args.seconds, args.rounds, args.only)
    table(order, found)
    if args.output:
        save(args.output, order, found)


def measure(seconds, rounds, only):
    """Builds, then runs PowerTests."""
    with tempfile.TemporaryDirectory() as folder:
        output = os.path.join(folder, "power.json")
        env = dict(os.environ, PULSE_POWER=output, PULSE_POWER_SECONDS=str(seconds), PULSE_POWER_ROUNDS=str(rounds))
        if only:
            env["PULSE_POWER_ONLY"] = only
        # Optimised, as what ships is: a debug build spends many times as much on the same work.
        # Not `-c release`: the made-up data the other tests draw is left out of that one.
        # In a folder of its own, or the next ordinary build would start from nothing.
        swift = ["-Xswiftc", "-O", "--scratch-path", ".build/power"]
        print("Building (minutes the first time)…", flush=True)
        step(["swift", "build", "--build-tests", *swift], env)
        print("Measuring. Leave the Mac alone, with its screen on.", flush=True)
        step(["swift", "test", "--skip-build", "--filter", "PowerTests", *swift], env)
        if not os.path.exists(output):
            sys.exit("Nothing was measured.")
        return load(output)


def step(command, env):
    run = subprocess.run(command, cwd=ROOT, env=env, capture_output=True, text=True)
    if run.returncode:
        sys.exit((run.stdout + run.stderr)[-3000:] + f"\n{' '.join(command[:2])} failed.")


def save(path, order, found):
    with open(path, "w") as file:
        json.dump({"order": order, "scenes": found}, file, indent=1)
    print(f"Kept in {path}")


def load(path):
    with open(path) as file:
        report = json.load(file)
    return report["order"], report["scenes"]


def middle(rows, key):
    return statistics.median(row[key] for row in rows)


def spread(rows, key):
    values = [row[key] for row in rows]
    return (max(values) - min(values)) / 2


def table(order, found):
    print(f"\n{'':32}" + "".join(f"{key + ' ' + MEASURES[key][0]:>20}" for key in MEASURES))
    for name in order:
        cells = (f"{middle(found[name], key):.{d}f} ±{spread(found[name], key):.{d}f}" for key, (_, d, *_) in MEASURES.items())
        print(f"{name:32}" + "".join(f"{cell:>20}" for cell in cells))


def estimate(args):
    if args.seen:
        if len(args.seen) != 2 or args.seen[0][0] == args.seen[1][0]:
            sys.exit("Give --seen twice, at two different intervals.")
        (a, at_a), (b, at_b) = args.seen
        each = (at_a - at_b) / (1 / a - 1 / b)
        constant = at_a - each / a
        print(f"Each time {each:.2f} mJ, and {constant:.2f} mW whatever the interval.")
    elif args.instructions is not None:
        each, constant = args.instructions * (SLOW * (1 - args.fast) + FAST * args.fast), 0
        print(f"Each time {each:.2f} mJ, {args.fast:.0%} of it on performance cores.")
    else:
        sys.exit("Give --seen twice, or --instructions.")
    power = constant + each / args.every
    print(f"\nEvery {args.every:g} s{'':12}mW   of a laptop's battery   chip factor")
    for chip, (low, high) in CHIPS.items():
        figures = f"{power * low:.1f}" if low == high else f"{power * low:.1f}–{power * high:.1f}"
        factor = f"{low:g}" if low == high else f"{low:g}–{high:g}"
        kind = "measured" if chip in MEASURED else "estimated"
        print(f"{chip:10}{figures:>14}{power * high / LAPTOP:>17.2%}   {factor} {kind}")


def seen(text):
    interval, power = text.split("=")
    return float(interval), float(power)


def compare(args):
    (order, old), (_, new) = load(args.before), load(args.after)
    order = [name for name in order if name in new]
    if not order:
        sys.exit("The two have no scene in common.")
    print(f"{'':32}" + "".join(f"{key + ' ' + MEASURES[key][0]:>24}" for key in MEASURES))
    worse = []
    for name in order:
        cells = []
        for key, (unit, digits, least, share) in MEASURES.items():
            was, now = middle(old[name], key), middle(new[name], key)
            # Told apart only where the two sets of rounds do not meet.
            noise = max(spread(old[name], key) + spread(new[name], key), least, was * share)
            mark = " ▲" if now - was > noise else " ▼" if was - now > noise else "  "
            if mark == " ▲":
                worse.append(f"{name}: {key} {was:.{digits}f} → {now:.{digits}f} {unit}")
            cells.append(f"{was:.{digits}f} → {now:.{digits}f}{mark}")
        print(f"{name:32}" + "".join(f"{cell:>24}" for cell in cells))
    print("\n" + ("Costs more:\n  " + "\n  ".join(worse) if worse else "Nothing costs more, beyond what the rounds differ by."))


parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
commands = parser.add_subparsers(required=True)
one = commands.add_parser("app")
one.add_argument("--seconds", type=float, default=60)
one.add_argument("--pid", type=int)
one.add_argument("-o", "--output")
one.set_defaults(run=app)
one = commands.add_parser("scenes")
one.add_argument("--seconds", type=float, default=6)
one.add_argument("--rounds", type=int, default=3)
one.add_argument("--only")
one.add_argument("-o", "--output")
one.set_defaults(run=scenes)
one = commands.add_parser("compare")
one.add_argument("before")
one.add_argument("after")
one.set_defaults(run=compare)
one = commands.add_parser("estimate")
one.add_argument("--every", type=float, required=True, metavar="SECONDS")
one.add_argument("--seen", type=seen, action="append", metavar="SECONDS=MW")
one.add_argument("--instructions", type=float, metavar="MILLIONS", help="each time")
one.add_argument("--fast", type=float, default=0.5, help="share on performance cores (0.5)")
one.set_defaults(run=estimate)
arguments = parser.parse_args()
arguments.run(arguments)
