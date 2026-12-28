using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Runtime.InteropServices.WindowsRuntime;
using System.Threading.Tasks;
using Microsoft.UI.Composition.SystemBackdrops;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.Graphics;
using Windows.Graphics.Imaging;

namespace Pulse.Settings;

/// <summary>
/// Laid out as Pulse's settings on the Mac: a search field and the pages on the left, in groups, with a page
/// for each provider; the settings of the chosen page on the right. Which pages there are and what is on them
/// comes from the core.
/// </summary>
internal sealed class SettingsWindow
{
    /// <summary>A line in the list on the left.</summary>
    private sealed class Entry
    {
        public string Key { get; }

        public TextBlock Name { get; } = new() { TextTrimming = TextTrimming.CharacterEllipsis };

        public NavigationViewItem Item { get; }

        public Entry(string key, string icon)
        {
            Key = key;
            // Not the item's own Icon, which cannot draw lines.
            var line = new Grid { ColumnSpacing = 12 };
            line.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
            line.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            line.Children.Add(Marks.Draw(icon, 18));
            Name.VerticalAlignment = VerticalAlignment.Center;
            Grid.SetColumn(Name, 1);
            line.Children.Add(Name);
            Item = new NavigationViewItem { Content = line, Tag = key };
        }

        public void Say(string name)
        {
            Name.Text = name;
            AutomationProperties.SetName(Item, name);
        }
    }

    private readonly Action<object> send;
    private readonly string? shots;
    private readonly Window window = new();
    private readonly Grid root = new();
    private readonly TitleBar bar = new() { Title = "Pulse" };
    private readonly NavigationView pages = new()
    {
        PaneDisplayMode = NavigationViewPaneDisplayMode.Left,
        OpenPaneLength = 250,
        IsBackButtonVisible = NavigationViewBackButtonVisible.Collapsed,
        IsPaneToggleButtonVisible = false,
        IsSettingsVisible = false,
    };
    private readonly InfoBar notice = new() { IsClosable = false, Margin = new Thickness(36, 16, 36, 0) };
    private readonly ContentControl body = new()
    {
        HorizontalContentAlignment = HorizontalAlignment.Stretch,
        VerticalContentAlignment = VerticalAlignment.Stretch,
        IsTabStop = false,
    };
    private readonly AutoSuggestBox find = new() { QueryIcon = new SymbolIcon(Symbol.Find) };
    private readonly NavigationViewItemHeader panel = new();
    private readonly NavigationViewItemHeader application = new();
    private readonly NavigationViewItemHeader enabled = new();
    private readonly NavigationViewItemHeader subscriptions = new();
    private readonly NavigationViewItemHeader api = new();
    private readonly NavigationViewItemHeader extensions = new();
    private readonly NavigationViewItemHeader none = new();
    private readonly Dictionary<string, Entry> entries = new();
    private readonly Dictionary<string, (Grid Element, TextBlock Title, SectionList List)> plain = new();
    private readonly Dictionary<string, ProviderPage> providers = new();

    private RecapWindow? recap;
    /// <summary>The wish for the recap window that has been answered, see <see cref="Tell(RecapView)"/>.</summary>
    private int raised;
    private YearRecapWindow? year;
    private int yearRaised;
    private SetupWindow? setup;
    private int setupRaised;
    /// <summary>What is above every page. The year's banner is made with the chosen font, so not before that.</summary>
    private readonly StackPanel above = new();
    private YearBanner? banner;
    private StarBanner? star;
    /// <summary>Hidden, while the year in review plays by itself.</summary>
    private bool quiet;
    private SpendPage? spend;
    private bool spending;

    private Picture? told;
    private string current = "";
    private bool arranging;
    private bool shown;
    private bool visible = true;
    /// <summary>The account whose page Pulse was last told is open, and whether the replies on it are.</summary>
    private (string? Id, bool Replies) watched;

    /// <param name="send">Takes a command for the core.</param>
    /// <param name="shots">A folder for pictures of the pages, instead of a window to use.</param>
    /// <param name="quiet">Not shown until it is asked for: only the year in review was.</param>
    /// <param name="gone">Called when the window is closed. It must not be told anything after that.</param>
    public SettingsWindow(Action<object> send, string? shots, bool quiet, Action gone)
    {
        this.send = command => Send(command, send);
        this.shots = shots;
        this.quiet = quiet;
        OptionRow.Owner = WinRT.Interop.WindowNative.GetWindowHandle(window);

        if (shots is null && MicaController.IsSupported())
        {
            window.SystemBackdrop = new MicaBackdrop();
        }
        else
        {
            root.Style = Parts.Look("Solid");
        }

        find.TextChanged += (_, _) => Filter();
        find.QuerySubmitted += (_, _) =>
        {
            if (Listed().FirstOrDefault(entry => entry.Item.Visibility == Visibility.Visible) is { } first
                && find.Text.Trim() != "")
            {
                pages.SelectedItem = first.Item;
            }
        };
        pages.AutoSuggestBox = find;
        pages.SelectionChanged += (_, _) =>
        {
            if (!arranging && pages.SelectedItem is NavigationViewItem { Tag: string key })
            {
                current = key;
                Turn();
            }
        };
        var content = Rows();
        Grid.SetRow(body, 1);
        above.Children.Add(notice);
        content.Children.Add(above);
        content.Children.Add(body);
        pages.Content = content;

        root.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        root.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        Grid.SetRow(pages, 1);
        root.Children.Add(bar);
        root.Children.Add(pages);
        var rest = new ContentControl { Width = 0, Height = 0, IsTabStop = true, UseSystemFocusVisuals = false };
        root.Children.Add(rest);
        // A click beside a text field leaves it, as elsewhere in Windows, and so saves what was typed. WinUI
        // keeps the focus where it is.
        root.AddHandler(
            UIElement.PointerPressedEvent, new PointerEventHandler((_, press) => LeaveField(rest, press)), true);
        window.VisibilityChanged += (_, now) =>
        {
            visible = now.Visible;
            Watch();
        };
        window.Closed += (_, _) =>
        {
            gone();
            SignInWindow.Shut();
            recap?.Close();
            year?.Close();
            setup?.Close();
        };
        window.AppWindow.Closing += (_, closing) =>
        {
            if (year is not null || setup is not null)
            {
                // The year in review and the first-run window stay, and the last of them closed ends this
                // program.
                closing.Cancel = true;
                Withdraw();
            }
        };
        window.Content = root;
        window.ExtendsContentIntoTitleBar = true;
        window.SetTitleBar(bar);
        var icon = Path.Combine(AppContext.BaseDirectory, "Pulse.ico");
        window.AppWindow.SetIcon(icon);
        bar.IconSource = new ImageIconSource { ImageSource = new BitmapImage(new Uri(icon)) };
        Place();
    }

    private void LeaveField(Control rest, PointerRoutedEventArgs press)
    {
        if (FocusManager.GetFocusedElement(root.XamlRoot) is not TextBox field)
        {
            return;
        }
        for (var under = press.OriginalSource as DependencyObject; under is not null; under = VisualTreeHelper.GetParent(under))
        {
            if (under == field)
            {
                return;
            }
        }
        rest.Focus(FocusState.Programmatic);
    }

    private static Grid Rows()
    {
        var grid = new Grid();
        grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        grid.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        return grid;
    }

    // ---- What Pulse says

    public void Tell(Picture now)
    {
        var before = told;
        // Whether Pulse opens at login is for Windows to say.
        now = now with { Pages = now.Pages.Select(Local).ToList() };
        // A link's page is gone to once, not each time this picture is shown again. "setup" is for Pulse,
        // which opens the first-run window.
        var asked = now.Open == "setup" ? null : now.Open;
        told = now with { Open = null };
        if (!shown && now.Font is { } font)
        {
            Parts.Face = new FontFamily(font);
        }
        Name(now);
        notice.Message = now.Notice ?? "";
        notice.IsOpen = now.Notice is not null;
        if (banner is null)
        {
            banner = new YearBanner(send);
            above.Children.Insert(0, banner.Element);
        }
        banner.Tell(now.Year);
        if (star is null)
        {
            star = new StarBanner(send);
            above.Children.Add(star.Element);
        }
        star.Tell(now.Star, !quiet);
        Arrange(now);
        Filter();
        // Not only the page on show: the person may have moved on while they were signing in.
        foreach (var service in now.Services)
        {
            SignInWindow.Hear(service.Id, service.Web);
        }
        if (shown)
        {
            Turn();
            Follow(before, now);
            if (asked is not null)
            {
                find.Text = "";
                Select(asked);
            }
            return;
        }
        shown = true;
        if (now.Services.Select(service => service.Web).FirstOrDefault(web => web is not null) is { } sample)
        {
            SignInWindow.Sweep(sample.Folder);
        }
        // With nothing switched on yet, the first thing to do is to choose a provider.
        var begin = now.Accounts.Count == 0 ? now.Services.FirstOrDefault()?.Id : null;
        Select(asked ?? (begin is null ? now.Pages[0].Id : $"provider {begin}"));
        if (quiet)
        {
            return;
        }
        window.Activate();
        if (shots is null)
        {
            ComeForward();
        }
        else
        {
            _ = Shoot(shots, now);
        }
    }

    private static SettingsPage Local(SettingsPage page) => page with
    {
        Sections = page.Sections.Select(section => section with
        {
            Rows = section.Rows.Select(
                row => row.Id == "openAtLogin" ? row with { Value = Login.On ? "on" : "off" } : row).ToList(),
        }).ToList(),
    };

    private void Send(object command, Action<object> core)
    {
        // The recap is a window of this program, which the core is asked to fill.
        if (command.GetType().GetProperty("id")?.GetValue(command) is "openRecap")
        {
            core(new { @do = "recap", id = "open", value = "" });
            return;
        }
        // Going to another page is the window's own doing.
        if (command.GetType().GetProperty("id")?.GetValue(command) is "showExtension")
        {
            Select($"provider {command.GetType().GetProperty("account")?.GetValue(command)}");
            return;
        }
        if (command.GetType().GetProperty("id")?.GetValue(command) is "openAtLogin")
        {
            Login.Set(command.GetType().GetProperty("value")?.GetValue(command) is "on");
            if (told is not null)
            {
                Tell(told);
            }
            return;
        }
        core(command);
    }

    private void Name(Picture now)
    {
        root.Language = now.Language;
        window.Title = $"Pulse – {now.Label("Settings")}";
        bar.Subtitle = now.Label("Settings");
        find.PlaceholderText = now.Label("Search");
        AutomationProperties.SetName(find, now.Label("Search"));
        panel.Content = now.Label("Panel");
        application.Content = now.Label("Application");
        enabled.Content = now.Label("Enabled");
        subscriptions.Content = now.Label("Subscriptions");
        api.Content = now.Label("API and pay-as-you-go");
        extensions.Content = now.Label("Extensions");
        none.Content = now.Label("No matches");
        foreach (var page in now.Pages)
        {
            Known(page.Id, page.Icon).Say(page.Title);
        }
        foreach (var service in now.Services)
        {
            Known($"provider {service.Id}", service.Icon).Say(service.Name);
        }
    }

    private Entry Known(string key, string icon)
    {
        if (!entries.TryGetValue(key, out var entry))
        {
            entries[key] = entry = new Entry(key, icon);
        }
        return entry;
    }

    private IEnumerable<Entry> Listed() =>
        pages.MenuItems.Concat(pages.FooterMenuItems).OfType<NavigationViewItem>().Select(item => entries[(string)item.Tag]);

    /// <summary>The list on the left. Only what is in the wrong place is moved, so that it does not scroll away.</summary>
    private void Arrange(Picture now)
    {
        IEnumerable<object> Pages(string place) =>
            now.Pages.Where(page => page.Place == place).Select(page => (object)entries[page.Id].Item);
        IEnumerable<object> Services(Func<Service, bool> which) =>
            now.Services.Where(which).Select(service => (object)entries[$"provider {service.Id}"].Item);

        var wanted = new List<object> { none, panel };
        wanted.AddRange(Pages("panel"));
        wanted.Add(application);
        wanted.AddRange(Pages("application"));
        wanted.Add(enabled);
        // Extensions are programs somebody added, listed apart whether on or off.
        wanted.AddRange(Services(service => service.Enabled && service.Needs != "extension"));
        wanted.Add(subscriptions);
        wanted.AddRange(Services(service => !service.Enabled && !service.Api && service.Needs != "extension"));
        wanted.Add(api);
        wanted.AddRange(Services(service => !service.Enabled && service.Api));
        wanted.Add(extensions);
        wanted.AddRange(Pages("extensions"));
        wanted.AddRange(Services(service => service.Needs == "extension"));

        arranging = true;
        var moved = Put(pages.MenuItems, wanted) | Put(pages.FooterMenuItems, Pages("end").ToList());
        if (moved && entries.TryGetValue(current, out var chosen) && Listed().Contains(chosen))
        {
            pages.SelectedItem = null;
            pages.SelectedItem = chosen.Item;
        }
        arranging = false;
    }

    private static bool Put(IList<object> items, List<object> wanted)
    {
        var moved = false;
        for (var at = 0; at < wanted.Count; at++)
        {
            if (at < items.Count && ReferenceEquals(items[at], wanted[at]))
            {
                continue;
            }
            moved = true;
            if (at + 1 < items.Count && ReferenceEquals(items[at + 1], wanted[at]))
            {
                // Only this one goes further down.
                items.RemoveAt(at);
                continue;
            }
            items.Remove(wanted[at]);
            items.Insert(at, wanted[at]);
        }
        while (items.Count > wanted.Count)
        {
            items.RemoveAt(items.Count - 1);
            moved = true;
        }
        return moved;
    }

    /// <summary>A page is found by its name and by the settings on it, a provider by its name.</summary>
    private void Filter()
    {
        if (told is null)
        {
            return;
        }
        var search = find.Text.Trim();
        bool Says(string? text) => text?.Contains(search, StringComparison.CurrentCultureIgnoreCase) ?? false;
        var found = told.Pages
            .Where(page => Says(page.Title)
                || page.Sections.Any(section => section.Rows.Any(row => row.Kind != "order" && Says(row.Name))))
            .Select(page => page.Id)
            .Concat(told.Services.Where(service => Says(service.Name)).Select(service => $"provider {service.Id}"))
            .ToHashSet();

        NavigationViewItemHeader? header = null;
        var any = false;
        void Close() => Show(header, any);
        foreach (var item in pages.MenuItems)
        {
            if (item is NavigationViewItemHeader next)
            {
                Close();
                (header, any) = (next, false);
            }
            else if (item is NavigationViewItem { Tag: string key } entry)
            {
                var matches = found.Contains(key);
                Show(entry, matches);
                any |= matches;
            }
        }
        Close();
        foreach (var item in pages.FooterMenuItems.OfType<NavigationViewItem>())
        {
            Show(item, found.Contains((string)item.Tag));
        }
        Show(none, found.Count == 0);
    }

    private static void Show(UIElement? element, bool visible)
    {
        if (element is not null)
        {
            element.Visibility = visible ? Visibility.Visible : Visibility.Collapsed;
        }
    }

    private void Select(string key)
    {
        if (entries.TryGetValue(key, out var entry))
        {
            pages.SelectedItem = entry.Item;
        }
    }

    /// <summary>An account that has just been added is shown. In place of one that has been removed, the first page is.</summary>
    private void Follow(Picture? before, Picture now)
    {
        if (before is null)
        {
            return;
        }
        var known = before.Services.Select(service => service.Id).ToHashSet();
        // Not an extension found by looking again, which nobody added here.
        if (now.Services.FirstOrDefault(
                one => one.Id.Contains('#') && one.Needs != "extension" && !known.Contains(one.Id)) is { } added)
        {
            Select($"provider {added.Id}");
        }
        else if (known.Any(id => $"provider {id}" == current) && now.Services.All(one => $"provider {one.Id}" != current))
        {
            providers.Remove(current["provider ".Length..]);
            entries.Remove(current);
            Select(now.Pages[0].Id);
        }
    }

    /// <summary>Draws the chosen page. A page that has been open is kept, with what was typed into it.</summary>
    private void Turn()
    {
        if (told is null)
        {
            return;
        }
        if (told.Services.FirstOrDefault(one => $"provider {one.Id}" == current) is { } service)
        {
            if (!providers.TryGetValue(service.Id, out var provider))
            {
                providers[service.Id] = provider = new ProviderPage(service, send, Watch);
            }
            provider.Tell(told, service);
            Open(provider.Element);
        }
        else if (told.Pages.FirstOrDefault(one => one.Id == current) is { } page)
        {
            if (!plain.TryGetValue(page.Id, out var drawn))
            {
                var title = Parts.Text(page.Title, "TitleTextBlockStyle");
                var list = new SectionList(send);
                plain[page.Id] = drawn = (
                    page.Id == "spend" ? Spending(title, list) : Parts.Page(title, list.Element), title, list);
            }
            drawn.Title.Text = page.Title;
            drawn.List.Tell(page.Sections);
            Open(drawn.Element);
        }
        Watch();
        if (spend is not null && spending != (current == "spend"))
        {
            // The core works the page out only while it is looked at.
            spending = !spending;
            if (spending)
            {
                spend.Open();
            }
            else
            {
                spend.Close();
            }
        }
    }

    private Grid Spending(TextBlock title, SectionList list)
    {
        spend = new SpendPage(send, list.Element);
        var page = Parts.Page(title, list.Element, spend.Element);
        spend.Scroll = page.Children.OfType<ScrollViewer>().First();
        return page;
    }

    /// <summary>What the recap window shows. It is opened the first time, and brought forward when it is
    /// asked for again; a line that was on its way when it was closed opens nothing.</summary>
    public void Tell(RecapView now)
    {
        var wanted = now.Raised > raised;
        if (wanted)
        {
            raised = now.Raised;
            recap ??= new RecapWindow(send, () =>
            {
                recap = null;
                send(new { @do = "recap", id = "close", value = "" });
            });
        }
        recap?.Tell(now);
        if (wanted)
        {
            recap?.Show();
        }
    }

    /// <summary>The same for the window that plays the year in review.</summary>
    public void Tell(YearView now)
    {
        var wanted = now.Raised > yearRaised;
        if (wanted)
        {
            yearRaised = now.Raised;
            year ??= new YearRecapWindow(send, () =>
            {
                year = null;
                send(new { @do = "yearRecap", id = "close", value = "" });
            }, EndIfAlone);
        }
        year?.Tell(now);
        if (wanted)
        {
            year?.Show();
        }
    }

    /// <summary>The same for the first-run window. No view closes it: a service was switched on here.</summary>
    public void Tell(SetupView? now)
    {
        if (now is null)
        {
            setup?.Close();
            return;
        }
        if (now.Raised <= setupRaised)
        {
            return;
        }
        setupRaised = now.Raised;
        setup ??= new SetupWindow(send, shots is not null, () =>
        {
            setup = null;
            send(new { @do = "setup", id = "close", value = "" });
            window.DispatcherQueue.TryEnqueue(EndIfAlone);
        });
        setup.Tell(now);
        setup.Show();
    }

    /// <summary>With the settings never shown, the last window closed ends the program.</summary>
    private void EndIfAlone()
    {
        if (quiet && year is null && setup is null)
        {
            window.Close();
            window.DispatcherQueue.TryEnqueue(() => Application.Current.Exit());
        }
    }

    private void Withdraw()
    {
        quiet = true;
        SignInWindow.Shut();
        recap?.Close();
        if (spending)
        {
            spending = false;
            spend?.Close();
        }
        window.AppWindow.Hide();
    }

    /// <summary>What is on the Token spend page, which comes beside the picture.</summary>
    public void Tell(Spend? page)
    {
        if (spending)
        {
            spend?.Tell(page);
        }
    }

    /// <summary>Pulse works out what is only on a provider's page while that page can be seen.</summary>
    private void Watch()
    {
        var id = current.StartsWith("provider ", StringComparison.Ordinal) ? current["provider ".Length..] : null;
        if (watched.Id is { } before && before != id && providers.TryGetValue(before, out var left))
        {
            left.Insight.Leave();
        }
        var page = visible && id is not null && providers.TryGetValue(id, out var open) ? open : null;
        var wanted = (Id: page is null ? null : id, Replies: page?.Insight.Replies ?? false);
        if (wanted != watched)
        {
            watched = wanted;
            send(new { @do = "watch", id = wanted.Id, replies = wanted.Replies });
        }
    }

    public void Tell(PageDetail detail)
    {
        if (current == $"provider {detail.Detail}" && providers.TryGetValue(detail.Detail, out var page))
        {
            page.Insight.Tell(detail);
        }
    }

    private void Open(Grid page)
    {
        if (!ReferenceEquals(body.Content, page))
        {
            body.Content = page;
        }
    }

    // ---- The window

    public void ComeForward()
    {
        var hidden = quiet;
        quiet = false;
        if (!shown)
        {
            return;
        }
        if (hidden)
        {
            star?.Tell(told?.Star, true);
            Turn();
        }
        Bring(window);
    }

    /// <summary>In front of the other windows, also those of other programs.</summary>
    internal static void Bring(Window window)
    {
        window.AppWindow.Show();
        if (window.AppWindow.Presenter is OverlappedPresenter { State: OverlappedPresenterState.Minimized } presenter)
        {
            presenter.Restore();
        }
        window.Activate();
        if (!SetForegroundWindow(WinRT.Interop.WindowNative.GetWindowHandle(window))
            && window.AppWindow.Presenter is OverlappedPresenter front)
        {
            // Windows may refuse after a click on a notification, and then only flashes the taskbar.
            // In front of the other windows for a moment, and left on top of them.
            front.IsAlwaysOnTop = true;
            front.IsAlwaysOnTop = false;
        }
    }

    /// <summary>In the middle of the screen, and never larger than it.</summary>
    private void Place()
    {
        var scale = Scale(window);
        var area = DisplayArea.GetFromWindowId(window.AppWindow.Id, DisplayAreaFallback.Nearest).WorkArea;
        var wide = Math.Min((int)(980 * scale), area.Width);
        var tall = Math.Min((int)(700 * scale), area.Height);
        window.AppWindow.MoveAndResize(
            new RectInt32(area.X + (area.Width - wide) / 2, area.Y + (area.Height - tall) / 2, wide, tall));
        if (window.AppWindow.Presenter is OverlappedPresenter presenter)
        {
            presenter.PreferredMinimumWidth = Math.Min((int)(700 * scale), area.Width);
            presenter.PreferredMinimumHeight = Math.Min((int)(420 * scale), area.Height);
        }
    }

    internal static double Scale(Window window) =>
        GetDpiForWindow(WinRT.Interop.WindowNative.GetWindowHandle(window)) / 96.0;

    [DllImport("user32.dll")]
    private static extern uint GetDpiForWindow(IntPtr window);

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool SetForegroundWindow(IntPtr window);

    // ---- Pictures of the pages, for checking the design

    private async Task Shoot(string folder, Picture now)
    {
        try
        {
            Directory.CreateDirectory(folder);
            var chosen = now.Pages.Select(page => (Key: page.Id, Name: page.Id)).ToList();
            foreach (var needs in new[] { "login", "key", "cookie", "signIn" })
            {
                if (now.Services.FirstOrDefault(one => one.Enabled && one.Needs == needs) is { } service)
                {
                    chosen.Add(($"provider {service.Id}", $"provider-{needs}"));
                }
            }
            if (now.Services.FirstOrDefault(one => one.Needs == "extension") is { } added)
            {
                chosen.Add(($"provider {added.Id}", "provider-extension"));
            }
            // An account whose robot has a colour of its own, which shows every row it has.
            if (now.Services.FirstOrDefault(one => one.Enabled && one.Rows.Any(row => row.Id == "robotInk")) is { } wearing)
            {
                chosen.Add(($"provider {wearing.Id}", "provider-robot"));
            }
            if (now.Services.FirstOrDefault(one => one.Enabled && one.Id == "qoder") is { } qoder)
            {
                chosen.Add(($"provider {qoder.Id}", "provider-credits"));
            }
            if (now.Services.FirstOrDefault(one => one.Enabled && one.Id == "deepSeek") is { } console)
            {
                chosen.Add(($"provider {console.Id}", "provider-console"));
            }
            foreach (var theme in new[] { ElementTheme.Light, ElementTheme.Dark })
            {
                root.RequestedTheme = theme;
                foreach (var (key, name) in chosen)
                {
                    Select(key);
                    await Task.Delay(600);
                    var look = theme.ToString().ToLowerInvariant();
                    if (key == "spend" && spend is not null)
                    {
                        await ShootSpend(spend, folder, look);
                        continue;
                    }
                    await Save(Path.Combine(folder, $"settings-{name}-{look}.png"));
                }
            }
            await ShootInsight(folder, now);
            await ShootStarter(folder, now);
            await ShootSignIn(folder, now);
            await ShootRecap(folder);
            await ShootYear(folder);
            await ShootSetup(folder);
            find.Text = "code";
            await Task.Delay(600);
            await Save(Path.Combine(folder, "settings-search-dark.png"));
        }
        catch (Exception problem)
        {
            Trouble.End("taking pictures", problem);
        }
        Application.Current.Exit();
    }

    /// <summary>The lower half of a provider's page with everything open, and of one whose status can't be read.</summary>
    private async Task ShootInsight(string folder, Picture now)
    {
        foreach (var (id, screens) in new[] { ("claudeCode", 5), ("deepSeek", 2) })
        {
            if (now.Services.All(one => one.Id != id || !one.Enabled))
            {
                continue;
            }
            Select($"provider {id}");
            await Task.Delay(1500);
            providers[id].Insight.Pose();
            await Task.Delay(1200);
            var scroll = providers[id].Element.Children.OfType<ScrollViewer>().First();
            for (var screen = 1; screen <= screens; screen++)
            {
                scroll.ChangeView(null, screen * scroll.ViewportHeight * 0.9, null, true);
                await Task.Delay(500);
                await Save(Path.Combine(folder, $"settings-insight-{id}-{screen}-dark.png"));
            }
        }
    }

    /// <summary>What the window starter's switch asks, on a provider where it is still off.</summary>
    private async Task ShootStarter(string folder, Picture now)
    {
        foreach (var service in now.Services.Where(one => one.Enabled))
        {
            var row = service.Groups.SelectMany(group => group.Rows)
                .FirstOrDefault(one => one.Kind == "confirm" && one.Value == "off");
            if (row is null)
            {
                continue;
            }
            Select($"provider {service.Id}");
            await Task.Delay(600);
            var dialog = OptionRow.Confirmation(row, root);
            var answered = dialog.ShowAsync();
            await Task.Delay(800);
            await Save(Path.Combine(folder, "settings-starter-confirm-dark.png"), dialog);
            dialog.Hide();
            await answered;
            return;
        }
    }

    /// <summary>The recap window, and every card of a month, a year, a day and a week.</summary>
    private async Task ShootRecap(string folder)
    {
        send(new { @do = "recap", id = "open", value = "" });
        foreach (var kind in new[] { "month", "year", "day", "week" })
        {
            if (kind == "day")
            {
                // Yesterday, which the sample always has work in; the week is then the one holding it.
                var yesterday = DateTime.Today.AddDays(-1).ToString("yyyy-MM-dd", CultureInfo.InvariantCulture);
                send(new { @do = "recap", id = "open", value = yesterday });
            }
            else
            {
                send(new { @do = "recap", id = "kind", value = kind });
            }
            for (var wait = 0; wait < 100; wait++)
            {
                await Task.Delay(200);
                if (recap?.Told is { State: "ready", Cards.Count: > 0 } seen && seen.Kind == kind)
                {
                    break;
                }
            }
            if (recap is not { Told.State: "ready" } drawn)
            {
                throw new InvalidOperationException($"No recap of a {kind} came.");
            }
            await Task.Delay(600);
            await drawn.ShootWindow(Path.Combine(folder, $"recap-window-{kind}.png"));
            await drawn.Shoot(folder);
        }
        recap?.Close();
    }

    private async Task ShootYear(string folder)
    {
        send(new { @do = "yearRecap", id = "open", value = "" });
        for (var wait = 0; wait < 150 && year is not { Plays: true }; wait++)
        {
            await Task.Delay(200);
        }
        if (year is not { Plays: true } playing)
        {
            throw new InvalidOperationException("The year in review did not come.");
        }
        await playing.Shoot(folder);
        playing.Close();
    }

    private async Task ShootSetup(string folder)
    {
        send(new { @do = "setup", id = "sample", value = "" });
        for (var wait = 0; wait < 100 && setup is null; wait++)
        {
            await Task.Delay(200);
        }
        if (setup is not { } drawn)
        {
            throw new InvalidOperationException("The first-run window did not come.");
        }
        await Task.Delay(600);
        await drawn.Shoot(folder);
        drawn.Close();
    }

    /// <summary>Every agent, one of them and one model, each from its top to its end.</summary>
    private async Task ShootSpend(SpendPage page, string folder, string look)
    {
        await page.Ready();
        await Down("spend");
        if (await page.Deeper("agents"))
        {
            await Down("spend-agent");
            if (await page.Deeper("models"))
            {
                await Down("spend-model");
            }
        }
        await page.Return();

        async Task Down(string name)
        {
            for (var part = 1; part <= 8; part++)
            {
                await Task.Delay(400);
                await Save(Path.Combine(folder, $"settings-{name}-{part}-{look}.png"));
                if (page.Scroll is not { } scroll || scroll.VerticalOffset >= scroll.ScrollableHeight - 1)
                {
                    break;
                }
                scroll.ChangeView(null, scroll.VerticalOffset + scroll.ViewportHeight * 0.9, null, true);
            }
        }
    }

    /// <summary>The sign-in window over an empty page, which also shows that WebView2 starts.</summary>
    private async Task ShootSignIn(string folder, Picture now)
    {
        var service = now.Services.FirstOrDefault(one => one.Enabled && one.Web is not null);
        if (service?.Web is not { } offer)
        {
            return;
        }
        SignInWindow.Show(offer with { Url = "about:blank" }, service.Id, _ => { });
        await Task.Delay(4000);
        if (SignInWindow.Drawn is { } drawn)
        {
            await Save(Path.Combine(folder, "settings-sign-in-window-dark.png"), drawn);
        }
        SignInWindow.Shut();
        await Task.Delay(2000);
    }

    private Task Save(string file) => Save(file, root);

    internal static async Task Save(string file, UIElement drawn)
    {
        var bitmap = new RenderTargetBitmap();
        await bitmap.RenderAsync(drawn);
        var pixels = (await bitmap.GetPixelsAsync()).ToArray();
        using var stream = File.Create(file);
        var encoder = await BitmapEncoder.CreateAsync(BitmapEncoder.PngEncoderId, stream.AsRandomAccessStream());
        encoder.SetPixelData(
            BitmapPixelFormat.Bgra8, BitmapAlphaMode.Premultiplied,
            (uint)bitmap.PixelWidth, (uint)bitmap.PixelHeight, 96, 96, pixels);
        await encoder.FlushAsync();
    }
}
