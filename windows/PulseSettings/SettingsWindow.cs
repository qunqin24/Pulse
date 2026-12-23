using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Runtime.InteropServices.WindowsRuntime;
using System.Threading.Tasks;
using Microsoft.UI.Composition.SystemBackdrops;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.Graphics;
using Windows.Graphics.Imaging;

namespace Pulse.Settings;

/// <summary>Laid out as Windows' own Settings: the pages on the left, cards on the right.</summary>
internal sealed class SettingsWindow
{
    private const string Source = "https://github.com/qunqin24/Pulse";

    private readonly Action<object> send;
    private readonly string? shots;
    private readonly Window window = new();
    private readonly Grid root = new();
    private readonly TitleBar bar = new() { Title = "Pulse" };
    private readonly NavigationView pages = new()
    {
        PaneDisplayMode = NavigationViewPaneDisplayMode.Left,
        OpenPaneLength = 220,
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
    private readonly NavigationViewItem providersItem = Item("\uE71D");
    private readonly NavigationViewItem generalItem = Item("\uE713");
    private readonly NavigationViewItem aboutItem = Item("\uE946");
    private readonly TextBlock none = Parts.Text("", "Note");
    private readonly StackPanel list = new();
    private readonly List<ServiceRow> rows = new();
    private readonly Choice rail;
    private readonly Choice localUsage;

    private string language = "";
    private string search = "";
    private UIElement? providers;
    private UIElement? general;
    private UIElement? about;
    private bool shown;

    /// <param name="send">Takes a command for the core.</param>
    /// <param name="shots">A folder for pictures of the pages, instead of a window to use.</param>
    public SettingsWindow(Action<object> send, string? shots)
    {
        this.send = send;
        this.shots = shots;
        rail = new Choice(false, on => send(new { @do = "showRail", on }));
        localUsage = new Choice(false, on => send(new { @do = "localUsage", on }));

        if (shots is null && MicaController.IsSupported())
        {
            window.SystemBackdrop = new MicaBackdrop();
        }
        else
        {
            root.Style = Parts.Look("Solid");
        }

        pages.MenuItems.Add(providersItem);
        pages.MenuItems.Add(generalItem);
        pages.FooterMenuItems.Add(aboutItem);
        pages.SelectionChanged += (_, _) => Turn();
        var content = Rows();
        Grid.SetRow(body, 1);
        content.Children.Add(notice);
        content.Children.Add(body);
        pages.Content = content;

        root.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        root.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        Grid.SetRow(pages, 1);
        root.Children.Add(bar);
        root.Children.Add(pages);
        window.Content = root;
        window.ExtendsContentIntoTitleBar = true;
        window.SetTitleBar(bar);
        var icon = Path.Combine(AppContext.BaseDirectory, "Pulse.ico");
        window.AppWindow.SetIcon(icon);
        bar.IconSource = new ImageIconSource { ImageSource = new BitmapImage(new Uri(icon)) };
        Place();
    }

    private static Grid Rows()
    {
        var grid = new Grid();
        grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        grid.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        return grid;
    }

    private static NavigationViewItem Item(string glyph) => new() { Icon = new FontIcon { Glyph = glyph } };

    // ---- What Pulse says

    public void Tell(Picture told)
    {
        if (told.Language != language)
        {
            language = told.Language;
            Name(told);
        }
        notice.Message = told.Notice ?? "";
        notice.IsOpen = told.Notice is not null;
        rail.Tell(told.Rail.Shown);
        localUsage.Tell(told.LocalUsage);
        TellServices(told);
        if (!shown)
        {
            shown = true;
            pages.SelectedItem = providersItem;
            window.Activate();
            if (shots is null)
            {
                ComeForward();
            }
            else
            {
                _ = Shoot(shots);
            }
        }
    }

    /// <summary>The fixed texts. The language does not change while Pulse runs, but it arrives late.</summary>
    private void Name(Picture told)
    {
        root.Language = told.Language;
        window.Title = $"Pulse – {told.Label("Settings")}";
        bar.Subtitle = told.Label("Settings");
        providersItem.Content = told.Label("Providers");
        generalItem.Content = told.Label("General");
        aboutItem.Content = told.Label("About");

        var find = new AutoSuggestBox
        {
            PlaceholderText = told.Label("Search"),
            QueryIcon = new SymbolIcon(Symbol.Find),
            Width = 300,
            HorizontalAlignment = HorizontalAlignment.Left,
        };
        AutomationProperties.SetName(find, told.Label("Search"));
        find.TextChanged += (_, _) =>
        {
            search = find.Text.Trim();
            Filter();
        };
        none.Text = told.Label("No matches");
        providers = Parts.Page(Title(told.Label("Providers")), find, list);

        var choices = new StackPanel();
        choices.Children.Add(Option(rail, told.Label("Show rings at the edge of the screen"), null));
        choices.Children.Add(Option(
            localUsage,
            told.Label("Show this PC's usage on the card"),
            told.Label("Reads the records your tools keep on this PC and looks up public prices. Costs are estimates.")));
        general = Parts.Page(Title(told.Label("General")), null, choices);

        var version = Assembly.GetExecutingAssembly().GetCustomAttribute<AssemblyInformationalVersionAttribute>();
        var facts = new StackPanel();
        facts.Children.Add(Parts.Card(
            Parts.Line(
                null,
                "Pulse",
                $"{told.Label("Version")} {version?.InformationalVersion}",
                new HyperlinkButton { Content = told.Label("Source code"), NavigateUri = new Uri(Source) }),
            new Thickness(16, 12, 16, 12)));
        about = Parts.Page(Title(told.Label("About")), null, facts);
        Turn();
    }

    private static TextBlock Title(string text) => Parts.Text(text, "TitleTextBlockStyle");

    private static Border Option(Choice choice, string name, string? note)
    {
        choice.Name(name);
        return Parts.Card(Parts.Line(null, name, note, choice.Toggle), new Thickness(16, 12, 16, 12));
    }

    private void TellServices(Picture told)
    {
        if (!rows.Select(row => row.Id).Order().SequenceEqual(told.Services.Select(service => service.Id).Order()))
        {
            // Those in use come first. Then the order stays, so that a switch does not move under the pointer.
            rows.Clear();
            list.Children.Clear();
            list.Children.Add(none);
            foreach (var service in told.Services.OrderByDescending(service => service.Enabled))
            {
                var row = new ServiceRow(told, service, send);
                rows.Add(row);
                list.Children.Add(row.Element);
            }
            Filter();
            return;
        }
        var now = told.Services.ToDictionary(service => service.Id);
        foreach (var row in rows)
        {
            row.Tell(told, now[row.Id]);
        }
    }

    private void Filter()
    {
        var found = false;
        foreach (var row in rows)
        {
            var matches = row.Matches(search);
            row.Element.Visibility = matches ? Visibility.Visible : Visibility.Collapsed;
            found |= matches;
        }
        none.Visibility = found ? Visibility.Collapsed : Visibility.Visible;
    }

    private void Turn()
    {
        var item = pages.SelectedItem as NavigationViewItem;
        body.Content = item == generalItem ? general : item == aboutItem ? about : providers;
    }

    // ---- The window

    public void ComeForward()
    {
        if (!shown)
        {
            return;
        }
        if (window.AppWindow.Presenter is OverlappedPresenter { State: OverlappedPresenterState.Minimized } presenter)
        {
            presenter.Restore();
        }
        window.Activate();
        SetForegroundWindow(WinRT.Interop.WindowNative.GetWindowHandle(window));
    }

    /// <summary>In the middle of the screen, and never larger than it.</summary>
    private void Place()
    {
        var scale = GetDpiForWindow(WinRT.Interop.WindowNative.GetWindowHandle(window)) / 96.0;
        var area = DisplayArea.GetFromWindowId(window.AppWindow.Id, DisplayAreaFallback.Nearest).WorkArea;
        var wide = Math.Min((int)(960 * scale), area.Width);
        var tall = Math.Min((int)(700 * scale), area.Height);
        window.AppWindow.MoveAndResize(
            new RectInt32(area.X + (area.Width - wide) / 2, area.Y + (area.Height - tall) / 2, wide, tall));
        if (window.AppWindow.Presenter is OverlappedPresenter presenter)
        {
            presenter.PreferredMinimumWidth = Math.Min((int)(640 * scale), area.Width);
            presenter.PreferredMinimumHeight = Math.Min((int)(420 * scale), area.Height);
        }
    }

    [DllImport("user32.dll")]
    private static extern uint GetDpiForWindow(IntPtr window);

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool SetForegroundWindow(IntPtr window);

    // ---- Pictures of the pages, for checking the design

    private async Task Shoot(string folder)
    {
        try
        {
            Directory.CreateDirectory(folder);
            foreach (var theme in new[] { ElementTheme.Light, ElementTheme.Dark })
            {
                root.RequestedTheme = theme;
                foreach (var (item, name) in new[] { (providersItem, "providers"), (generalItem, "general"), (aboutItem, "about") })
                {
                    pages.SelectedItem = item;
                    await Task.Delay(700);
                    await Save(Path.Combine(folder, $"settings-{name}-{theme.ToString().ToLowerInvariant()}.png"));
                }
            }
            pages.SelectedItem = providersItem;
            if (rows.Select(row => row.Element.Child).OfType<Expander>().FirstOrDefault() is { } first)
            {
                first.IsExpanded = true;
                await Task.Delay(1000);
                await Save(Path.Combine(folder, "settings-unfolded-dark.png"));
            }
        }
        catch (Exception problem)
        {
            Trouble.End("taking pictures", problem);
        }
        Application.Current.Exit();
    }

    private async Task Save(string file)
    {
        var bitmap = new RenderTargetBitmap();
        await bitmap.RenderAsync(root);
        var pixels = (await bitmap.GetPixelsAsync()).ToArray();
        using var stream = File.Create(file);
        var encoder = await BitmapEncoder.CreateAsync(BitmapEncoder.PngEncoderId, stream.AsRandomAccessStream());
        encoder.SetPixelData(
            BitmapPixelFormat.Bgra8, BitmapAlphaMode.Premultiplied,
            (uint)bitmap.PixelWidth, (uint)bitmap.PixelHeight, 96, 96, pixels);
        await encoder.FlushAsync();
    }
}
