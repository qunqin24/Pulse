# Services and accounts

Pulse reads each service the way that service itself works, using your own login or key. This page explains the kinds of connection, the permissions they need, and how to manage several accounts.

## Add a service

In Settings, the sidebar lists services that are on under **Enabled**, followed by **Subscriptions** and **API and pay-as-you-go**. Use **Search** to find one.

1. Select the service.
2. Turn on **Show in panel**.
3. Complete the **Connection** section: sign in, paste a key or read a browser session, as that service requires.

Each service has its own setup page, which **Setup help** also opens. Examples: [Claude Code](../../setup/claude-code.md), [Codex](../../setup/codex.md), [GitHub Copilot](../../setup/copilot.md), [DeepSeek](../../setup/deepseek.md), [New API](../../setup/newapi.md).

A service that is off is never read.

## Kinds of connection

| Kind | What you do | Examples |
| --- | --- | --- |
| Login already on this Mac | Sign in with the service's own app or command-line tool. | Claude Code, Codex, Grok, Kiro |
| Sign-in from Pulse | Click **Sign in…** and approve on the service's page. | GitHub Copilot, added accounts |
| Key | Paste it into **API key** and click **Save**. | DeepSeek, Kimi Code, OpenAI API |
| Browser session | Sign in on the website, then click **Read** beside **Read from browser**. | Ollama Cloud, Qoder, Perplexity |
| Your own server | Enter the **Server address** and a key. | sub2api, New API, LiteLLM |

Where a service offers more than one route, **Read usage from** chooses one. **Automatic** tries them in a fixed order and is the right choice for most people. A chosen route is used alone, and reports its own failure.

Keys and sign-ins that Pulse keeps are stored encrypted on this Mac.

## macOS permissions

| Permission | When it is asked |
| --- | --- |
| Keychain | When Pulse reads the Claude desktop app's session, the Claude Code login, a browser's cookies, or the Grok Build app's encrypted login. macOS shows the prompt. |
| Full Disk Access | When macOS refuses access to a browser's cookies. Turn it on in System Settings › Privacy & Security, then quit and reopen Pulse. |
| Notifications | When you switch on a notification. |

Reading a browser session may ask for the Keychain once for each browser. **Default browser** reads only your default browser; choose a browser from the list to read another.

Pulse is not signed with an Apple Developer certificate, so macOS may ask for these permissions again after an update. If Full Disk Access is already on and reading still fails, remove Pulse from the list and add it again.

## Several accounts

Claude Code, Codex, Grok and Grok Bot accept more than one account.

1. Open the service in Settings.
2. Under **Accounts**, click **Sign in…** beside **Add another account**.
3. Sign in on the page that opens. For some services you enter a code that Pulse shows.
4. Type a **Name** to tell the rings apart.

An added account is signed in separately from the command-line tool, so both keep reporting. **Remove account** forgets its login and takes it off the panel.

sub2api and New API also accept several deployments. Click **Add**, then give the new account its own address, key and name.

## Order and hiding

Turn off **Show in panel** to hide an account. To arrange the rings, open Settings → **Position and behaviour** and use **Order**. **Reset order** returns to the default, which is by name.

## Services at your own address

For sub2api, New API, LiteLLM and other self-hosted services, Pulse sends the key only to the address you enter. The address needs `https://`, unless the server is on your own network.

For a service Pulse does not support, you can write an [extension](extensions.md).
