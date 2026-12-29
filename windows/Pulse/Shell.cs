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
    private readonly MessageWindow message;
    private readonly Shortcuts shortcuts;
    private Reach? reach;
    private readonly string? shots;
    /// <summary>Runs while a downloaded update waits for Pulse to be idle, as on the Mac.</summary>
    private readonly DispatcherTimer idle = new() { Interval = TimeSpan.FromSeconds(20) };
    private Picture? picture;
    private (string Language, string? Year, bool Begins) menu = ("", null, false);
    private bool posing;
    private bool taken;

    /// <summary>"off", "flat" or "fluffy" for every ring of the sample data, or null to leave them.</summary>
    public string? EveryRobot { get; set; }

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
        core.Utilities = figures => app.Dispatcher.BeginInvoke(new Action(() => rail?.Hear(figures)));
        settings = new SettingsLink(core, app.Dispatcher, SettingsFailed);
        panel = new Panel(core, settings.Open, settings.Setup) { StaysOpen = shots is not null };
        tray = new Forms.NotifyIcon { Text = "Pulse", Icon = Draw(Theme.TaskbarIsDark()) };
        tray.MouseClick += (_, click) =>
        {
            if (click.Button == Forms.MouseButtons.Left)
            {
                panel.Toggle();
            }
        };
        notices = new Notices(tray, recap =>
        {
            settings.Open();
            if (recap.Length > 0)
            {
                core.Recap(recap);
            }
        });
        message = new MessageWindow(core);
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
        idle.Tick += (_, _) =>
        {
            if (!Busy())
            {
                core.Idle();
            }
        };
        SystemEvents.UserPreferenceChanged += PreferenceChanged;
        SystemEvents.DisplaySettingsChanged += ScreensChanged;
    }

    public bool Start(string culture, bool clock24, int firstWeekday, bool demo)
    {
        try
        {
            if (core.Open(culture, clock24, firstWeekday, demo))
            {
                tray.Visible = true;
                // The pictures and the sample data ask nobody.
                if (!demo && shots is null)
                {
                    reach = new Reach(core.Refresh);
                }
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

    public void Follow(string link) => core.Follow(link);

    private void Show(Picture told)
    {
        if (taken)
        {
            // Nothing is drawn over the poses, which still ask for the newest reading.
            picture = told;
            return;
        }
        var first = picture is null;
        picture = told;
        if (first && EveryRobot is { } wanted)
        {
            foreach (var account in told.Accounts)
            {
                core.Set("robot", account.Id, wanted == "off" ? "off" : "on");
                if (wanted != "off")
                {
                    core.Set("robotMaterial", account.Id, wanted);
                }
            }
        }
        // The notification area allows 127 characters.
        tray.Text = told.Tooltip.Length <= 127 ? told.Tooltip : told.Tooltip[..127];
        var begins = told.Accounts.Count == 0;
        if (menu != (told.Language, told.Year?.Title, begins))
        {
            menu = (told.Language, told.Year?.Title, begins);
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
        // Starting a running timer again would put off its next tick.
        if (!told.InstallWaits)
        {
            idle.Stop();
        }
        else if (!idle.IsEnabled)
        {
            idle.Start();
        }
        panel.Tell(told);
        rail.Tell(told);
        shortcuts.Tell(told.Shortcuts);
        notices.Add(told.Notices);
        message.Tell(told);
        // The first-run window, or the offer of what a newer version brought. The core asks once a launch.
        if (told.Open == "setup")
        {
            settings.Setup();
        }
        else if (told.Open is not null)
        {
            settings.Open();
        }
        if (first && told.Accounts.Count == 0 && told.Open != "setup")
        {
            // Nothing is switched on yet, so there is something to do.
            panel.Open();
        }
    }

    /// <summary>Something a restart would cut off. The core sees to what only it knows.</summary>
    private bool Busy() =>
        settings.Running
        || message.IsOpen
        || panel.IsVisible
        || rail.Held
        || tray.ContextMenuStrip is { Visible: true }
        || Native.MouseButtonDown();

    private void ShowMenu(Picture told)
    {
        var menu = new Forms.ContextMenuStrip();
        if (told.Year is { } year)
        {
            menu.Items.Add(year.Title, null, (_, _) => settings.Play());
            menu.Items.Add(new Forms.ToolStripSeparator());
        }
        // Nothing on screen says why there is no rail, so the menu leads with the way back.
        if (told.Accounts.Count == 0)
        {
            menu.Items.Add(told.Label("Choose providers"), null, (_, _) => settings.Setup());
            menu.Items.Add(new Forms.ToolStripSeparator());
        }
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
        tray.Icon = Draw(Theme.TaskbarIsDark());
        old?.Dispose();
    }

    /// <summary>
    /// Pulse's mark in one colour, like Windows' own icons beside it and the Mac's menu bar item: the
    /// stroke of AppIcon/pulse-mark.svg, whose bounds are 302–762 × 194–830.
    /// </summary>
    private static Drawing.Icon Draw(bool dark)
    {
        var size = Native.TrayIconSize();
        using var bitmap = new Drawing.Bitmap(size, size);
        using (var drawing = Drawing.Graphics.FromImage(bitmap))
        {
            drawing.SmoothingMode = SmoothingMode.AntiAlias;
            drawing.PixelOffsetMode = PixelOffsetMode.HighQuality;
            drawing.TranslateTransform(size / 2f, size / 2f);
            var scale = size * 0.9f / 636;
            drawing.ScaleTransform(scale, scale);
            drawing.TranslateTransform(-532, -512);
            using var mark = new GraphicsPath();
            mark.AddLine(352, 780, 352, 244);
            mark.AddLine(352, 244, 562, 244);
            mark.AddArc(412, 244, 300, 300, -90, 180);
            mark.AddLine(562, 544, 530, 544);
            using var pen = new Drawing.Pen(dark ? Drawing.Color.White : Drawing.Color.Black, 100)
            {
                StartCap = LineCap.Round,
                EndCap = LineCap.Round,
                LineJoin = LineJoin.Round,
            };
            drawing.DrawPath(pen, mark);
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
        core.RobotsOnView(told.Ringed.Where(account => account.Robot).Select(account => account.Id), still: true, slow: false, scale: 2);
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
            panel.Pose(told with { Accounts = new() }, "", dark);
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
                    Size = 1, Spacing = 0.6, Round = true, Light = true, Segmented = false, LabelAbove = true, Clock = true,
                },
                Accounts = told.Accounts.ConvertAll(
                    account => account.Ring is null ? account : account with { Second = new Ring(0.3, "good", null), Clock = 0.4 }),
            };
            rail.Pose(changed, second, folder, "changed");
        }
        ShootTools(folder, () => ShootSplit(folder, () => ShootRest(folder, told)));
    }

    /// <summary>
    /// The rail with all five utilities, and each one's card. They are off by default, so they are switched
    /// on for these and off again.
    /// </summary>
    private void ShootTools(string folder, Action then)
    {
        var ids = new[] { "memory", "battery", "cpu", "gpu", "network" };
        foreach (var id in ids)
        {
            core.Choose($"tool.{id}", "on");
        }
        After(2, () =>
        {
            // Opening the first card starts the reading, with the list only it asks for.
            rail.Pose(picture!, "tool:memory", folder, "tools");
            After(3, () =>
            {
                var newest = picture!;
                foreach (var id in ids)
                {
                    rail.Pose(newest, $"tool:{id}", folder, "tools");
                }
                rail.Pose(newest with { Rail = newest.Rail with { Dock = "top", Across = 0.5 } }, "tool:network", folder, "tools-top");
                foreach (var id in ids)
                {
                    core.Choose($"tool.{id}", "off");
                }
                After(2, then);
            });
        });
    }

    /// <summary>
    /// Pictures of the rail that need an account no other picture has: Antigravity split into a ring
    /// for each model group, with its robots flat and then fluffy. It is switched off again afterwards,
    /// so that the other pictures are as before.
    /// </summary>
    private void ShootSplit(string folder, Action then)
    {
        const string id = "antigravity";
        core.Enable(id, true);
        core.Set("split", id, "on");
        core.Set("robot", id, "on");
        After(3, () =>
        {
            var split = picture!;
            core.RobotsOnView(split.Ringed.Where(account => account.Robot).Select(account => account.Id), still: true, slow: false, scale: 2);
            After(2, () =>
            {
                var rings = picture!;
                var group = rings.Ringed.First(account => account.Owner == id).Id;
                rail.Pose(rings, group, folder, "split");
                rail.Pose(
                    rings with { Rail = rings.Rail with { Dock = "top", Across = 0.5 } }, group, folder, "split-top");
                // The fur's meshes take a few seconds to build.
                core.Set("robotMaterial", id, "fluffy");
                After(8, () =>
                {
                    var fur = picture!;
                    rail.Pose(fur, group, folder, "fluffy");
                    rail.Pose(
                        fur with { Rail = fur.Rail with { Dock = "top", Across = 0.5 } }, group, folder, "fluffy-top");
                    core.Set("robotMaterial", id, "flat");
                    core.Enable(id, false);
                    After(2, then);
                });
            });
        });
    }

    private static void After(int seconds, Action done)
    {
        var wait = new DispatcherTimer { Interval = TimeSpan.FromSeconds(seconds) };
        wait.Tick += (_, _) =>
        {
            wait.Stop();
            done();
        };
        wait.Start();
    }

    private void ShootRest(string folder, Picture told)
    {
        message.Pose(told, folder);
        foreach (var dark in new[] { true, false })
        {
            using var icon = Draw(dark);
            using var bitmap = icon.ToBitmap();
            bitmap.Save(Path.Combine(folder, dark ? "tray-dark.png" : "tray-light.png"));
        }
        // The exit code says whether the settings pictures were taken, for the CI that runs this.
        settings.Shoot(folder, fine => app.Shutdown(fine ? 0 : 1));
    }

    public void Dispose()
    {
        SystemEvents.UserPreferenceChanged -= PreferenceChanged;
        SystemEvents.DisplaySettingsChanged -= ScreensChanged;
        reach?.Dispose();
        idle.Stop();
        rail.Stop();
        shortcuts.Dispose();
        core.Dispose();
        tray.Visible = false;
        tray.ContextMenuStrip?.Dispose();
        tray.Icon?.Dispose();
        tray.Dispose();
    }
}
