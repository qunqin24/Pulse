# Token spend and Token activity

Token spend adds up the work your AI tools have recorded on this Mac, by day, model, agent and project, and estimates what it would cost at API prices. Token activity shows the last twelve months day by day.

## Switch it on

Reading is off by default.

1. Open Settings → **Token spend**.
2. Turn on **Read local usage records**.

The first read of a long history can take a minute or two. **Rescan** reads again. Turning the switch off stops reading.

![Total, tokens by kind and the daily pattern](../../images/spend.webp)

## What is read

Pulse knows the local logs, databases and exports of 54 tools, including Claude Code, Codex, Gemini CLI, Cline, Roo Code, OpenClaw and GitHub Copilot. The files are read on this Mac and are not sent anywhere. Most of these formats have been implemented from their descriptions and have not been checked against the live tool, so treat unfamiliar figures with care.

A few tools, among them Grok Build (formerly Cursor), Trae and Warp, leave no log Pulse can read on their own. They appear only when another tool has exported one.

Only work recorded on this Mac is counted. Work you did on another computer is missing. Pulse keeps what it has already read, even after a tool deletes its old files.

## Choose a span

**Span** offers today, the last 7, 30 or 90 days, this month, last month, this year, all time and **Custom range**. The first choice is the last 7 days, and Pulse remembers yours.

The page then breaks the total down by kind of token, day, hour, month, agent, model, project and session. Select a model to see its detail.

## Token activity

Under the total, **Token activity** covers the last twelve months whatever span is chosen, as **Daily** squares, **Weekly** bars or a **Cumulative** line. Days before your first record are left unfilled rather than shown as quiet days.

## How money is estimated

Pulse multiplies recorded tokens by published API prices, mainly from [models.dev](https://models.dev).

> The amounts are estimates. They are not your bill, and they are not what a subscription charges you.

A model with no published price keeps its token count and gets no amount. A total that includes such a model is marked **Partial estimate**, and an amount that cannot be worked out reads **Estimate unavailable**.

You can set a price yourself. Open the model, then under **Price** click **Set a price…** and enter the rates per million tokens. **Restore default** removes them.

## Currency

Settings → **General** → **Currency** → **Show estimates in** offers US dollars, yuan, Hong Kong dollars, New Taiwan dollars, yen, won and roubles. Other than for dollars, Pulse fetches the day's rate from [ExchangeRate-API](https://www.exchangerate-api.com); you can type your own under **Exchange rate**. Until a rate is available, estimates stay in dollars. Balances and charges that a service reports keep their own currency.

## Where else these figures appear

With reading on, account cards and the menu's account tabs can show this Mac's recent use, and you can make [usage recaps](recap.md).
