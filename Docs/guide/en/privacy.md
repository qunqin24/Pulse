# Privacy

Pulse has no account and no server that collects your usage. Your Mac connects to each service with your own login.

## Connections Pulse makes

| Destination | Why |
| --- | --- |
| The services you use | To read your limits, with your own login |
| Their public status pages | To show service status and, if on, report outages |
| [models.dev](https://models.dev) | For public model prices |
| [ExchangeRate-API](https://www.exchangerate-api.com) | For exchange rates, only if you choose a currency other than the US dollar |
| GitHub | To check for and download updates, and for the developer's note after one |
| `update.qunqin.org` | The developer's mirror for updates, used only when GitHub cannot be reached |

Signing in connects you to that service's sign-in pages. Requests to services, status pages, models.dev and the exchange rate follow the **Proxy** setting. Update checks follow macOS's proxy settings.

[Window starter](window-starter.md), if you switch it on, sends a message through the service's own command-line tool. [Extensions](extensions.md) are programs you add; where they connect is up to them.

## What is read on this Mac

- Logins that your tools have saved, such as those of Claude Code and Codex, for the services you switch on.
- Browser cookies or site storage, when you ask Pulse to read a session or choose a service that uses it.
- Local usage records, to count tokens, only as described under [Token spend](token-spend.md). These records can contain conversation text. Processing stays on this Mac.

A service that is off is not read.

## What is stored

Pulse keeps its files in `~/Library/Application Support/Pulse`.

| What | How it is protected |
| --- | --- |
| Keys you paste and browser sessions you read | Encrypted, readable only by your user account |
| Sign-ins made through Pulse | Encrypted, readable only by your user account |
| Last readings, usage history and caches | Ordinary files on this Mac |
| Settings, including server addresses | macOS preferences |

The encryption key is derived from this Mac rather than stored. It protects the files against being copied elsewhere, not against software running as you.

## What never leaves this Mac

- Your usage records and the conversations in them.
- Server replies shown in Connection diagnostics. They are held in memory until the next check.
- Recap images, unless you save or share them yourself.

A key or login is sent only to the service it belongs to, or to the address you entered for your own server.

## Remove your data

**Remove account** deletes an added account's login or key. To remove everything, quit Pulse, delete the app and delete the folder above. If you connected Claude Code's status line, disconnect it in Settings first.
