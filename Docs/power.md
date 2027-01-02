# What Pulse costs to keep running

Owns: how the energy Pulse spends is measured, the figures so far, and the formula for working out a cost without a run. Used when a change repeats something: a timer, a poll, an animation, a shorter interval.

```bash
Scripts/power.py scenes -o before.json              # on main
Scripts/power.py scenes -o after.json               # on the branch
Scripts/power.py compare before.json after.json
```

For a chip's factor on another Mac, see [The power test](#the-power-test).

`compare` marks what costs more (▲) where the two sets of rounds do not overlap. The first run builds for several minutes, then about three and a half minutes are spent measuring; `--only robot,panel` measures fewer. Keep the screen on and leave the Mac alone.

`Scripts/power.py app` measures the Pulse that is running now, for a minute, as it is set up. It changes nothing in it.

## What is measured

macOS counts energy, processor time, instructions and wakeups for each process, and lets its owner read them without a password (`proc_pid_rusage`, `RUSAGE_INFO_V6`). Activity Monitor's "Energy Impact" is another figure, with no unit.

`PowerTests` shows one part of Pulse at a time, for three rounds in turn: nothing, the panel, the panel with this Mac's figures at 3 s and at 1 s, two cards, a robot. All of it is made up: no account, no network, and none of the settings of the person running it.

**A feature that repeats something adds itself to `scenes`**, switched on. Its cost is the difference from the scene without it.

Two things that gave wrong figures while this was made (2027-01-02):

- **A debug build.** It spends several times as much on some of the same work, so the script builds with `-O`, in `.build/power`. `-c release` leaves out made-up data that other tests need, and does not compile.
- **A test without the app's loop.** The panel never heard that it was on screen, and read nothing; animations were drawn on the main thread, and the panel at 1 s showed 1,800 mW in place of 30. `runAsApp` starts `NSApp.run()`.

**Not in the figures:** what other processes do for Pulse (WindowServer's compositing, a CLI or the Codex helper that Pulse starts) and the graphics processor. Glass, blur and fluffy robots need their own look, in Instruments or `powermetrics`. An Intel Mac reports no energy; the processor time holds there. A virtual machine is not a place to measure either.

## The figures

Mac mini M4, 595 processes running, 2027-01-02. Drawing and reading together, as Pulse's own process spends them.

| | Energy | Processor, one core | Instructions |
|---|---|---|---|
| Nothing | 0.02 mW | 0.02% | 0.2 M/s |
| The panel, drawn out, nothing changing | 0.08 mW | 0.1% | 0.6 M/s |
| With this Mac's figures, every 3 s (the default) | 13 mW | 2.8% | 91 M/s |
| With this Mac's figures, every second | 33 mW | 6.9% | 233 M/s |
| The CPU's card open, every 3 s | 5 mW | 1.3% | 38 M/s |
| The network's card open, every 3 s | 0.5 mW | 0.3% | 8 M/s |
| A robot at rest | 7 mW | 3.6% | 96 M/s |
| A robot working | 16 mW | 6.0% | 202 M/s |

This Mac has no battery, so "this Mac's figures" are the other four. A whole Pulse in use, its panel drawn out with those four at 3 s, was read at 10 to 14 mW. Read again on 2027-01-02, after `app` was put right (it had taken the performance cores' energy for all of it), it came to 14 mW over a minute, moving widely between parts of that minute.

**Go by the instructions first.** Two runs of the same code differed by up to 3% in them and up to 14% in energy, since macOS chooses the cores. `compare` passes over differences that small.

## The formula

```
mW  =  constant  +  (millijoules each time) / (seconds between)
mJ each time  =  (0.06 × millions of instructions on efficiency cores
                + 0.19 × millions of instructions on performance cores) × chip
```

The instructions are the work itself, nearly the same on every Apple chip. What one of them costs depends on the chip and the kind of core.

**From two intervals to any other.** Measured at 3 s and 1 s, this Mac's figures come to 31.5 mJ a reading and 1.9 mW whatever the interval. That gives 17.7 mW at 2 s and 8.2 mW at 5 s; measured, 17.1 and 7.6.

```bash
Scripts/power.py estimate --every 2 --seen 3=12.4 --seen 1=33.4
```

**From the work, before it is built.** The reading of this Mac's figures, drawing included, is about 240 million instructions, half of them on performance cores. Something a third of that, once a second:

```bash
Scripts/power.py estimate --every 1 --instructions 80
```

0.06 and 0.19 nJ an instruction were fitted on one Mac mini M4 (2027-01-02), and give this Mac's figures at four intervals within about 10%.

### Other chips

| Chip | Energy for the same work, M4 = 1 | |
|---|---|---|
| M1 / M1 Pro | 1.23 / 1.85 | estimated |
| M2 / M2 Pro | 1.14–1.26 / 1.45–1.72 | estimated |
| M3 | 1.07 | estimated |
| M4 | 1 | measured (the baseline) |
| M4 Pro / M4 Max | 1.23–1.47 / 1.65 | estimated |
| M5 / M5 Pro | 1.04 / 1.42 | estimated |
| M6 | 0.89 | estimated |

`estimate` says for each row which it used. **The estimates are not measurements.** They are the points per watt of Notebookcheck's single-core Cinebench, whole machine with an external display: [M1 to M3](https://www.notebookcheck.net/Apple-M3-SoC-analyzed-Increased-performance-and-improved-efficiency.766789.0.html) in R23, [M3 to M5](https://www.notebookcheck.net/Analysis-of-the-Apple-M5-SoC-Apple-silicon-extends-its-lead-over-AMD-Intel-and-Qualcomm.1144213.0.html) and [M6](https://www.notebookcheck.net/Apple-M6-SoC-Analysis-Apple-s-2-nm-chip-crushes-AMD-Intel-Qualcomm.1404057.0.html) in 2024, joined at the M3. Three limits:

- They are of performance cores at full speed. Pulse works mostly in short bursts and on efficiency cores, for which no such list was found.
- The rest of the machine is in them, which makes the Pro and Max look worse than their cores are.
- Sources disagree: by the power of the chip alone, Notebookcheck has the M1 [better than the M2 by 37%](https://www.notebookcheck.net/Apple-M2-SoC-Analysis-Worse-CPU-efficiency-compared-to-the-M1.637834.0.html), not about equal.

So take an estimate for another chip as good to a factor of two. No figure was found for the other chips (M1 Max and Ultra, M2 Max and Ultra, M3 Pro and up, M5 Max, M6 Pro and up). **A run of [the power test](#the-power-test) on such a Mac, or on one with an estimate, is worth asking for.**

## The power test

**Settings → About → Power test** is how somebody else helps: no source, no build. It takes about 40 seconds, shows the chip's factor, and offers **Copy result** and, where the figure is usable, **Report on GitHub**, which opens an issue form ([`5-power.yml`](../.github/ISSUE_TEMPLATE/5-power.yml)) with the title and result filled in. Pulse sends nothing; the person submits it.

The button runs `Pulse --power-test` (`PowerTest`) from the app's own executable as a separate process, so the running app's work is not in the figures. The mode is dispatched before anything else starts, reads no setting, credential or usage record, and prints one JSON report. Cancel, closing the Settings window and quitting Pulse each end it. It also runs from a terminal:

```bash
/Applications/Pulse.app/Contents/MacOS/Pulse --power-test
```

**Workload 1.** Reading a made-up 400-row JSON reply and drawing thirty circles into a bitmap, repeated. The same binary for everybody. Change `PowerTest.workload` with any change to the work or the timing: figures compare only within one number.

**The two costs** are read directly, without a fit: `ri_penergy_nj` and `ri_pinstructions` are the performance cores' part of the totals. Five rounds of each kind alternate:

- **P:** user-interactive threads that never rest, one for each performance core, 2 s after a 0.3 s lead-in. They hold those cores at the clock they have with all of them busy. A single thread ran at a clock that depended on the rest of the Mac, and its cost moved between 0.215 and 0.26 between runs.
- **E:** one background thread, 4 s after the same lead-in. It runs on efficiency cores alone, at a clock macOS chooses (1.5 to 2.0 GHz on the M4), which is why this cost moves more than the other.

A P round with under 80% of its instructions on performance cores, or an E round with over 10%, is discarded and repeated, at most four more of a kind. Each cost is the middle round. Bursts with pauses were tried and not used: macOS moved them between the two kinds of core, and the performance cost moved between 0.11 and 0.19 with the clock.

**The factor** is each cost over the M4's from the same workload, weighted by what the two cost Pulse on an M4 (the formula above: 0.06 and 0.19, half the instructions on each kind): `(0.06 × E/E₄ + 0.19 × P/P₄) / 0.25`. The test's performance cost is higher than the formula's 0.19, because its rounds run at full clock and Pulse's short bursts do not; only the ratio between chips is used.

**The M4 reads** 0.043 (E) and 0.224 (P) mJ per million instructions (`PowerTest.m4`), from the bundled app on the Mac mini M4, macOS 27.3.1, 2027-01-02, with that Mac in ordinary use. Between runs the middle rounds were P 0.222 to 0.227 (nine runs) and E 0.039 to 0.050 (twenty-one), and the factor of those nine runs, 0.98 to 1.03.

The P rounds draw about 20 W for 2 s each on an M4, and more on a chip with more performance cores.

Where there is no figure, it says so instead of printing one: an Intel Mac, the Intel build under Rosetta, a virtual machine, a counter that stays at zero, or a kind of core that never got its five rounds. A figure is shown but marked as not usable on battery, in Low Power or High Power Mode, on a Mac over 25% busy, under thermal pressure, or when the middle three rounds of a kind differ by more than 15%. The report holds no user name, host name, serial number, path or account data.

On a chip whose core levels are not called Performance and Efficiency (M5 Pro and Max have "Super" and "Performance"), which of them macOS counts as performance cores has not been checked. The report says so.

### Putting a measured factor in the table

1. Take only a report marked usable, of the current workload number. Two runs on that Mac should agree within about 10%; with reports from several Macs of one chip, take the middle one.
2. In `Scripts/power.py`, set the chip's entry in `CHIPS` to `(factor, factor)` and add its name to `MEASURED`.
3. In the table above, change its row to "measured", with the date and a link to the issue.

With a new workload number, read `PowerTest.m4` again on the M4 first.

### GitHub's runners cannot do it

From documentation and source; no workflow was run.

- GitHub's arm64 macOS runners are virtual machines: `macos-latest`, `macos-15` and `macos-26` are [an M1 with 3 cores](https://docs.github.com/en/actions/reference/runners/github-hosted-runners), and the paid `-xlarge` ones an M2 with 5 cores ([larger runners](https://docs.github.com/en/actions/reference/runners/larger-runners); [called M2 Pro](https://docs.github.com/en/billing/reference/actions-runner-pricing) on the price list). Both docs name limits of Apple's Virtualization framework.
- The macOS kernel's published configuration leaves out energy and instruction counting when it is built for a virtual machine: [`MASTER.arm64`](https://github.com/apple-oss-distributions/xnu/blob/main/config/MASTER.arm64) empties `CPU_COUNTERS_BASE`, which holds `config_pervasive_energy` and `config_pervasive_cpi`, when `SOC_IS_VIRTUALIZED`. [`recount.md`](https://github.com/apple-oss-distributions/xnu/blob/main/doc/observability/recount.md) says the same of instructions and cycles. So `proc_pid_rusage` should give zero for both.
- Not verified: that a runner's guest uses that build of the kernel, and that the newest macOS still does as the published source says.

`--power-test` refuses a virtual machine before measuring, and even a counter that moved would not give a chip's figure: the guest does not choose the physical cores or their clock.

## How much is too much

A 13-inch MacBook Air M4 has 53.8 Wh and browses for 15 hours ([Apple](https://support.apple.com/en-us/122209)), so it draws about 3.6 W: **36 mW is 1% of its battery life.** As a guide, not a limit the script enforces:

- A feature that is on by default stays within a few milliwatts.
- One that is off by default may cost more, and its PR says how much.
- Nothing runs while nobody can see it: folded, covered, or the screen asleep.

## When a run is still needed

The formula covers a changed interval and another chip. It does not know what new code costs each time: that takes one run, or an estimate from similar work, marked as one. An animation has no interval to put in, and is always measured.
