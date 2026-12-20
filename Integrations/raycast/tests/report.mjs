import assert from "node:assert/strict";
import { test } from "node:test";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { accountURL, age, parseReport, resetText, status, windowName } from "../src/report.ts";

const generatedAt = "2026-09-10T10:00:00Z";
const weeklyWindow = { id: "w", kind: "weekly", usedPercent: 99, exhausted: false, estimated: false };
const account = {
  id: "claudeCode#work", provider: "claudeCode", name: "Claude Code", label: "Work",
  observedAt: generatedAt, ageSeconds: 0,
  headline: { windowId: weeklyWindow.id, usedPercent: 99, exhausted: false },
  windows: [weeklyWindow],
};

test("missing readings and balance-only accounts never turn into zero percent", () => {
  assert.equal(status({ ...account, headline: undefined, windows: [] }), "No reading");
  assert.equal(status({ ...account, headline: undefined, windows: [], creditBalance: "¥9.40" }), "¥9.40");
  assert.equal(status(account), "99% used");
  assert.equal(status({ ...account, windows: [{ ...account.windows[0], estimated: true }] }), "≈99% used");
});

test("age is measured from the observation, not frozen at JSON generation", () => {
  assert.equal(age(account, Date.parse(generatedAt) + 3600_000), "Read 1h ago");
  assert.equal(age({ ...account, observedAt: undefined }), "No dated reading");
  assert.match(resetText(generatedAt, Date.parse(generatedAt) + 1), /passed/);
});

test("deep links preserve the full added-account id", () => {
  assert.equal(accountURL(account.id), "pulse://account/claudeCode%23work");
});

test("window names prefer the extension's own label, then cover daily and credit pools", () => {
  const labelled = { ...weeklyWindow, kind: "other:0", label: "Monthly requests", scope: "Team" };
  assert.equal(windowName(labelled), "Monthly requests");
  assert.equal(windowName({ ...labelled, label: "   " }), "Other limit · Team");

  const named = [
    ["fiveHour", "5-hour limit"], ["daily", "Daily limit"], ["weekly", "Weekly limit"],
    ["monthly", "Monthly limit"], ["spend", "Spend limit"], ["balance", "Balance"],
    ["messages", "Message allowance"], ["topUp", "Top-up pack"],
    ["credits", "Credit allowance"], ["sharedCredits", "Team credits"],
    ["planCredits", "Plan credits"], ["dedicatedCredits", "Dedicated credits"],
    ["rewardCredits", "Reward credits"],
  ];
  for (const [kind, expected] of named) {
    assert.equal(windowName({ ...weeklyWindow, kind }), expected);
  }
  assert.equal(windowName({ ...weeklyWindow, kind: "daily", scope: "Team" }), "Daily limit · Team");
});

test("arbitrary other windows read as sensible hour or day limits", () => {
  assert.equal(windowName({ ...weeklyWindow, kind: "other:0" }), "Other limit");
  assert.equal(windowName({ ...weeklyWindow, kind: "other:5400" }), "90-minute limit");
  assert.equal(windowName({ ...weeklyWindow, kind: "other:45" }), "45-second limit");
  assert.equal(windowName({ ...weeklyWindow, kind: "constructor" }), "Other limit");
  assert.equal(windowName({ ...weeklyWindow, kind: "other:10800" }), "3-hour limit");
  assert.equal(windowName({ ...weeklyWindow, kind: "other:172800", scope: "Team" }), "2-day limit · Team");
  assert.equal(windowName({ ...weeklyWindow, kind: "other:soon" }), "Other limit");
  assert.equal(windowName({ ...weeklyWindow, kind: "mystery" }), "Other limit");
});

test("the consumer accepts additive fields and rejects malformed nested readings", () => {
  const json = { generatedAt, accounts: [account], future: true };
  assert.equal(parseReport(JSON.stringify(json)).accounts.length, 1);
  const labelled = { ...account, windows: [{ ...weeklyWindow, label: "Monthly requests" }] };
  assert.equal(parseReport(JSON.stringify({ generatedAt, accounts: [labelled] })).accounts[0].windows[0].label, "Monthly requests");
  assert.throws(() => parseReport(JSON.stringify({ generatedAt, accounts: [{ ...account, windows: [{ ...weeklyWindow, label: 5 }] }] })));
  assert.throws(() => parseReport(JSON.stringify({ generatedAt, accounts: [{ ...account, windows: [null] }] })));
  assert.throws(() => parseReport(JSON.stringify({ generatedAt, accounts: [{ ...account, headline: { usedPercent: "99" } }] })));
  assert.throws(() => parseReport("not-json"));
});

const script = fileURLToPath(new URL("../../pulse-status.sh", import.meta.url));
function shell(accounts, args = [], env = {}) {
  const result = spawnSync("/bin/bash", [script, "--stdin", ...args], {
    input: JSON.stringify({ generatedAt, accounts }), encoding: "utf8",
    env: { ...process.env, PULSE_ACCOUNT: "", PULSE_MAX_AGE: "1800", ...env },
  });
  assert.equal(result.status, 0, result.stderr);
  return result.stdout.trim();
}

test("shell integration handles gaps, estimates, stale readings and exact account selection", () => {
  const missing = { ...account, id: "codex", label: "Codex", headline: undefined, windows: [], observedAt: undefined, ageSeconds: undefined };
  assert.equal(shell([missing]), "Codex: — (no reading)");
  assert.equal(shell([{ ...missing, creditBalance: "¥9.40", observedAt: generatedAt, ageSeconds: 0 }]), "Codex: ¥9.40");
  assert.equal(shell([{ ...account, ageSeconds: 1800 }]), "Work: 99% used (old)");
  assert.equal(shell([{ ...account, windows: [{ ...account.windows[0], estimated: true }] }]), "Work: ≈99% used");
  assert.equal(shell([account, missing], [], { PULSE_ACCOUNT: account.id }), "Work: 99% used");
  assert.equal(shell([]), "Pulse —");
});

test("tmux labels cannot inject formatting or additional lines", () => {
  assert.equal(shell([{ ...account, label: "#[fg=red]\nwork" }], ["--tmux"]), "##[fg=red] work: 99% used");
});
