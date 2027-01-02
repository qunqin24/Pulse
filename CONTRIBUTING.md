# Contributing

Pulse is a macOS menu-bar app. There is no linter; there is a test target (`swift test`) covering rules, cache reconciliation and provider fixtures — see [Docs/testing.md](Docs/testing.md) for what it does and does not reach. Review is human plus whatever the author ran. This file is for people changing the repo; [CLAUDE.md](CLAUDE.md) is the short AI entry.

## Workflow

1. All contributions can be submitted directly as a pull request, including new features and major refactors. No issue or prior approval is required before implementation or submission. See [Pull requests](#pull-requests).
2. Read the **topic doc** for the area you are changing ([Docs/README.md](Docs/README.md)). If the change is about *why* something is the way it is, also read the linked decision.
3. Change code and the **authoritative topic doc in the same patch**. Do not leave CLAUDE.md as a second source of truth, and do not grow it with new architecture.
4. Run the verification that area needs ([Docs/development.md](Docs/development.md), [Docs/build-from-source.md](Docs/build-from-source.md)). At minimum, a Swift 6 warning-clean build if you touched Swift, and `./Scripts/check-localization.sh` if you touched user-visible strings.
5. Do not claim a behaviour is verified unless you used a method that can actually see it. See evidence levels below.

Provider routes, auth, cookies, and extra-account login belong in [Docs/providers/README.md](Docs/providers/README.md), not in UI or architecture docs.

## Issues

An issue's title says what it is about, after the template's prefix. `.github/workflows/issue-gate.yml` closes one whose title is only the prefix (`[Bug]`, `[Question]`…): the forms prefill it and cannot require anything after it. Maintainers are exempt.

## Pull requests

Focused contributions are welcome. Discussion in an issue is optional; you can describe the problem and proposed solution in the PR itself.

- **All contributions may be submitted directly**, including bug fixes, documentation, translations, new features and major refactors. No issue, label or prior approval is required before implementation or submission.
- **Link an existing issue if there is one** (for example, `Closes #123`). An issue is optional.
- **Aim for at most two open PRs per person.** If you have more, consider waiting for existing reviews before opening another. This is review guidance, not an automatic closure rule.
- **Show the problem and the evidence for a bug fix.** Describe what happened and what should happen. A small fix found while reading code is welcome with a reproducible example or a regression test that fails before the fix and passes after it. State whether the evidence comes from real use or a synthetic test; UI and input claims still need the appropriate evidence described below.
- **One PR does one thing.** Do not carry another PR's commits, and do not bundle a refactor with a fix.
- **State the AI assistance in every PR.** Fill in the template's “AI assistance” section: the harness (the tool the model ran in, such as Claude Code, Codex CLI or Cursor), the exact model with its version, and what they were used for. List all of them if you used several, and write “None” if you used no AI. This applies to maintainers too, and to PRs opened by an agent, which must name its own harness and model. The statement belongs in the PR description; commit messages need no attribution lines. You remain responsible for everything in the PR.
- **State what it costs to keep running**, when the change repeats something (a timer, a poll, an animation, a shorter interval): the figures of `Scripts/power.py`, before and after ([Docs/power.md](Docs/power.md)).
- **Screenshots for the review go in the PR description**, not in the repository (the pictures the docs use sit in `Docs/images/`).

`.github/workflows/pr-gate.yml` posts a reminder when a new PR does not name its harness and model, or when an outside contributor has more than two open PRs. It leaves the PR open and does not require an issue link or prior approval. Bots are exempt from both reminders, and maintainers from the second. All PRs still receive human review.

## Authoritative docs vs this file

| Kind | Where it lives | When to update |
|---|---|---|
| Nonnegotiable constraints for agents | [CLAUDE.md](CLAUDE.md) — keep short | Only when a constraint is new or wrong |
| How it works *now* | Topic docs under `Docs/` | Same patch as the code |
| Why / what failed / measured once | [Docs/decisions/](Docs/decisions/README.md) | When the *reason* changes, or a new lesson is worth keeping |
| Human process | This file | When the process changes |
| User-facing product copy | [README.md](README.md) with its [zh-CN](README.zh-CN.md) / [zh-Hant](README.zh-Hant.md) / [ja](README.ja.md) / [ko](README.ko.md) / [ru](README.ru.md) translations | Keep all six in parity |

`Docs/` is the capitalized directory. Do not add a second `docs/` tree.

## Current facts vs decisions

**Current facts** are things that must stay true of *this* tree (provider count, timer shape, which accounts can be added). They belong in the topic doc, and a one-line reminder may sit at the bottom of CLAUDE.md. If the code disagrees with the doc, the code wins until the doc is fixed — verify, then patch both.

**Decisions** are historical: why a rule exists, what shipped broken, numbers measured on one machine. They are **not** newly verified by being copied forward. Phrase them as “measured then,” not “is still.” Link them from the current doc; do not duplicate the full story in both places.

When a current fact changes (for example a fifteenth provider), update the topic doc and CLAUDE’s facts line. Do not rewrite the decision unless the *reason* changed.

## Evidence levels

State which you used. Do not promote a lower level to a higher one in prose.

| Level | Means | Not enough for |
|---|---|---|
| **Code** | Read or compiled this tree | Real pointer / glass / Gatekeeper behaviour |
| **Historical** | Written in an old CLAUDE note or decision; not re-run | Claiming the measurement still holds |
| **Local probe** | `hitTest`, synthesised `NSEvent`, unit-style geometry asserts | Whether a real click arrives (those probes have lied here) |
| **Real input** | A person pressed, dragged, or launched the bundled app | — |

If a symptom survived every local probe, say so and stop. Do not invent a fourth probe that agrees with the first three. [Docs/ui/input.md](Docs/ui/input.md) and [Docs/decisions/liquid-glass.md](Docs/decisions/liquid-glass.md) exist because that happened.

## Docs review checklist

Before merging a docs-or-behaviour change:

- [ ] The topic doc, not CLAUDE.md, is the source of truth for the behaviour.
- [ ] A linked decision holds why/history; the topic doc does not retell the whole failure.
- [ ] Provider/auth/cookie detail is only in `Docs/providers/` (or a provider investigation note it points at).
- [ ] Current facts (counts, intervals, which accounts are multi) match the code you just read.
- [ ] Historical measurements are labelled historical.
- [ ] README and its zh-CN / zh-Hant / ja / ko translations still match if you touched user-facing claims.
- [ ] Links from CLAUDE.md’s 「按任务查阅」 table still resolve.
- [ ] You did not add build or shipping instructions that contradict [Docs/build-from-source.md](Docs/build-from-source.md) / [Docs/releasing.md](Docs/releasing.md).

## Answering an issue

**Reply in the language it was reported in, and keep it to what was asked.**
The interface (six languages), the READMEs and the issue templates (five)
are translated because they are read by everybody; a reply is read by one person, and
translating it for them is noise. Nothing in this repo asks for bilingual
comments — that was inferred once from the rest of the project and it was wrong.

Length follows the same rule. A reporter who diagnosed the bug themselves does
not need it explained back to them: "fixed in x.y.z, thanks" is the whole reply.
Save the full account — cause, what changed, what it is tested against — for
the commit message and the topic doc, which are where somebody goes looking for
it later. A draft written before the fix shipped is not the reply to send after
it shipped; write the short one instead of trimming the long one.

## Code of the house (short)

- Do not strip `#Preview` to get a green `swift build`.
- Do not treat remaining Swift 6 warnings as noise.
- Do not resize the panel window while a details card opens.
- Do not reintroduce SwiftUI `.onHover` or exit-event closes on the panel.
- Do not invent a usage percentage the provider did not report.
- Layout constants are budgets (`PanelMetrics` computed `var`, never `static let`).
