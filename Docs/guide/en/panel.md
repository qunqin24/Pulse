# The floating panel

The floating panel is a narrow strip of rings that stays above your other windows without taking keyboard focus. This page covers where it sits, what it shows and how to change its appearance.

## Position and docking

Drag the panel by any part of it. Near a screen edge it docks to that edge. You can also pick a place under Settings → **Position and behaviour** → **Position**: **Left**, **Right**, **Top**, **Bottom**, **Free across** or **Free upright**.

- **Top** sits above the menu bar. On a Mac with a camera housing, the panel attaches to the housing and draws nothing while folded.
- **Bottom** sits level with the Dock, in the space beside it.
- With **Snap to screen edges** off, dragging only moves the panel.

To remove the panel and use only the menu bar, turn off **Show floating panel**, either in Settings or in the menu.

## Folding

**Hide until pointed at** is on by default. While docked, the panel shrinks to a thin line and opens when you point at it. The line takes a warning colour when a limit passes the warning level; **Alert colour when docked**, under **Rings and figures**, turns this off.

## Rings and figures

A ring measures one limit. To choose which, open the account in Settings and set **Ring shows**; **Highest usage** is the default. A small turning arc means a supported tool is working at that moment, or that Pulse is reading.

![Rings in several states](../../images/rings.png)

These settings are under Settings → **Rings and figures**:

| Setting | Effect |
| --- | --- |
| **Percentages at the side** | Shows the figure under each ring when docked left or right. |
| **Percentages across** | Shows figures when the panel lies across. |
| **Figures beside the rings** | Puts each figure beside its ring, when the panel is free across. |
| **Figure above the ring** | Swaps the figure and the ring. |
| **Show what's left** | Counts down the remaining share instead of up. |
| **Forecast** | Says on the card whether a limit will run out before it resets. |
| **Second limit inside the ring** | Adds an inner ring for the next-fullest limit. |
| **Time until reset** | Adds an outer arc for progress through the current window. |
| **Turn red at** | Sets where amber becomes red. |

A balance from a prepaid account is money, not a limit. Pulse shows it as an amount, and any ring around it is measured against a figure that **Ring measures** names on the account's page.

For Antigravity, **A ring for each model group** draws one ring per group of models.

## The card

Point at a ring to open its card. It lists each limit with a bar and its reset time. A reading that is not current says **As of** and its time.

To add more, open the account in Settings and use **Card contents**. What can be chosen depends on the service:

- The plan and the update time.
- **Forecast** and **Usage curve**, a graph of how a limit has moved.
- **Estimated value** and recent token use from this Mac's records, which need [Token spend](token-spend.md) reading switched on.
- For Claude Code, the week's usage by product and how long the prompt cache has left.
- For Codex, limit reset credits and the speed of the last step.

## Appearance

Settings → **Appearance** holds **Size**, **Spacing**, **Round ends**, **Progress bars** (**Continuous** or **Segmented**), **Panel colour** (**Black** or **Light**), **Liquid Glass** with its **Transparency**, and **Ring activity animation**. Liquid Glass needs macOS 26; older systems show a blurred surface. **Panel colour** is not available with Liquid Glass.

Each account also has **Ring colour**: **Automatic** colours by usage, **Custom** keeps a colour you choose. A spent limit keeps the spent colour.

## Robots

Turn on **Robot in the ring** on an account's page to replace the service's mark with a small robot that reacts to what the account is doing. Choose its figure, colour and material there.

## Full screen, screenshots and displays

The panel appears on every desktop.

- **Hide in full screen** is on by default.
- **Hide from screenshots** leaves the panel out of screenshot tools that support this. Recordings and screen sharing may still show it.
- **Follow the active display** moves the panel to the display the pointer is on.

## Menu and shortcuts

Right-click or Control-click the panel, or its folded line, to open a menu with **Settings…** and **Quit Pulse**. Under Settings → **General** → **Shortcuts** you can set global shortcuts for **Open settings** and **Show or hide the panel**. Neither is set until you set it, and a shortcut needs Command, Option or Control.
