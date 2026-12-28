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
/// The panel over the tray icon: the tightest limit in large figures, the others on tiles, and what
/// this computer recorded. It has the pages of the Mac's menu bar panel
/// (Sources/Pulse/App/MenuDashboard.swift), and a look of its own.
/// </summary>
internal sealed class Panel : Window
{
    private const double PageWidth = 340;
    private const double Shadow = 12;
    private const double Side = 14;
    private const double Corner = 18;
    private const double Gap = 8;
    private const string Grid4 = "F1 M0,0 H6 V6 H0 Z M8,0 H14 V6 H8 Z M0,8 H6 V14 H0 Z M8,8 H14 V14 H8 Z";

    private readonly Core core;
    private readonly Action settings;
    private readonly Action choose;
    private readonly Border card = new() { CornerRadius = new CornerRadius(Corner), BorderThickness = new Thickness(1) };
    private readonly Border shade = new() { CornerRadius = new CornerRadius(Corner) };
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
    /// <summary>Which of the spans the figures and the bars are about. The longest at first.</summary>
    private int span = 2;
    private long closedAt;

    /// <summary>Keeps the panel open when another window is used.</summary>
    public bool StaysOpen { get; init; }

    /// <param name="settings">Opens the settings window.</param>
    /// <param name="choose">Opens the window that chooses the providers, with none switched on.</param>
    public Panel(Core core, Action settings, Action choose)
    {
        this.core = core;
        this.settings = settings;
        this.choose = choose;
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
        if (page != "")
        {
            core.Card(page);
        }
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
            if (page != "")
            {
                // Its records may be older than the overview's.
                core.Card(page);
            }
        }
    }

    // ---- Drawing

    private void Render()
    {
        if (picture is not { } shown)
        {
            return;
        }
        Parts.Write(this, shown, VisualTreeHelper.GetDpi(this).DpiScaleX);
        if (styled != theme)
        {
            styled = theme;
            Resources[typeof(ScrollBar)] = Parts.ThinScrollBar(theme);
        }

        if (page != "" && shown.Accounts.All(account => account.Id != page))
        {
            page = "";
        }

        shade.Background = theme.Ground;
        card.Background = theme.Wash(shown.Accounts.Find(account => account.Id == page)?.Icon);
        card.BorderBrush = theme.Edge;

        top.Children.Clear();
        if (shown.Accounts.Count > 0)
        {
            top.Children.Add(Tabs(shown));
        }

        var wanted = page + span + JsonSerializer.Serialize(shown.Today)
            + JsonSerializer.Serialize(shown.Accounts.Select(account => account with { Refreshing = false }));
        if (wanted != bodyShown)
        {
            bodyShown = wanted;
            body.Content = Scrolling(Reading(shown));
        }

        bottom.Children.Clear();
        bottom.Children.Add(Footer(shown));
    }

    private UIElement Reading(Picture shown)
    {
        if (shown.Accounts.Count == 0)
        {
            return Empty(shown);
        }
        var chosen = shown.Accounts.FirstOrDefault(account => account.Id == page);
        return chosen is null ? Overview(shown) : Detail(shown, chosen);
    }

    private static ScrollViewer Scrolling(UIElement content) => new()
    {
        Content = content,
        MaxHeight = Math.Max(200, SystemParameters.WorkArea.Height - 180),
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

    /// <summary>Something on a background of its own.</summary>
    private Border Tile(UIElement content) => new()
    {
        Child = content,
        Background = theme.Tile,
        CornerRadius = new CornerRadius(12),
        Padding = new Thickness(11, 9, 11, 9),
    };

    private static FrameworkElement Below(FrameworkElement element, double space)
    {
        element.Margin = new Thickness(0, space, 0, 0);
        return element;
    }

    /// <summary>Large, but never cut short: money can be long.</summary>
    private Viewbox Large(string text, Brush brush) => new()
    {
        Child = Text(text, 34, brush, strong: true),
        StretchDirection = StretchDirection.DownOnly,
        HorizontalAlignment = HorizontalAlignment.Left,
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
        var tabs = new WrapPanel { Margin = new Thickness(Side - 4, Side - 4, Side - 4, 0) };
        tabs.Children.Add(Tab("", shown.Label("Overview"), brush => Symbol(Grid4, 13, brush)));
        foreach (var account in shown.Accounts)
        {
            tabs.Children.Add(Tab(account.Id, account.Name, brush => new Mark(account.Icon, 16, brush)));
        }
        return tabs;
    }

    private UIElement Tab(string id, string name, Func<Brush, FrameworkElement> icon)
    {
        var selected = page == id;
        var drawn = icon(selected ? theme.OnChosen : theme.Primary);
        drawn.HorizontalAlignment = HorizontalAlignment.Center;
        drawn.VerticalAlignment = VerticalAlignment.Center;
        // The name is the heading of its page.
        var tab = new Flat(drawn, selected ? theme.Chosen : Brushes.Transparent, selected ? theme.Chosen : theme.Hover, 16)
        {
            Width = 38,
            Height = 32,
            Margin = new Thickness(0, 0, 1, 1),
            ToolTip = name,
        };
        AutomationProperties.SetName(tab, name);
        tab.Click += (_, _) => GoTo(id);
        return tab;
    }

    private UIElement Overview(Picture shown)
    {
        var rows = new StackPanel { Margin = new Thickness(Side, 12, Side, 2) };
        if (shown.Today is { } today)
        {
            rows.Children.Add(Text(today.Title, 13, theme.Secondary));
            rows.Children.Add(Large(today.Tokens, theme.Primary));
            var note = Text(today.Note, 12, theme.Secondary);
            note.Margin = new Thickness(0, 0, 0, 12);
            rows.Children.Add(note);
        }
        foreach (var account in shown.Accounts)
        {
            var words = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
            words.Children.Add(Text(account.Name, 14, theme.Primary, strong: true));
            if ((account.Detail ?? account.Balance?.Title) is { } detail)
            {
                words.Children.Add(Text(detail, 12, theme.Secondary));
            }
            var figure = Text(account.Figure, 16, account.Alert ? theme.Alert : theme.Primary, strong: true);
            figure.MaxWidth = 130;
            var ring = Ringed(account);
            var row = Beside(ring, Line(words, figure));
            ring.VerticalAlignment = VerticalAlignment.Center;
            ring.Margin = new Thickness(0, 0, 10, 0);
            var button = new Flat(row, theme.Tile, theme.Chosen, 12)
            {
                Padding = new Thickness(9, 7, 11, 7),
                Margin = new Thickness(0, 0, 0, Gap),
            };
            AutomationProperties.SetName(button, $"{account.Name} {account.Figure}");
            button.Click += (_, _) => GoTo(account.Id);
            rows.Children.Add(button);
        }
        return rows;
    }

    /// <summary>The icon in a small copy of its ring. Without a percentage there is no ring to draw.</summary>
    private Grid Ringed(Account account)
    {
        const double size = 34;
        var both = new Grid { Width = size, Height = size };
        if (account.Ring is { } ring)
        {
            both.Children.Add(new Gauge(
                ring.Fraction, new SolidColorBrush(Theme.RingColor(ring, theme.Dark)), theme.Track, size));
        }
        both.Children.Add(new Mark(account.Icon, 16, theme.Primary)
        {
            HorizontalAlignment = HorizontalAlignment.Center,
            VerticalAlignment = VerticalAlignment.Center,
            Opacity = account.Message is null ? 1 : 0.4,
        });
        return both;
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

    private UIElement Detail(Picture shown, Account account)
    {
        var parts = new StackPanel { Margin = new Thickness(Side, 12, Side, 6) };
        parts.Children.Add(Heading(account));
        if (account.Message is { } message)
        {
            parts.Children.Add(Below(Tile(Paragraph(message, 13, theme.Primary)), 10));
        }

        var lead = account.Lead is { } index && index < account.Limits.Count ? account.Limits[index] : null;
        if (lead is not null)
        {
            var figure = new StackPanel { Orientation = Orientation.Horizontal };
            figure.Children.Add(Large(lead.Percent, theme.Tone(lead.Tone)));
            var word = Text(lead.Word, 13, theme.Secondary);
            word.VerticalAlignment = VerticalAlignment.Bottom;
            word.Margin = new Thickness(6, 0, 0, 5);
            figure.Children.Add(word);
            var words = new StackPanel();
            words.Children.Add(Text(lead.Name, 13, theme.Secondary));
            words.Children.Add(figure);
            if (lead.Reset != "")
            {
                words.Children.Add(Text(lead.Reset, 12, theme.Secondary));
            }
            var trace = account.Trace.Any(line => line.Count > 1)
                ? new Spark(account.Trace, theme.Tone(lead.Tone)) { VerticalAlignment = VerticalAlignment.Bottom }
                : null;
            parts.Children.Add(Below(Line(words, trace), 10));
        }
        else if (account.Balance is { } money)
        {
            parts.Children.Add(Below(Text(money.Title, 13, theme.Secondary), 10));
            parts.Children.Add(Large(account.Figure, theme.Primary));
        }

        var space = 12.0;
        foreach (var limit in account.Limits.Where(limit => !ReferenceEquals(limit, lead)))
        {
            parts.Children.Add(Below(Tile(Other(limit)), space));
            space = Gap;
        }
        if (lead is not null && account.Balance is { } balance)
        {
            var row = Line(Text(balance.Title, 13, theme.Primary), Text(balance.Text, 13, theme.Primary, strong: true));
            parts.Children.Add(Below(Tile(row), space));
        }
        if (account.History is { } history)
        {
            parts.Children.Add(Below(Text(history.Title, 12, theme.Secondary, strong: true), 14));
            foreach (var part in Past(shown, history, theme.Bars(account.Icon)))
            {
                parts.Children.Add(Below(part, Gap));
            }
        }
        return parts;
    }

    private Grid Heading(Account account)
    {
        var name = Text(account.Name, 15, theme.Primary, strong: true);
        name.MaxWidth = 170;
        var left = new StackPanel { Orientation = Orientation.Horizontal };
        left.Children.Add(name);
        if (account.Plan is { } plan)
        {
            left.Children.Add(new Border
            {
                Child = Text(plan, 12, theme.OnChosen),
                Background = theme.Chosen,
                CornerRadius = new CornerRadius(9),
                Padding = new Thickness(8, 1, 8, 1),
                Margin = new Thickness(8, 0, 0, 0),
                MaxWidth = 90,
                VerticalAlignment = VerticalAlignment.Center,
            });
        }
        return Line(left, account.Updated is { } updated ? Text(updated, 12, theme.Secondary) : null);
    }

    private StackPanel Other(Limit limit)
    {
        var row = new StackPanel();
        row.Children.Add(Line(
            Text(limit.Name, 13, theme.Primary),
            Text(limit.Used, 13, limit.Tone == "spent" ? theme.Alert : theme.Primary, strong: true)));
        row.Children.Add(Below(new Bar(limit.Fraction, theme.Tone(limit.Tone), theme.Track) { Height = 6 }, 7));
        if (limit.Reset != "")
        {
            row.Children.Add(Below(Text(limit.Reset, 12, theme.Secondary), 6));
        }
        return row;
    }

    /// <summary>What this computer recorded: the span to look at, its figures, and a bar for each day.</summary>
    private IEnumerable<FrameworkElement> Past(Picture shown, History history, Brush bars)
    {
        if (history.Message is { } message)
        {
            yield return Tile(Paragraph(message, 13, theme.Secondary));
            yield break;
        }
        if (history.Figures.Count == 0)
        {
            yield break;
        }
        span = Math.Clamp(span, 0, history.Figures.Count - 1);
        var spans = new StackPanel { Orientation = Orientation.Horizontal };
        for (var index = 0; index < history.Figures.Count; index++)
        {
            spans.Children.Add(Span(history.Figures[index].Label, index));
        }
        yield return spans;

        var figure = history.Figures[span];
        var figures = new Grid();
        figures.ColumnDefinitions.Add(new ColumnDefinition());
        figures.Children.Add(Amount(figure.Tokens, shown.Label("Tokens")));
        if (figure.Cost is { } cost)
        {
            figures.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(Gap) });
            figures.ColumnDefinitions.Add(new ColumnDefinition());
            var money = Amount(cost == "" ? "–" : cost, shown.Label("API estimate"));
            Grid.SetColumn(money, 2);
            figures.Children.Add(money);
        }
        yield return figures;

        var days = new StackPanel();
        days.Children.Add(new DayBars(history.Days, history.Slots, figure.Span, bars, theme.Track));
        days.Children.Add(Below(Text(shown.Label("Each day's tokens, today on the right"), 12, theme.Secondary), 7));
        yield return Tile(days);
    }

    private Border Amount(string value, string label)
    {
        var words = new StackPanel();
        words.Children.Add(Text(value, 17, theme.Primary, strong: true));
        words.Children.Add(Text(label, 12, theme.Secondary));
        return Tile(words);
    }

    private Flat Span(string label, int index)
    {
        var selected = span == index;
        var pill = new Flat(
            Text(label, 13, selected ? theme.OnChosen : theme.Secondary, strong: selected),
            selected ? theme.Chosen : Brushes.Transparent,
            selected ? theme.Chosen : theme.Hover,
            14)
        {
            Padding = new Thickness(12, 4, 12, 5),
            Margin = new Thickness(0, 0, 2, 0),
        };
        AutomationProperties.SetName(pill, label);
        pill.Click += (_, _) =>
        {
            span = index;
            Render();
        };
        return pill;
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
            var button = Pill(shown.Label("Choose providers"), prominent: true);
            button.Margin = new Thickness(0, 12, 0, 0);
            button.Click += (_, _) => choose();
            parts.Children.Add(button);
        }
        return parts;
    }

    private Flat Pill(string text, bool prominent)
    {
        var pill = new Flat(
            Text(text, 13, prominent ? theme.OnAccent : theme.Primary),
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
        var refresh = Glyph("\uE72C", shown.Label(shown.Refreshing ? "Refreshing…" : "Refresh"));
        refresh.IsEnabled = !shown.Refreshing && shown.Accounts.Count > 0;
        refresh.Opacity = refresh.IsEnabled ? 1 : 0.45;
        refresh.Click += (_, _) => core.Refresh();
        var buttons = new StackPanel { Orientation = Orientation.Horizontal };
        buttons.Children.Add(refresh);
        if (shown.Accounts.Find(account => account.Id == page) is { UsagePage: { } says } chosen)
        {
            var web = Glyph("\uE774", says);
            web.Click += (_, _) => core.UsagePage(chosen.Id);
            buttons.Children.Add(web);
        }
        if (shown.Services.Count > 0)
        {
            var open = Glyph("\uE713", shown.Label("Settings"));
            open.Click += (_, _) => settings();
            buttons.Children.Add(open);
        }
        var foot = Line(Paragraph(shown.Notice ?? "", 12, theme.Secondary), buttons);
        foot.Margin = new Thickness(Side, 2, Side - 6, Side - 6);
        return foot;
    }

    /// <summary>A button with one of Windows' own symbols, which both Windows 10 and 11 have.</summary>
    private Flat Glyph(string symbol, string name)
    {
        var drawn = Text(symbol, 15, theme.Primary);
        drawn.FontFamily = new FontFamily("Segoe Fluent Icons, Segoe MDL2 Assets");
        drawn.HorizontalAlignment = HorizontalAlignment.Center;
        var button = new Flat(drawn, Brushes.Transparent, theme.Hover, 16)
        {
            Width = 32,
            Height = 32,
            ToolTip = name,
        };
        AutomationProperties.SetName(button, name);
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
