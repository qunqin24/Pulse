# Set up Tripo in Pulse

Pulse shows the credits left on your Tripo API account, and the credits held for tasks still running. Tripo reports credits and no allowance, so there is no ring: the account shows the figure.

From 1 December 2026 the Tripo console also shows a dollar amount beside the credits. The API still reports credits, so Pulse shows credits.

## What you need

A Tripo API account and an API key.

## Steps

1. Open [API Keys](https://developers.tripo3d.ai/en/keys) in the Tripo console and click **Create Key**. The key is shown only once, so copy it then.
2. In Pulse: **Settings → Tripo**. Turn on **Show in panel**. Under **Connection**, paste the key (without a `Bearer ` prefix) into **API key** and click **Save**.
3. Within a few seconds the account shows its credits.

## If it doesn't work

| Pulse says | What to do |
|---|---|
| Add an API key in Settings. | Paste a key from the Tripo console. |
| That key was refused. Check it in Settings. | The key is wrong or was deleted. Create a fresh key and paste it again. |
| The service didn't respond. / Checking too often — easing off. / The service returned an error. | A temporary network or server problem. Wait a moment and try again. |
| Couldn't read the reply. | Tripo sent something Pulse doesn't recognize. |

## What Pulse reads

Your key is stored encrypted on this Mac and sent only to Tripo's API (`openapi.tripo3d.ai`) when Pulse checks your credits. Pulse never starts a task with it.
