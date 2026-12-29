# Set up omp pass in Pulse

Pulse shows the two limits of your omp pass (Core, Pro or Max): the 5-hour window and the weekly window, each as the percentage the service reports.

## What you need

An omp pass on your stencil.so account, and a personal API key.

## Steps

1. Sign in at [cloud.stencil.so](https://cloud.stencil.so/keys), open **Keys** and create a key. It starts with `sk-omp-`.
2. In Pulse: **Settings → omp pass**. Turn on **Show in panel**. Under **Connection**, paste the key into **API key** and click **Save**.
3. Within a few seconds the ring appears, and the account's pane lists both limits and when each resets.

Being signed in to `omp` in a terminal is not enough: Pulse doesn't read that login.

## If it doesn't work

| Pulse says | What to do |
|---|---|
| Add an API key in Settings. | Paste a key from cloud.stencil.so. |
| That key was refused. Check it in Settings. | Create a fresh key and paste it again. |
| The service didn't respond. / Checking too often — easing off. / The service returned an error. | A temporary network or server problem. Wait a moment and try again. |
| This account has no plan with usage limits. | The account has no omp pass, or it was canceled. |
| Couldn't read the reply. / No limits reported. | The service sent something Pulse doesn't recognize, or the account isn't metered. |

## What Pulse reads

Your key is stored encrypted on this Mac and sent only to Stencil Cloud (`cloud.stencil.so`) when Pulse checks your usage. With Token spend on, the account's history also counts what `omp` recorded on this Mac as used through the pass.
