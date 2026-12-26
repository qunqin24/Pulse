# Writing an extension

An extension is a program of your own that reports one account's usage, which Pulse draws with its own ring and card. This page is the complete reference for schema 1.

Use an extension for something Pulse does not support, such as an API relay, your organisation's quota endpoint or a personal script. One extension is one account.

## Folder

```text
~/Library/Application Support/Pulse/Extensions/
  acme-quota/
    pulse-extension.json
    run
```

Each extension is a folder of its own, directly inside `Extensions`, holding a manifest named `pulse-extension.json` and a program. The program can be any executable file. Make it executable with `chmod +x run`.

**Manage extensions** in Settings shows the folder (**Show in Finder** creates it), lists what was found under **Found**, and lists unusable folders with the reason under **Couldn't be used**.

Pulse reads the folder when it starts and when that page opens. After adding or changing an extension, click **Look again**.

## Manifest

```json
{
  "schemaVersion": 1,
  "id": "acme-quota",
  "name": "Acme Quota",
  "executable": "run",
  "timeoutSeconds": 20,
  "icon": "icon.png"
}
```

| Field | Required | Rule |
| --- | --- | --- |
| `schemaVersion` | Yes | The number `1`. |
| `id` | Yes | 1–64 characters: lowercase letters, digits, `.`, `-`, `_`, starting with a letter or digit. Pulse stores the account's settings under it, so changing it makes a new account. If two folders use one id, the first by folder name is kept. |
| `name` | Yes | Shown on the card, in Settings and in notifications. Trimmed and cut to 60 characters. Not translated. |
| `executable` | Yes | A path relative to the folder. After links and `..` are resolved it must be an executable file inside the folder. |
| `timeoutSeconds` | No | Default 20, kept between 1 and 60. |
| `icon` | No | Relative path to a PNG inside the folder. |

Reading a manifest runs nothing.

### Icon

The icon replaces the puzzle-piece mark, in its original colours. It must be a single PNG image inside the folder, at most 256 KiB and 1–1024 pixels on each side. Remote addresses and absolute paths are not accepted. An unusable icon falls back to the puzzle-piece mark without disabling the extension. Click **Look again** after changing it.

## How Pulse runs the program

- Only after **Show in panel** is turned on for that extension. New extensions are off.
- On every refresh, and when its ring is clicked. Extensions run side by side.
- With no arguments, empty standard input, and the extension's folder as the working directory.

The program receives a small environment, not Pulse's own:

| Variable | Value |
| --- | --- |
| `HOME`, `USER`, `LOGNAME`, `TMPDIR`, `LANG`, `LC_ALL`, `LC_CTYPE`, `SHELL` | Passed through where set |
| Proxy variables | Those in effect, including a custom proxy; none with **No Proxy** |
| `PATH` | `/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin` |
| `PULSE_EXTENSION_ID` | The manifest's `id` |
| `PULSE_EXTENSION_SCHEMA` | `1` |

A token exported in your shell does not reach the program.

## Output

Print one JSON object to standard output and exit with status 0.

```json
{
  "schemaVersion": 1,
  "plan": "Team",
  "limits": [
    {
      "id": "monthly",
      "label": "Monthly requests",
      "usedPercent": 42.5,
      "resetsAt": "2027-01-01T00:00:00Z",
      "windowSeconds": 2592000
    },
    { "id": "tokens", "label": "Tokens", "used": 30000, "limit": 120000 }
  ],
  "balance": { "amount": 16.33, "currency": "USD" },
  "metrics": [
    {
      "id": "ttft",
      "label": "Time to first token",
      "value": 320,
      "unit": "ms",
      "history": [
        { "t": "2026-12-01T14:00:00+08:00", "v": 410 },
        { "t": "2026-12-01T15:00:00+08:00", "v": 320 }
      ]
    }
  ]
}
```

### Field reference

| Field | Required | Rule |
| --- | --- | --- |
| `schemaVersion` | Yes | `1`. |
| `status` | No | Default `"ok"`. See [When there is no reading](#when-there-is-no-reading). |
| `plan` | No | Plan name shown on the card, cut to 60 characters. |
| `limits` | No | A list, or `null`. Each usable entry is a row on the card. |
| `limits[].label` | Yes | The row's name, cut to 60 characters. |
| `limits[].id` | No | Recommended, and unique. A pinned ring is stored against it; without it the entry's position is used. A repeated id is drawn once. |
| `limits[].usedPercent` | One of the two forms | Share used, 0 or more. 100 and above counts as spent. |
| `limits[].used`, `limits[].limit` | One of the two forms | Numbers, `used` 0 or more and `limit` above 0. Ignored when `usedPercent` is present. |
| `limits[].resetsAt` | No | ISO 8601 time, with or without fractional seconds. |
| `limits[].windowSeconds` | No | Length of the window in whole seconds. With `resetsAt` it drives the time arc. Leave it out if unknown. |
| `balance` | No | Prepaid money left. |
| `balance.amount` | With `balance` | A JSON number. Negative is allowed. |
| `balance.currency` | With `balance` | A three-letter ISO 4217 code such as `USD`. |
| `metrics` | No | A list of figures that are not limits. |
| `metrics[].label` | Yes | Row name, cut to 60 characters. |
| `metrics[].value` | Yes | A finite JSON number. |
| `metrics[].id` | No | Without it the position is used. A repeated id is drawn once. |
| `metrics[].unit` | No | Shown after the figure, never converted, cut to 16 characters. |
| `metrics[].history` | No | A list of `{"t": time, "v": number}` in any order. One point per time is kept, and the newest 120 points. |

### Limits and balance

The fullest limit drives the ring unless one is pinned with **Ring shows**. Pulse does not invent figures: a limit without usable numbers, or an entry with a wrong type, is left out and the rest is still read. A balance without both an amount and a currency is left out. With neither a limit nor a balance, the card says “No limits reported.”

With a balance and no limits, the money is the reading, and the extension's page offers **Ring measures**: **Since top-up**, **Balance only** or **My budget**. A balance at or below zero does not mark the account spent. **Warn below** is offered once a balance has been reported.

### Metrics

At most four metrics are read, in your order. They appear on the card under the limits and balance, rounded to two decimal places (very small figures keep two significant digits). The first two that have at least two points at different times get a trend line. The extension's page lists every metric under **Metrics**, with each point readable on hover. Metrics never drive the ring, and do not count as a reading on their own.

### When there is no reading

Set `status` to one of these. Pulse shows its own wording; free text from the program is not shown.

| `status` | Shown |
| --- | --- |
| `signedOut` | The extension says its login has expired. |
| `unreachable` | The service didn't respond. |
| `rateLimited` | Checking too often — easing off. |
| `serverError` | The service returned an error. |
| `noLimits` | No limits reported. |

Any other status shows “Couldn't read the reply.”, as does output that is not this object.

## A working example

Save this as `run`, beside a manifest, and make it executable. It reads a key from its own file and reports the balance a relay returns from `GET /v1/usage`.

```sh
#!/bin/sh
key=$(cat "$HOME/.config/my-relay/key") || { echo '{"schemaVersion":1,"status":"signedOut"}'; exit 0; }
reply=$(curl -fsS -H "Authorization: Bearer $key" https://relay.example.com/v1/usage) \
  || { echo '{"schemaVersion":1,"status":"unreachable"}'; exit 0; }
echo "$reply" | /usr/bin/python3 -c '
import json, sys
r = json.load(sys.stdin)
left = r.get("remaining", r.get("balance"))
print(json.dumps({"schemaVersion": 1,
  "balance": {"amount": float(left), "currency": r.get("unit", "USD")}}))'
```

Change the address and field names to match your service. If your service counts points rather than money, report them as a limit with `used` and `limit`. `/usr/bin/python3` needs Apple's command line developer tools.

## Test and switch on

1. Run the program by hand from its folder. It should print the JSON object and exit 0.
2. In Settings, open **Manage extensions** and click **Look again**.
3. Open the extension's page and turn on **Show in panel**.

The page's **Extension** section shows the **Program**, its **Time limit** and its **ID**.

## Limits and errors

- A program still running at its time limit is stopped, and the card says it did not answer in time.
- Output beyond 256 KiB is discarded, so the reply cannot be read.
- A non-zero exit shows “The extension stopped with an error.” Standard error is not displayed.
- After a failed run the last good reading stays, marked as older.

## What Pulse does not hand over

Pulse reads no credential for an extension, stores none for it and passes none to it. The program manages its own login. It runs with your user account's access, so install only programs you trust.

An extension cannot draw its own interface or load code into Pulse. One program cannot report several accounts, and a metric cannot be shown on the ring.
