# Set up Meshy in Pulse

Pulse shows the credits you can still spend on your Meshy API account. Meshy reports credits and no allowance, so there is no ring: the account shows the figure.

## What you need

A Meshy account and an API key.

## Steps

1. Open [API Keys](https://www.meshy.ai/developers/keys) on meshy.ai and create a key. The key is shown only once, so copy it then.
2. In Pulse: **Settings → Meshy**. Turn on **Show in panel**. Under **Connection**, paste the key (without a `Bearer ` prefix) into **API key** and click **Save**.
3. Within a few seconds the account shows its credits.

On a team with a shared credit pool, the figure is what your key can spend, which is lower than the pool when a member credit limit applies to you.

## If it doesn't work

| Pulse says | What to do |
|---|---|
| Add an API key in Settings. | Paste a key from meshy.ai. |
| That key was refused. Check it in Settings. | The key is wrong or was deleted. Create a fresh key and paste it again. |
| The service didn't respond. / Checking too often — easing off. / The service returned an error. | A temporary network or server problem. Wait a moment and try again. |
| Couldn't read the reply. | Meshy sent something Pulse doesn't recognize. |

## What Pulse reads

Your key is stored encrypted on this Mac and sent only to Meshy's API (`api.meshy.ai`) when Pulse checks your credits. Pulse never starts a task with it.
