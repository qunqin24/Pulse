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
/// (Sources/Pulse/App/MenuDashboard.swift), with a page of its own for choosing providers.
/// </summary>
internal sealed class Panel : Window
{
    /// <summary>A page is this, an account's id, or empty for the overview.</summary>
    public const string SettingsPage = "settings";

    private const double PageWidth = 360;
    private const double Shadow = 12;
    private const double Side = 14;
    private const double TabText = 11;
    private const string Grid4 = "F1 M0,0 H6 V6 H0 Z M8,0 H14 V6 H8 Z M0,8 H6 V14 H0 Z M8,8 H14 V14 H8 Z";
    private const string Chevron = "F1 M7,0 L8.4,1.4 L2.8,7 L8.4,12.6 L7,14 L0,7 Z";

    private readonly Core core;
    private readonly Border card = new() { CornerRadius = new CornerRadius(10), BorderThickness = new Thickness(1) };
    private readonly Border shade = new() { CornerRadius = new CornerRadius(10) };
    private readonly StackPanel top = new();
    private readonly ContentControl body = new() { Focusable = false };
    private readonly StackPanel bottom = new();
    private readonly Dictionary<string, string> drafts = new();

    private Theme theme = Theme.Current();
    private Theme? styled;
    private Picture? picture;
    private string page = "";
    private string bodyShown = "";
    private string search = "";
    private double scrolled;
    private List<string> order = new();
    private long closedAt;

    /// <summary>Keeps the panel open when another window is used.</summary>
    public bool StaysOpen { get; init; }

    public Panel(Core core)
    {
        this.core = core;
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
        var root = new Grid { Margin = new Thickness(Shadow) };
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
        Show();
        Place();
        Activate();
        core.Looked();
    }

    public void OpenSettings()
    {
        GoTo(SettingsPage);
        Open();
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
        if (next == SettingsPage && page != SettingsPage && picture is not null)
        {
            // Fixed while the page is open, so a switch does not move under the pointer.
            order = picture.Services.OrderByDescending(service => service.Enabled).Select(service => service.Id).ToList();
            scrolled = 0;
            search = "";
        }
        if (page == SettingsPage && next != SettingsPage)
        {
            drafts.Clear();
        }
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

        if (page != SettingsPage && page != "" && shown.Accounts.All(account => account.Id != page))
        {
            page = "";
        }

        top.Children.Clear();
        if (page == SettingsPage)
        {
            top.Children.Add(SettingsHeader(shown));
            top.Children.Add(Divider());
        }
        else if (shown.Accounts.Count > 0)
        {
            top.Children.Add(Tabs(shown));
            top.Children.Add(Divider());
        }

        // The settings are only built again when they change: a field in use is there.
        var wanted = page == SettingsPage
            ? $"{SettingsPage} {shown.Rail.Shown} {shown.LocalUsage} " + JsonSerializer.Serialize(shown.Services)
            : page + JsonSerializer.Serialize(shown.Accounts);
        if (wanted != bodyShown)
        {
            bodyShown = wanted;
            body.Content = page == SettingsPage ? Settings(shown) : Scrolling(Reading(shown));
        }

        bottom.Children.Clear();
        if (page != SettingsPage || shown.Notice is not null)
        {
            bottom.Children.Add(Divider());
            bottom.Children.Add(Footer(shown));
        }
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
            choose.Click += (_, _) => GoTo(SettingsPage);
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
        if (page == SettingsPage)
        {
            return parts;
        }
        var refresh = Quiet(shown.Label(shown.Refreshing ? "Refreshing…" : "Refresh"));
        refresh.IsEnabled = !shown.Refreshing && shown.Accounts.Count > 0;
        refresh.Opacity = refresh.IsEnabled ? 1 : 0.55;
        refresh.HorizontalAlignment = HorizontalAlignment.Left;
        refresh.Click += (_, _) => core.Refresh();
        Flat? settings = null;
        if (shown.Services.Count > 0)
        {
            settings = Quiet(shown.Label("Settings"));
            settings.Click += (_, _) => GoTo(SettingsPage);
        }
        parts.Children.Add(Line(refresh, settings));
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

    // ---- Choosing providers

    private UIElement SettingsHeader(Picture shown)
    {
        var back = new Flat(Symbol(Chevron, 11, theme.Primary), Brushes.Transparent, theme.Hover, 5)
        {
            Padding = new Thickness(7),
            ToolTip = shown.Label("Back"),
            HorizontalAlignment = HorizontalAlignment.Left,
        };
        AutomationProperties.SetName(back, shown.Label("Back"));
        back.Click += (_, _) => GoTo("");
        var title = Text(shown.Label("Settings"), 14, theme.Primary, strong: true);
        title.HorizontalAlignment = HorizontalAlignment.Center;
        var header = new Grid { Margin = new Thickness(6, 6, 6, 6) };
        header.Children.Add(title);
        header.Children.Add(back);
        return header;
    }

    private UIElement Settings(Picture shown)
    {
        var rows = new List<(Service Service, UIElement Row)>();
        var list = new StackPanel { Margin = new Thickness(0, 2, 0, 8) };
        var none = Text(shown.Label("No matches"), 12, theme.Secondary);
        none.Margin = new Thickness(Side, 10, Side, 10);
        list.Children.Add(none);
        // Anything the order does not know yet goes last.
        var place = order.Select((id, index) => (id, index)).ToDictionary(pair => pair.id, pair => pair.index);
        foreach (var service in shown.Services.OrderBy(service => place.GetValueOrDefault(service.Id, int.MaxValue)))
        {
            var row = ServiceRow(shown, service);
            rows.Add((service, row));
            list.Children.Add(row);
        }

        void Filter()
        {
            var found = false;
            foreach (var (service, row) in rows)
            {
                var matches = service.Name.Contains(search.Trim(), StringComparison.CurrentCultureIgnoreCase);
                row.Visibility = matches ? Visibility.Visible : Visibility.Collapsed;
                found |= matches;
            }
            none.Visibility = found ? Visibility.Collapsed : Visibility.Visible;
        }

        var field = new TextBox { Text = search };
        Dress(field);
        var hint = Text(shown.Label("Search"), 12, theme.Secondary);
        hint.Margin = new Thickness(8, 0, 8, 0);
        hint.IsHitTestVisible = false;
        hint.Visibility = search == "" ? Visibility.Visible : Visibility.Collapsed;
        AutomationProperties.SetName(field, shown.Label("Search"));
        ScrollViewer? scroller = null;
        field.TextChanged += (_, _) =>
        {
            search = field.Text;
            scroller?.ScrollToTop();
            hint.Visibility = search == "" ? Visibility.Visible : Visibility.Collapsed;
            Filter();
        };
        Filter();

        var scroll = new ScrollViewer
        {
            Content = list,
            Height = Math.Min(420, Math.Max(200, SystemParameters.WorkArea.Height - 380)),
            VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
            Focusable = false,
        };
        scroller = scroll;
        var wanted = scrolled;
        scroll.Loaded += (_, _) => scroll.ScrollToVerticalOffset(wanted);
        scroll.ScrollChanged += (_, _) =>
        {
            if (scroll.IsLoaded)
            {
                scrolled = scroll.VerticalOffset;
            }
        };

        var parts = new StackPanel();
        parts.Children.Add(Choice(
            shown.Label("Show rings at the edge of the screen"), null, shown.Rail.Shown, core.ShowRail));
        parts.Children.Add(Choice(
            shown.Label("Show this PC's usage on the card"),
            shown.Label("Reads the records your tools keep on this PC and looks up public prices. Costs are estimates."),
            shown.LocalUsage,
            core.SetLocalUsage));
        parts.Children.Add(Divider());
        var heading = Text(shown.Label("Providers"), 14, theme.Primary, strong: true);
        heading.Margin = new Thickness(Side, 9, Side, 0);
        parts.Children.Add(heading);
        parts.Children.Add(new Grid { Margin = new Thickness(Side, 7, Side, 7), Children = { field, hint } });
        parts.Children.Add(scroll);
        return parts;
    }

    private UIElement Choice(string name, string? note, bool on, Action<bool> choose)
    {
        var words = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
        words.Children.Add(Paragraph(name, 14, theme.Primary));
        if (note is not null)
        {
            words.Children.Add(Paragraph(note, 12, theme.Secondary));
        }
        var toggle = new Switch(theme, on) { VerticalAlignment = VerticalAlignment.Center };
        AutomationProperties.SetName(toggle, name);
        toggle.Click += (_, _) => choose(toggle.IsChecked == true);
        var row = Line(words, toggle);
        row.Margin = new Thickness(Side, 8, Side, 8);
        return row;
    }

    private UIElement ServiceRow(Picture shown, Service service)
    {
        var words = new StackPanel();
        words.Children.Add(Text(service.Name, 14, theme.Primary));
        if (service.Detected is { } detected)
        {
            words.Children.Add(Text(detected, 12, theme.Secondary));
        }
        var toggle = new Switch(theme, service.Enabled) { VerticalAlignment = VerticalAlignment.Center };
        AutomationProperties.SetName(toggle, service.Name);
        toggle.Click += (_, _) => core.Enable(service.Id, toggle.IsChecked == true);

        var parts = new StackPanel();
        parts.Children.Add(Line(words, toggle));
        if (service.Enabled)
        {
            Details(shown, service, parts);
        }
        var row = Beside(new Mark(service.Icon, 15, theme.Primary), parts);
        row.Margin = new Thickness(Side, 7, Side, 7);
        return row;
    }

    /// <summary>What a provider that is on needs from the user.</summary>
    private void Details(Picture shown, Service service, StackPanel parts)
    {
        if (service.Sites.Count > 1)
        {
            var sites = new WrapPanel { Margin = new Thickness(0, 6, 0, 0) };
            foreach (var site in service.Sites)
            {
                var choice = Pill(site.Name, prominent: site.Id == service.Site);
                choice.Margin = new Thickness(0, 0, 6, 0);
                choice.Click += (_, _) => core.SetSite(service.Id, site.Id);
                sites.Children.Add(choice);
            }
            parts.Children.Add(sites);
        }

        TextBox? address = null;
        if (service.Needs == "keyAndAddress")
        {
            var draft = service.Id + " address";
            address = new TextBox { Text = drafts.GetValueOrDefault(draft, service.Address) };
            Dress(address);
            AutomationProperties.SetName(address, $"{service.Name} {shown.Label("Server address")}");
            address.TextChanged += (_, _) => drafts[draft] = address.Text;
            parts.Children.Add(Named(shown.Label("Server address"), address));
        }

        PasswordBox? key = null;
        if (service.Needs != "login")
        {
            var name = shown.Label(service.Needs == "cookie" ? "Cookie" : "API key");
            var draft = service.Id + " key";
            key = new PasswordBox { Password = drafts.GetValueOrDefault(draft, "") };
            Dress(key);
            AutomationProperties.SetName(key, $"{service.Name} {name}");
            key.PasswordChanged += (_, _) => drafts[draft] = key.Password;
            parts.Children.Add(Named(service.Saved ?? name, key));
        }

        var note = Paragraph(
            service.Saved is null ? service.Note : shown.Label("Paste a new one to replace what is saved."),
            12,
            theme.Secondary);
        note.Margin = new Thickness(0, 4, 0, 0);
        parts.Children.Add(note);

        if (key is null)
        {
            return;
        }
        PasswordBox entered = key;
        var buttons = new StackPanel { Orientation = Orientation.Horizontal, Margin = new Thickness(0, 7, 0, 2) };
        var save = Pill(shown.Label("Save"), prominent: true);

        void Save()
        {
            if (address is not null)
            {
                core.SetAddress(service.Id, address.Text);
                drafts.Remove(service.Id + " address");
            }
            if (entered.Password.Trim() != "")
            {
                core.SetKey(service.Id, entered.Password);
                entered.Password = "";
            }
            drafts.Remove(service.Id + " key");
        }

        save.Click += (_, _) => Save();
        entered.KeyDown += (_, pressed) =>
        {
            if (pressed.Key == Key.Enter)
            {
                Save();
            }
        };
        buttons.Children.Add(save);
        if (service.Saved is not null)
        {
            var remove = Pill(shown.Label("Remove"), prominent: false);
            remove.Margin = new Thickness(6, 0, 0, 0);
            remove.Click += (_, _) => core.SetKey(service.Id, "");
            buttons.Children.Add(remove);
        }
        parts.Children.Add(buttons);
    }

    private UIElement Named(string name, UIElement field)
    {
        var parts = new StackPanel { Margin = new Thickness(0, 7, 0, 0) };
        var label = Text(name, 12, theme.Secondary);
        label.Margin = new Thickness(0, 0, 0, 3);
        parts.Children.Add(label);
        parts.Children.Add(field);
        return parts;
    }

    private void Dress(Control field)
    {
        field.Background = theme.Field;
        field.Foreground = theme.Primary;
        field.BorderBrush = theme.Edge;
        field.GotKeyboardFocus += (_, _) => field.BorderBrush = theme.Accent;
        field.LostKeyboardFocus += (_, _) => field.BorderBrush = theme.Edge;
        field.Template = field is PasswordBox ? Parts.RoundedPasswordBox : Parts.RoundedTextBox;
        field.FontSize = 12;
        field.Padding = new Thickness(4, 4, 4, 4);
        if (field is TextBoxBase text)
        {
            text.CaretBrush = theme.Primary;
        }
        else if (field is PasswordBox password)
        {
            password.CaretBrush = theme.Primary;
        }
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
