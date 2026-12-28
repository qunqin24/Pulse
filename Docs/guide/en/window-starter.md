# Window starter

The window starter sends a short message to Claude Code or Codex after a limit resets, so that the next usage window starts counting down at once. It is off by default.

## Read this first

> This is not a feature of Anthropic or OpenAI. Starting windows automatically may be treated as getting around usage limits, and your account could be restricted or suspended. Pulse is not responsible for what happens to your account.

It is the only feature in which Pulse sends anything on your behalf. Everything else only reads.

## What it does

Some windows start counting at your first message after a reset, not at the reset itself. If you come back hours later, the window starts only then. The window starter sends “hi” shortly after the reset.

| Account | Windows started | How the message is sent |
| --- | --- | --- |
| Claude Code | The five-hour window | Through the `claude` command-line tool, to Haiku |
| Codex | The five-hour and weekly windows | Through `codex`, to the cheapest model it lists |

The message uses a small part of your allowance. No conversation is saved. It works only for the first account of each service, which is the one the command-line tool is signed in to. That tool must be installed and signed in.

## Switch it on

1. Open Claude Code or Codex in Settings and make sure **Show in panel** is on.
2. Under **Start windows automatically**, turn on **Start a new window**.
3. Read the warning. To continue, click **I understand the risk, turn it on**.

**Only between** limits the hours, shared by both services; the default is 07:00 to 23:00. A start that falls outside them waits until they begin. Equal start and end times allow the whole day.

## When it sends

- About a minute after a reset that Pulse has seen coming.
- When a window is not counting down.

Pulse must be running.

## If it fails

**Last started** shows when Pulse last tried and why it did not go through: the tool was not found, it did not go through, or it did not answer in time. You get one notification, and Pulse does not try again until a later reset. Check that the tool works in Terminal, then turn the switch off and on again to allow another attempt.

## Switch it off

Turn off **Start a new window**. Messages still waiting are cancelled. A message already being sent may still arrive.
