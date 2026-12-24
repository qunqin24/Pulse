using System;
using System.Drawing.Drawing2D;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Threading;
using Microsoft.Win32;
using Drawing = System.Drawing;
using Forms = System.Windows.Forms;

namespace Pulse;

/// <summary>The tray icon, and what joins it to the panel and the core.</summary>
internal sealed class Shell : IDisposable
{
    private readonly Application app;
    private readonly Core core;
    private readonly Panel panel;
    private readonly Rail rail;
    private readonly SettingsLink settings;
    private readonly Forms.NotifyIcon tray;
    private readonly Notices notices;
    private readonly Shortcuts shortcuts;
    private readonly string? shots;
    private Picture? picture;
    private string menuLanguage = "";
    private bool posing;
    private bool taken;

    public Shell(Application app, string? shots)
    {
        this.app = app;
        this.shots = shots;
        core = new Core((told, text) => app.Dispatcher.BeginInvoke(new Action(() =>
        {
            settings?.Tell(text);
            Show(told);
        })), detail => app.Dispatcher.BeginInvoke(new Action(() => settings?.Pass(detail))));
        core.Robot = frame => Robots.Hear(frame, app.Dispatcher);
        settings = new SettingsLink(core, app.Dispatcher, SettingsFailed);
        panel = new Panel(core, settings.Open) { StaysOpen = shots is not null };
        tray = new Forms.NotifyIcon { Text = "Pulse", Icon = Draw(null) };
        tray.MouseClick += (_, click) =>
        {
            if (click.Button == Forms.MouseButtons.Left)
            {
                panel.Toggle();
            }
        };
        notices = new Notices(tray, settings.Open);
        rail = new Rail(core, () => tray.ContextMenuStrip);
        shortcuts = new Shortcuts(core, id =>
        {
            if (id == "openSettings")
            {
                settings.Open();
            }
            else if (picture is { } told)
            {
                core.ShowRail(!told.Rail.Shown);
            }
        });
        SystemEvents.UserPreferenceChanged += PreferenceChanged;
        SystemEvents.DisplaySettingsChanged += ScreensChanged;
    }

    public bool Start(string culture, bool clock24, bool demo)
    {
        try
        {
            if (core.Open(culture, clock24, demo))
            {
                tray.Visible = true;
                // Looking through every font takes a moment, and only the settings need them.
                _ = Task.Run(() => core.Fonts(Parts.Fonts(culture)));
                return true;
            }
        }
        catch (Exception problem) when (problem is DllNotFoundException or EntryPointNotFoundException or BadImageFormatException)
        {
            // Said below. The words live in the core, so there are none to use here.
        }
        MessageBox.Show("Pulse can't start: pulse_shell.dll is missing or damaged.", "Pulse");
        return false;
    }

    public void Open() => panel.Open();

    private void Show(Picture told)
    {
        if (taken)
        {
            return;
        }
        var first = picture is null;
        picture = told;
        // The notification area allows 127 characters.
        tray.Text = told.Tooltip.Length <= 127 ? told.Tooltip : told.Tooltip[..127];
        ShowIcon();
        if (menuLanguage != told.Language)
        {
            menuLanguage = told.Language;
            ShowMenu(told);
        }
        if (shots is not null)
        {
            if (!told.Refreshing && !posing)
            {
                posing = true;
                PrepareShots(shots, told);
            }
            return;
        }
        panel.Tell(told);
        rail.Tell(told);
        shortcuts.Tell(told.Shortcuts);
        notices.Add(told.Notices);
        if (first && told.Accounts.Count == 0)
        {
            // Nothing is switched on yet, so there is something to do.
            panel.Open();
        }
    }

    private void ShowMenu(Picture told)
    {
        var menu = new Forms.ContextMenuStrip();
        menu.Items.Add(told.Label("Open Pulse"), null, (_, _) => panel.Open());
        menu.Items.Add(told.Label("Refresh"), null, (_, _) =>
        {
            core.Refresh();
            rail.GiveBackFocus();
        });
        menu.Items.Add(told.Label("Settings"), null, (_, _) => settings.Open());
        menu.Items.Add(new Forms.ToolStripSeparator());
        menu.Items.Add(told.Label("Quit Pulse"), null, (_, _) => app.Shutdown());
        menu.Closed += (_, closed) =>
        {
            if (closed.CloseReason != Forms.ToolStripDropDownCloseReason.ItemClicked)
            {
                rail.GiveBackFocus();
            }
        };
        var old = tray.ContextMenuStrip;
        tray.ContextMenuStrip = menu;
        old?.Dispose();
    }

    private void SettingsFailed()
    {
        if (picture is { } told)
        {
            MessageBox.Show(told.Label("Pulse couldn't open its settings window. Install Pulse again."), "Pulse");
        }
    }

    private void PreferenceChanged(object sender, UserPreferenceChangedEventArgs change) =>
        app.Dispatcher.BeginInvoke(new Action(() =>
        {
            ShowIcon();
            panel.ThemeChanged();
            rail.ThemeChanged();
        }));

    private void ScreensChanged(object? sender, EventArgs change) => app.Dispatcher.BeginInvoke(new Action(ShowIcon));

    private void ShowIcon()
    {
        var old = tray.Icon;
        tray.Icon = Draw(picture?.Tray);
        old?.Dispose();
    }

    /// <summary>A ring as full as the fullest limit; an empty one when nothing is reported.</summary>
    private static Drawing.Icon Draw(TrayReading? reading)
    {
        var dark = Theme.TaskbarIsDark();
        var size = Native.TrayIconSize();
        using var bitmap = new Drawing.Bitmap(size, size);
        using (var drawing = Drawing.Graphics.FromImage(bitmap))
        {
            drawing.SmoothingMode = SmoothingMode.AntiAlias;
            var thick = size * 0.2f;
            var ring = new Drawing.RectangleF(thick / 2 + 0.5f, thick / 2 + 0.5f, size - thick - 1, size - thick - 1);
            var ink = dark ? Drawing.Color.White : Drawing.Color.Black;
            using var track = new Drawing.Pen(Drawing.Color.FromArgb(reading is null ? 150 : 70, ink), thick);
            drawing.DrawEllipse(track, ring);
            if (reading is { Percent: > 0 })
            {
                var tone = Theme.ToneColor(reading.Tone, dark);
                using var fill = new Drawing.Pen(Drawing.Color.FromArgb(tone.R, tone.G, tone.B), thick);
                drawing.DrawArc(fill, ring, -90, 360f * Math.Min(reading.Percent, 100) / 100);
            }
        }
        var handle = bitmap.GetHicon();
        try
        {
            using var borrowed = Drawing.Icon.FromHandle(handle);
            return (Drawing.Icon)borrowed.Clone();
        }
        finally
        {
            DestroyIcon(handle);
        }
    }

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool DestroyIcon(IntPtr icon);

    /// <summary>The cards are complete a moment after they are asked for.</summary>
    private void PrepareShots(string folder, Picture told)
    {
        foreach (var account in told.Accounts)
        {
            core.Card(account.Id);
        }
        if (told.Accounts.Count > 1)
        {
            // Only the card opened last has its curve.
            core.Card(told.Accounts[1].Id);
        }
        // One still picture of every robot, for the pictures of the rail.
        core.RobotsOnView(told.Accounts.Where(account => account.Robot).Select(account => account.Id), still: true);
        var wait = new DispatcherTimer { Interval = TimeSpan.FromSeconds(4) };
        wait.Tick += (_, _) =>
        {
            wait.Stop();
            TakeShots(folder, picture ?? told);
        };
        wait.Start();
    }

    private void TakeShots(string folder, Picture told)
    {
        taken = true;
        Directory.CreateDirectory(folder);
        foreach (var dark in new[] { false, true })
        {
            var suffix = dark ? "dark" : "light";
            panel.Pose(told, "", dark);
            Parts.Save(panel, Path.Combine(folder, $"overview-{suffix}.png"));
            foreach (var account in told.Accounts)
            {
                panel.Pose(told, account.Id, dark);
                Parts.Save(panel, Path.Combine(folder, $"account-{account.Id.Replace('#', '-')}-{suffix}.png"));
            }
            panel.Pose(told with { Accounts = new(), Tray = null }, "", dark);
            Parts.Save(panel, Path.Combine(folder, $"empty-{suffix}.png"));
        }
        foreach (var account in told.Accounts)
        {
            rail.Pose(told, account.Id, folder, "right");
        }
        if (told.Accounts.Count > 1)
        {
            var second = told.Accounts[1].Id;
            Picture At(string dock, double across, bool beside = false) => told with
            {
                Rail = told.Rail with { Dock = dock, Across = across, Down = 0.2, FiguresAcross = true, FiguresBeside = beside },
            };
            rail.Pose(At("left", 0), second, folder, "left");
            rail.Pose(At("top", 0.5), second, folder, "top");
            rail.Pose(At("bottom", 0), second, folder, "bottom");
            rail.Pose(At("upright", 0.7), second, folder, "upright");
            rail.Pose(At("across", 0.5), second, folder, "across");
            rail.Pose(At("across", 0.5, true), second, folder, "beside");
            foreach (var dock in new[] { "right", "top" })
            {
                var collapsed = At(dock, 0.5);
                rail.Pose(
                    collapsed with { Rail = collapsed.Rail with { Collapses = true, Alert = "warning" } }, null, folder, $"collapsed-{dock}");
            }
            // Everything that can look otherwise, at once.
            var changed = told with
            {
                Rail = told.Rail with
                {
                    Size = 1.22, Spacing = 0.6, Round = true, Light = true, Segmented = false, LabelAbove = true, Clock = true,
                },
                Accounts = told.Accounts.ConvertAll(
                    account => account.Ring is null ? account : account with { Second = new Ring(0.3, "good", null), Clock = 0.4 }),
            };
            rail.Pose(changed, second, folder, "changed");
        }
        foreach (var (percent, tone) in new[] { (12, "good"), (63, "caution"), (86, "warning"), (100, "spent") })
        {
            using var icon = Draw(new TrayReading("", percent, tone));
            using var bitmap = icon.ToBitmap();
            bitmap.Save(Path.Combine(folder, $"tray-{percent}.png"));
        }
        // The exit code says whether the settings pictures were taken, for the CI that runs this.
        settings.Shoot(folder, fine => app.Shutdown(fine ? 0 : 1));
    }

    public void Dispose()
    {
        SystemEvents.UserPreferenceChanged -= PreferenceChanged;
        SystemEvents.DisplaySettingsChanged -= ScreensChanged;
        rail.Stop();
        shortcuts.Dispose();
        core.Dispose();
        tray.Visible = false;
        tray.ContextMenuStrip?.Dispose();
        tray.Icon?.Dispose();
        tray.Dispose();
    }
}
