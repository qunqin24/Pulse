# Reported figures; the estimate is labelled

**Status:** still in force. **Evidence:** product rule (code); activity/ledger/burn-rate numbers historical, one machine.

Pulse computes a usage percentage only where it says on screen that it did — three labelled exceptions today, each drawing **nothing** rather than a zero when its inputs are missing ([../providers/command-code.md](../providers/command-code.md), [../providers/deepseek.md](../providers/deepseek.md)). Otherwise it does not. Token budgets behind these limits are not published. A guess presented as a fact is worse than “not reported.” Shared `Unavailability` copy originally said “Codex” for every provider.

`windowSeconds > 0` is not “the provider stated a length.” Sort keys (rolling weeks, 30-day stand-ins for 28–31 day cycles) would drive the window clock and burn rate if that were the test. `reportsLength` exists because of that. `UsageDetailCard.resetText` once fell back to `lengthText` when `resetsAt` was nil and printed “7 days” for a length nobody reported.

Countdown: `usedFraction ?? 0` inverted into a **full green ring** for “100% left” when there was no reading (historical: 720/720 points coloured). A spent limit counting down drew **no** arc. Card said “Used” whichever way the rail counted.

## Activity is not mtime

A short “recently written” window stops the spinner mid-tool; a long one spins after the turn is dead. Interrupt `[Request interrupted by user]` as an ordinary prompt spun for the whole grace. So did a command Claude Code runs itself (`/compact`, `/autocompact`, `!ls`): its output is a `system` record with subtype `local_command`, or a user record starting `<local-command-stdout>` or `<bash-stdout>`, and both end the turn, as does a compaction's summary (`isCompactSummary`); the `<command-name>` record before them does not, since a skill's slash command looks the same and the model answers it (2026-12-04). Assistant records with no `stop_reason` were mostly subagents (`isSidechain`); treating them as the live turn was wrong.

Historical: 3,110 turns / 2,783 tool calls — waiting for the model median 7s, 99% inside 70s (grace 90s); waiting for a tool median 2s, writes nothing for as long as a build, 15 min extreme (grace 5 min). File mtime stays fresh from bookkeeping; grace runs from the record timestamp.

## Discovery is not a walk per sample

The first release walked every root on every two-second sample: only metadata is read, measured then at about 2 ms across both trees on a machine holding a few hundred megabytes of transcripts, which made the timer "slow enough to be free".

Historical, one machine (M2 Max, 2026-11-28): `~/.claude/projects` at 13,071 files in 4,122 folders and `~/.codex/sessions` at 1,184 files made one walk cost 0.2–0.3 s of CPU. Pulse 1.12.8 sat at 20–26% CPU while the panel was shown and 0.0–0.2% with it hidden, and `sample` put the time under `AgentActivity.transcripts` (`NSURLDirectoryEnumerator`: `open`, `getattrlistbulk`). A standalone copy of the walk, run for 180 s against those folders, used 11.7% of a core; the same discovery driven by FSEvents with a full walk every 60 s used 0.44%, and 1.1% while three files took ten writes a second each. Pulse's own reader, debug build, polled every 2 s for about two minutes from a test probe with both versions running at once: walking every sample used 9.7% of a core, this discovery 0.28%, and both saw the same four changes to Claude Code's `lastWrite`. In the standalone copy the two found the same files, and with events deliberately dropped the periodic walk found the missed file at the next pass. The walk stays as the source of truth; FSEvents only says which files to look at in between.

## Ledger and burn rate

Codex per-turn `last_token_usage` summed ~6% high on one long session vs differencing the running total. Independent arithmetic check (historical): $235.52 / 413,932,186 tokens, agreed to the cent.

Trailing burn-rate samples vs cumulative: on one bursty five-hour window the trailing estimate ranged over a factor of **24**, cumulative 9–13. Trailing needed storage, sampling, reset detection. Pace as a number (“8% in reserve” under “20% used”) was read as *8% left*. Usage burstiness (historical, three days of transcripts): 3% of five-minute slots had any activity; busiest six times the median. Anything that reads as precise is wrong.

Estimate withheld under 5% used (whole-number percentages swing a 2% figure by half), logs starting after the window, model-scoped windows (a 2%-used Fable window priced at ten thousand dollars because the money had gone through Opus).

Current rules: [../refresh-and-data.md](../refresh-and-data.md).
