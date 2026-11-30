# Set up SiliconFlow in Pulse

Pulse shows the balance of your SiliconFlow account on the international platform (siliconflow.com), in US dollars. SiliconFlow reports a balance and no allowance, so the balance is the reading. Any ring is Pulse's own estimate, not a figure SiliconFlow reported: **Ring measures** on the account's pane picks what it measures — **Since top-up** (the default), **My budget**, or **Balance only** for no ring.

## China accounts (siliconflow.cn)

This provider reads the international platform only. For an account on the China platform (硅基流动, siliconflow.cn), use **SiliconFlow (China)** instead: SiliconFlow stopped the API that reported the China balance on 14 August 2026 ([release notes](https://docs.siliconflow.cn/docs/release-notes/overview)), so that provider reads it from your signed-in console session. See [Set up SiliconFlow (China)](siliconflow-china.md). A key from cloud.siliconflow.cn will be refused here.

## What you need

A SiliconFlow account on the international platform and an API key from it.

## Steps

1. Sign in to [cloud.siliconflow.com](https://cloud.siliconflow.com) and create an API key.
2. In Pulse: **Settings → SiliconFlow**. Turn on **Show in panel**. Under **Connection**, paste the key (without a `Bearer ` prefix) into **API key** and click **Save**.
3. Within a few seconds the account shows its balance.

## If it doesn't work

| Pulse says | What to do |
|---|---|
| Add an API key in Settings. | Paste a key from cloud.siliconflow.com. |
| That key was refused. Check it in Settings. | The key is wrong, or it is from the China platform, which this provider does not read. Create a fresh key on cloud.siliconflow.com and paste it again, or use SiliconFlow (China) for a China account. |
| The service didn't respond. / Checking too often — easing off. / The service returned an error. | A temporary network or server problem. Wait a moment and try again. |
| Couldn't read the reply. | SiliconFlow sent something Pulse doesn't recognize. |

## What Pulse reads

Your key is stored encrypted on this Mac and sent only to SiliconFlow's international API (`api.siliconflow.com`) when Pulse checks your balance.
