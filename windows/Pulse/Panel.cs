using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Linq;
using System.Text.Json;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Markup;
using System.Windows.Media;
using System.Windows.Media.Effects;
using System.Windows.Threading;

namespace Pulse;

/// <summary>
/// The panel over the tray icon. It follows the Mac's menu bar panel
/// (Sources/Pulse/App/MenuDashboard.swift).
/// </summary>
internal sealed class Panel : Window
{
    private const double PageWidth = 360;
    private const double Shadow = 12;
    private const double Side = 14;
    private const double TabText = 11;
    private const string Grid4 = "F1 M0,0 H6 V6 H0 Z M8,0 H14 V6 H8 Z M0,8 H6 V14 H0 Z M8,8 H14 V14 H8 Z";

    private readonly Core core;
    private readonly Action settings;
    private readonly Border card = new() { CornerRadius = new CornerRadius(10), BorderThickness = new Thickness(1) };
    private readonly Border shade = new() { CornerRadius = new CornerRadius(10) };
    private readonly StackPanel top = new();
    private readonly ContentControl body = new() { Focusable = false };
    private readonly StackPanel bottom = new();

    private readonly TranslateTransform slide = new();

    private Theme theme = Theme.Current();
    private Theme? styled;
    private Picture? picture;
    /// <summary>An account's id, or empty for the overview.</summary>
    private string page = "";
    private string bodyShown = "";
    private long closedAt;

    /// <summary>Keeps the panel open when another window is used.</summary>
    public bool StaysOpen { get; init; }

    /// <param name="settings">Opens the settings window.</param>
    public Panel(Core core, Action settings)
    {
        this.core = core;
        this.settings = settings;
        Title = "Pulse";
        WindowStyle = WindowStyle.None;
        ResizeMode = ResizeMode.NoResize;
        AllowsTransparency = true;
        Background = Brushes.Transparent;
        ShowInTaskbar = false;
        Topmost = true;
        Width = PageWidth + 2 * Shadow;
        SizeToContent = SizeToContent.Height;
        WindowStartupLocation = WindowStartupLocation.Manual;
        UseLayoutRounding = true;

        var column = new StackPanel();
        column.Children.Add(top);
        column.Children.Add(body);
        column.Children.Add(bottom);
        card.Child = column;
        // Apart from the card, so that its text is not drawn through the effect.
        shade.Effect = new DropShadowEffect { BlurRadius = 12, ShadowDepth = 2, Direction = 270, Opacity = 0.3 };
        var root = new Grid { Margin = new Thickness(Shadow), RenderTransform = slide };
        root.Children.Add(shade);
        root.Children.Add(card);
        Content = root;

        SizeChanged += (_, _) => Place();
        Deactivated += (_, _) => Dismiss();
        PreviewKeyDown += (_, key) =>
        {
            if (key.Key == Key.Escape)
            {
                key.Handled = true;
                Dismiss();
            }
        };
    }

    // ---- Opening and closing

    public void Tell(Picture told)
    {
        picture = told;
        if (IsVisible)
        {
            Render();
        }
    }

    public void ThemeChanged()
    {
        theme = Theme.Current();
        bodyShown = "";
        if (IsVisible)
        {
            Render();
        }
    }

    public void Toggle()
    {
        // The click that closed the panel, by taking the focus, must not open it again.
        if (IsVisible)
        {
            Dismiss();
        }
        else if (Environment.TickCount64 - closedAt > 300)
        {
            Open();
        }
    }

    public void Open()
    {
        if (picture is null)
        {
            return;
        }
        bodyShown = "";
        Render();
        // Away from the taskbar, as Windows' own panels do.
        Motion.Put(this, OpacityProperty, 0);
        Motion.Put(slide, TranslateTransform.YProperty, SystemParameters.WorkArea.Top > 0 ? -Shadow : Shadow);
        Show();
        Place();
        Activate();
        Motion.Ease(this, OpacityProperty, 1, 120);
        Motion.Ease(slide, TranslateTransform.YProperty, 0, 180);
        core.Looked();
    }

    private void Dismiss()
    {
        if (!StaysOpen && IsVisible)
        {
            closedAt = Environment.TickCount64;
            Hide();
        }
    }

    protected override void OnClosing(CancelEventArgs closing)
    {
        // Alt+F4 closes the panel, not Pulse.
        if (!Application.Current.Dispatcher.HasShutdownStarted)
        {
            closing.Cancel = true;
            Dismiss();
        }
        base.OnClosing(closing);
    }

    /// <summary>In the corner beside the taskbar, wherever that is.</summary>
    private void Place()
    {
        var area = SystemParameters.WorkArea;
        Left = area.Left > 0 ? area.Left : area.Right - ActualWidth;
        Top = area.Top > 0 ? area.Top : area.Bottom - ActualHeight;
    }

    private void GoTo(string next)
    {
        page = next;
        bodyShown = "";
        if (IsVisible)
        {
            Render();
        }
    }

    // ---- Drawing

    private void Render()
    {
        if (picture is not { } shown)
        {
            return;
        }
        Language = XmlLanguage.GetLanguage(shown.Language);
        FontFamily = Parts.Font(shown.Language);
        // Below 150% small text, Chinese above all, blurs unless it is fitted to the pixels.
        TextOptions.SetTextFormattingMode(
            this,
            VisualTreeHelper.GetDpi(this).DpiScaleX < 1.5 ? TextFormattingMode.Display : TextFormattingMode.Ideal);
        if (styled != theme)
        {
            styled = theme;
            Resources[typeof(ScrollBar)] = Parts.ThinScrollBar(theme);
        }
        card.Background = shade.Background = theme.Surface;
        card.BorderBrush = theme.Edge;

        if (page != "" && shown.Accounts.All(account => account.Id != page))
        {
            page = "";
        }

        top.Children.Clear();
        if (shown.Accounts.Count > 0)
        {
            top.Children.Add(Tabs(shown));
            top.Children.Add(Divider());
        }

        var wanted = page + JsonSerializer.Serialize(shown.Accounts.Select(account => account with { Refreshing = false }));
        if (wanted != bodyShown)
        {
            bodyShown = wanted;
            body.Content = Scrolling(Reading(shown));
        }

        bottom.Children.Clear();
        bottom.Children.Add(Divider());
        bottom.Children.Add(Footer(shown));
    }

    private UIElement Reading(Picture shown)
    {
        if (shown.Accounts.Count == 0)
        {
            return Empty(shown);
        }
        var chosen = shown.Accounts.FirstOrDefault(account => account.Id == page);
        return chosen is null ? Overview(shown) : Detail(chosen);
    }

    private static ScrollViewer Scrolling(UIElement content) => new()
    {
        Content = content,
        MaxHeight = Math.Max(200, SystemParameters.WorkArea.Height - 160),
        VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
        Focusable = false,
    };

    private TextBlock Text(string text, double size, Brush brush, bool strong = false) => new()
    {
        Text = text,
        FontSize = size,
        Foreground = brush,
        FontWeight = strong ? FontWeights.SemiBold : FontWeights.Normal,
        TextTrimming = TextTrimming.CharacterEllipsis,
        VerticalAlignment = VerticalAlignment.Center,
    };

    private TextBlock Paragraph(string text, double size, Brush brush)
    {
        var block = Text(text, size, brush);
        block.TextWrapping = TextWrapping.Wrap;
        block.TextTrimming = TextTrimming.None;
        return block;
    }

    private UIElement Divider() => new Border
    {
        Height = 1,
        Background = theme.Edge,
        Margin = new Thickness(Side, 0, Side, 0),
    };

    /// <summary>Something that gives way on the left, and something that does not on the right.</summary>
    internal static Grid Line(UIElement left, UIElement? right)
    {
        var line = new Grid();
        line.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        line.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        line.Children.Add(left);
        if (right is not null)
        {
            Grid.SetColumn(right, 1);
            line.Children.Add(right);
            if (right is FrameworkElement element)
            {
                element.Margin = new Thickness(12, 0, 0, 0);
            }
        }
        return line;
    }

    private static System.Windows.Shapes.Path Symbol(string data, double size, Brush brush) => new()
    {
        Data = Geometry.Parse(data),
        Fill = brush,
        Stretch = Stretch.Uniform,
        Width = size,
        Height = size,
    };

    private UIElement Tabs(Picture shown)
    {
        var columns = Math.Min(shown.Accounts.Count + 1, 10);
        // Names are shown when every one of them fits, never cut short.
        var room = (PageWidth - 16) / columns - 6;
        var named = shown.Accounts.Count < 10
            && shown.Accounts.Select(account => account.Name).Append(shown.Label("Overview"))
                .All(name => WidthOf(name) <= room);
        var tabs = new UniformGrid
        {
            Columns = columns,
            Margin = new Thickness(8),
        };
        tabs.Children.Add(Tab("", shown.Label("Overview"), named, brush => Symbol(Grid4, 13, brush)));
        foreach (var account in shown.Accounts)
        {
            tabs.Children.Add(Tab(account.Id, account.Name, named, brush => new Mark(account.Icon, 15, brush)));
        }
        return tabs;
    }

    private double WidthOf(string name)
    {
        var label = Text(name, TabText, theme.Primary);
        label.FontFamily = FontFamily;
        label.Language = Language;
        label.Measure(new Size(double.PositiveInfinity, double.PositiveInfinity));
        return label.DesiredSize.Width;
    }

    private UIElement Tab(string id, string name, bool named, Func<Brush, FrameworkElement> icon)
    {
        var selected = page == id;
        var brush = selected ? theme.OnAccent : theme.Primary;
        var content = new StackPanel();
        var drawn = icon(brush);
        drawn.HorizontalAlignment = HorizontalAlignment.Center;
        content.Children.Add(new Grid { Height = 16, Children = { drawn } });
        if (named)
        {
            var label = Text(name, TabText, brush);
            label.HorizontalAlignment = HorizontalAlignment.Center;
            label.Margin = new Thickness(0, 3, 0, 0);
            content.Children.Add(label);
        }
        var tab = new Flat(content, selected ? theme.Accent : Brushes.Transparent, selected ? theme.Accent : theme.Hover, 7)
        {
            Padding = new Thickness(2, named ? 5 : 8, 2, named ? 5 : 8),
            Margin = new Thickness(1, 0, 1, 0),
            ToolTip = name,
        };
        AutomationProperties.SetName(tab, name);
        tab.Click += (_, _) => GoTo(id);
        return tab;
    }

    private UIElement Overview(Picture shown)
    {
        var rows = new StackPanel { Margin = new Thickness(0, 5, 0, 5) };
        foreach (var account in shown.Accounts)
        {
            var words = new StackPanel();
            words.Children.Add(Line(
                Text(account.Name, 14, theme.Primary),
                Text(account.Figure, 14, account.Alert ? theme.Alert : theme.Primary, strong: true)));
            if (account.Detail is { } detail)
            {
                words.Children.Add(Text(detail, 12, theme.Secondary));
            }
            var row = Beside(new Mark(account.Icon, 15, theme.Primary), words);
            var button = new Flat(row, Brushes.Transparent, theme.Hover, 0)
            {
                Padding = new Thickness(Side, 5, Side, 5),
            };
            AutomationProperties.SetName(button, $"{account.Name} {account.Figure}");
            button.Click += (_, _) => GoTo(account.Id);
            rows.Children.Add(button);
        }
        return rows;
    }

    internal static Grid Beside(FrameworkElement icon, UIElement content)
    {
        var row = new Grid();
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        icon.VerticalAlignment = VerticalAlignment.Top;
        icon.Margin = new Thickness(0, 2, 8, 0);
        Grid.SetColumn(content, 1);
        row.Children.Add(icon);
        row.Children.Add(content);
        return row;
    }

    private UIElement Detail(Account account)
    {
        var parts = new StackPanel { Margin = new Thickness(Side, 9, Side, 12) };
        parts.Children.Add(Line(
            Text(account.Name, 14, theme.Primary, strong: true),
            account.Plan is { } plan ? Text(plan, 12, theme.Secondary) : null));
        if (account.Updated is { } updated)
        {
            parts.Children.Add(Text(updated, 12, theme.Secondary));
        }
        if (account.Message is { } message)
        {
            parts.Children.Add(Spaced(Paragraph(message, 12, theme.Secondary)));
        }
        foreach (var limit in account.Limits)
        {
            var row = new StackPanel();
            row.Children.Add(Line(
                Text(limit.Name, 12, theme.Primary, strong: true),
                Text(limit.Reset, 12, theme.Secondary)));
            row.Children.Add(new Bar(limit.Fraction, theme.Tone(limit.Tone), theme.Track)
            {
                Margin = new Thickness(0, 5, 0, 4),
            });
            row.Children.Add(Text(limit.Used, 12, limit.Tone == "spent" ? theme.Alert : theme.Secondary));
            parts.Children.Add(Spaced(row));
        }
        if (account.Balance is { } balance)
        {
            var row = new StackPanel();
            row.Children.Add(Text(balance.Title, 12, theme.Primary, strong: true));
            row.Children.Add(Text(balance.Text, 12, theme.Secondary));
            parts.Children.Add(Spaced(row));
        }
        return parts;
    }

    private static FrameworkElement Spaced(FrameworkElement element)
    {
        element.Margin = new Thickness(0, 11, 0, 0);
        return element;
    }

    private UIElement Empty(Picture shown)
    {
        var parts = new StackPanel { Margin = new Thickness(Side, 22, Side, 22) };
        var words = Paragraph(shown.Label("Switch on a provider to see its usage here."), 14, theme.Secondary);
        words.TextAlignment = TextAlignment.Center;
        parts.Children.Add(words);
        // Without a list there is nothing to choose from.
        if (shown.Services.Count > 0)
        {
            var choose = Pill(shown.Label("Choose providers"), prominent: true);
            choose.Margin = new Thickness(0, 12, 0, 0);
            choose.Click += (_, _) => settings();
            parts.Children.Add(choose);
        }
        return parts;
    }

    private Flat Pill(string text, bool prominent)
    {
        var pill = new Flat(
            Text(text, 12, prominent ? theme.OnAccent : theme.Primary),
            prominent ? theme.Accent : theme.Track,
            prominent ? theme.Accent : theme.Hover,
            5)
        {
            Padding = new Thickness(12, 5, 12, 5),
            HorizontalAlignment = HorizontalAlignment.Center,
        };
        AutomationProperties.SetName(pill, text);
        return pill;
    }

    private UIElement Footer(Picture shown)
    {
        var parts = new StackPanel { Margin = new Thickness(Side - 8, 5, Side - 8, 6) };
        if (shown.Notice is { } notice)
        {
            var words = Paragraph(notice, 12, theme.Secondary);
            words.Margin = new Thickness(8, 2, 8, 4);
            parts.Children.Add(words);
        }
        var refresh = Quiet(shown.Label(shown.Refreshing ? "Refreshing…" : "Refresh"));
        refresh.IsEnabled = !shown.Refreshing && shown.Accounts.Count > 0;
        refresh.Opacity = refresh.IsEnabled ? 1 : 0.55;
        refresh.HorizontalAlignment = HorizontalAlignment.Left;
        refresh.Click += (_, _) => core.Refresh();
        Flat? open = null;
        if (shown.Services.Count > 0)
        {
            open = Quiet(shown.Label("Settings"));
            open.Click += (_, _) => settings();
        }
        parts.Children.Add(Line(refresh, open));
        return parts;
    }

    private Flat Quiet(string text)
    {
        var button = new Flat(Text(text, 12, theme.Primary), Brushes.Transparent, theme.Hover, 5)
        {
            Padding = new Thickness(8, 4, 8, 4),
        };
        AutomationProperties.SetName(button, text);
        return button;
    }

    // ---- Pictures of the pages, for checking the design

    public void Pose(Picture told, string wanted, bool dark)
    {
        theme = Theme.Of(dark);
        picture = told;
        page = "";
        GoTo(wanted);
        Render();
        if (!IsVisible)
        {
            Show();
        }
        UpdateLayout();
        Dispatcher.Invoke(() => { }, DispatcherPriority.ApplicationIdle);
    }
}
