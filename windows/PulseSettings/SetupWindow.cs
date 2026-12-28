using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Threading.Tasks;
using Microsoft.UI;
using Microsoft.UI.Composition.SystemBackdrops;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Windows.Graphics;
using Windows.System;

namespace Pulse.Settings;

/// <summary>
/// The first-run window, as the Mac's (ProviderSetupView.swift): which services to monitor, and then where
/// the panel is. It also offers the services a newer version brought. The core words and orders everything
/// (service/setup.rs), and nothing of a service is read before Done.
/// </summary>
internal sealed class SetupWindow
{
    private readonly Window window = new();
    private readonly Grid root = new();
    private readonly Action<object> send;
    private readonly List<(SetupRow Row, CheckBox Box)> boxes = new();
    private SetupView? view;

    /// <param name="send">Takes a command for the core.</param>
    /// <param name="shots">Without Mica, which is not in a picture.</param>
    /// <param name="closed">Called once the window is closed.</param>
    public SetupWindow(Action<object> send, bool shots, Action closed)
    {
        this.send = send;
        if (!shots && MicaController.IsSupported())
        {
            window.SystemBackdrop = new MicaBackdrop();
        }
        else
        {
            root.Style = Parts.Look("Solid");
        }
        var leave = new KeyboardAccelerator { Key = VirtualKey.Escape };
        leave.Invoked += (_, pressed) =>
        {
            pressed.Handled = true;
            window.Close();
        };
        root.KeyboardAccelerators.Add(leave);
        root.KeyboardAcceleratorPlacementMode = KeyboardAcceleratorPlacementMode.Hidden;
        window.Content = root;
        window.AppWindow.SetIcon(Path.Combine(AppContext.BaseDirectory, "Pulse.ico"));
        window.Closed += (_, _) => closed();
        Place();
    }

    private void Place()
    {
        var scale = SettingsWindow.Scale(window);
        var area = DisplayArea.GetFromWindowId(window.AppWindow.Id, DisplayAreaFallback.Primary).WorkArea;
        var wide = Math.Min((int)(700 * scale), area.Width);
        var tall = Math.Min((int)(620 * scale), area.Height);
        window.AppWindow.MoveAndResize(
            new RectInt32(area.X + (area.Width - wide) / 2, area.Y + (area.Height - tall) / 2, wide, tall));
        if (window.AppWindow.Presenter is OverlappedPresenter presenter)
        {
            presenter.PreferredMinimumWidth = Math.Min((int)(620 * scale), area.Width);
            presenter.PreferredMinimumHeight = Math.Min((int)(480 * scale), area.Height);
        }
    }

    public void Show() => SettingsWindow.Bring(window);

    public void Close() => window.Close();

    public void Tell(SetupView told)
    {
        view = told;
        window.Title = told.Title;
        Choose();
    }

    private void Choose()
    {
        if (view is not { } shown)
        {
            return;
        }
        boxes.Clear();
        root.Children.Clear();
        root.RowDefinitions.Clear();
        root.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        root.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        root.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });

        var head = new StackPanel { Spacing = 8, Margin = new Thickness(24, 24, 24, 8) };
        head.Children.Add(Parts.Text(shown.Title, "SubtitleTextBlockStyle"));
        var explanation = Parts.Text(shown.Explanation, "BodyTextBlockStyle");
        explanation.TextWrapping = TextWrapping.Wrap;
        head.Children.Add(explanation);
        root.Children.Add(head);

        var ready = new Button { Content = shown.Ready };
        var later = new Button { Content = shown.NotNow };
        var done = new Button { Content = shown.Done, Style = Parts.Look("AccentButtonStyle"), MinWidth = 90 };
        void Count() => done.IsEnabled = !shown.Initial || boxes.Any(one => one.Box.IsChecked == true);

        var list = new StackPanel { Padding = new Thickness(24, 0, 24, 12) };
        foreach (var group in shown.Groups)
        {
            list.Children.Add(Parts.Heading(group.Title));
            foreach (var row in group.Rows)
            {
                var box = Box(row);
                box.Checked += (_, _) => Count();
                box.Unchecked += (_, _) => Count();
                boxes.Add((row, box));
                list.Children.Add(box);
                list.Children.Add(new Border { Style = Parts.Look("Divider") });
            }
        }
        var scroll = new ScrollViewer { Content = list };
        Grid.SetRow(scroll, 1);
        root.Children.Add(scroll);

        ready.IsEnabled = shown.Groups.Any(group => group.Rows.Any(row => row.Ready));
        ready.Click += (_, _) =>
        {
            foreach (var (row, box) in boxes)
            {
                if (row.Ready)
                {
                    box.IsChecked = true;
                }
            }
        };
        later.Click += (_, _) => window.Close();
        done.Click += (_, _) =>
        {
            var chosen = boxes.Where(one => one.Box.IsChecked == true).Select(one => one.Row.Id);
            send(new { @do = "setup", id = "finish", value = string.Join(",", chosen) });
            if (shown.Place is null)
            {
                window.Close();
            }
            else
            {
                Where();
            }
        };
        Count();

        var foot = new Grid { ColumnSpacing = 8, Margin = new Thickness(24, 12, 24, 20) };
        foot.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        foot.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        foot.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        foot.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        Grid.SetColumn(later, 2);
        Grid.SetColumn(done, 3);
        foot.Children.Add(ready);
        foot.Children.Add(later);
        foot.Children.Add(done);
        Grid.SetRow(foot, 2);
        root.Children.Add(foot);
    }

    private static CheckBox Box(SetupRow row)
    {
        var name = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
        name.Children.Add(Parts.Text(row.Name, "BodyStrongTextBlockStyle"));
        if (row.Detected is { } found)
        {
            var note = Parts.Text(found, "Note");
            note.VerticalAlignment = VerticalAlignment.Center;
            name.Children.Add(note);
        }
        var words = new StackPanel { Spacing = 4 };
        words.Children.Add(name);
        words.Children.Add(Parts.Text(row.Access, "Note"));
        var line = new Grid { ColumnSpacing = 12 };
        line.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        line.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        var mark = Marks.Draw(row.Icon, 20);
        mark.VerticalAlignment = VerticalAlignment.Top;
        line.Children.Add(mark);
        Grid.SetColumn(words, 1);
        line.Children.Add(words);
        var box = new CheckBox
        {
            Content = line,
            HorizontalAlignment = HorizontalAlignment.Stretch,
            HorizontalContentAlignment = HorizontalAlignment.Stretch,
            VerticalContentAlignment = VerticalAlignment.Top,
            Padding = new Thickness(12, 10, 0, 10),
        };
        AutomationProperties.SetName(box, row.Name);
        AutomationProperties.SetHelpText(box, row.Detected is null ? row.Access : $"{row.Detected}. {row.Access}");
        return box;
    }

    /// <summary>Where the panel went, which is all the second step says.</summary>
    private void Where()
    {
        if (view?.Place is not { } place)
        {
            return;
        }
        root.Children.Clear();
        root.RowDefinitions.Clear();
        root.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        root.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });

        var middle = new StackPanel
        {
            Spacing = 12,
            Margin = new Thickness(24),
            MaxWidth = 440,
            VerticalAlignment = VerticalAlignment.Center,
        };
        var screen = Screen(place);
        screen.Margin = new Thickness(0, 0, 0, 12);
        middle.Children.Add(screen);
        foreach (var (text, look) in new[]
        {
            (place.Title, "SubtitleTextBlockStyle"), (place.Text, "BodyTextBlockStyle"),
            (place.Settings, "BodyTextBlockStyle"),
        })
        {
            var line = Parts.Text(text, look);
            line.TextAlignment = TextAlignment.Center;
            line.TextWrapping = TextWrapping.Wrap;
            middle.Children.Add(line);
        }
        root.Children.Add(new ScrollViewer { Content = middle });

        var done = new Button
        {
            Content = place.Done,
            Style = Parts.Look("AccentButtonStyle"),
            MinWidth = 90,
            HorizontalAlignment = HorizontalAlignment.Center,
            Margin = new Thickness(0, 0, 0, 24),
        };
        done.Click += (_, _) => window.Close();
        Grid.SetRow(done, 1);
        root.Children.Add(done);
    }

    /// <summary>A small screen with the strip where the panel's is, over its taskbar.</summary>
    private static Border Screen(SetupPlace place)
    {
        var upright = place.Edge is "left" or "right";
        var strip = new Border
        {
            Width = upright ? 7 : 66,
            Height = upright ? 66 : 7,
            CornerRadius = new CornerRadius(3.5),
            Background = new SolidColorBrush(Colors.Black),
            BorderBrush = new SolidColorBrush(Colors.White) { Opacity = 0.35 },
            BorderThickness = new Thickness(1),
            Margin = new Thickness(place.Docked ? 0 : 14),
            HorizontalAlignment = place.Edge switch
            {
                "left" => HorizontalAlignment.Left,
                "right" => HorizontalAlignment.Right,
                _ => HorizontalAlignment.Center,
            },
            VerticalAlignment = place.Edge switch
            {
                "top" => VerticalAlignment.Top,
                "bottom" => VerticalAlignment.Bottom,
                _ => VerticalAlignment.Center,
            },
        };
        var desk = new Grid();
        desk.Children.Add(strip);
        var taskbar = new Border { Style = Parts.Look("Divider"), Height = 12 };
        var all = new Grid();
        all.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        all.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        all.Children.Add(desk);
        Grid.SetRow(taskbar, 1);
        all.Children.Add(taskbar);
        var screen = Parts.Card(all, new Thickness(0));
        screen.Width = 288;
        screen.Height = 180;
        screen.BorderThickness = new Thickness(2);
        screen.HorizontalAlignment = HorizontalAlignment.Center;
        AutomationProperties.SetAccessibilityView(screen, Microsoft.UI.Xaml.Automation.Peers.AccessibilityView.Raw);
        return screen;
    }

    /// <summary>Pictures of both steps in both looks, for checking the design.</summary>
    public async Task Shoot(string folder)
    {
        foreach (var theme in new[] { ElementTheme.Light, ElementTheme.Dark })
        {
            root.RequestedTheme = theme;
            var look = theme.ToString().ToLowerInvariant();
            Choose();
            await Task.Delay(600);
            await SettingsWindow.Save(Path.Combine(folder, $"setup-choose-{look}.png"), root);
            if (view?.Place is null)
            {
                throw new InvalidOperationException("The first-run window has no second step.");
            }
            Where();
            await Task.Delay(600);
            await SettingsWindow.Save(Path.Combine(folder, $"setup-done-{look}.png"), root);
        }
    }
}
