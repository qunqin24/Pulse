using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text.Json;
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
using Windows.System;

namespace Pulse.Settings;

/// <summary>
/// The usage recap, as the Mac lays it out: one card at a time on the left, the period and the pictures on
/// the right. The core says what there is; this draws it and sends back what was chosen.
/// </summary>
internal sealed class RecapWindow
{
    private const double Narrowest = 780;
    private const double Lowest = 620;

    private readonly Window window = new();
    private readonly Grid root = new();
    private readonly Grid stage = new();
    /// <summary>Where a card is laid out at its own size to be made a picture: in the window, and far
    /// outside what of it is seen.</summary>
    private readonly Canvas easel = new()
    {
        HorizontalAlignment = HorizontalAlignment.Left,
        VerticalAlignment = VerticalAlignment.Top,
        IsHitTestVisible = false,
    };
    private readonly Viewbox shown = new() { Margin = new Thickness(8, 0, 8, 0) };
    private readonly StackPanel dots = new()
    {
        Orientation = Orientation.Horizontal,
        Spacing = 6,
        HorizontalAlignment = HorizontalAlignment.Center,
    };
    private readonly TextBlock caption = Parts.Text("", "Note");
    private readonly Button previous = Chevron("\uE76B");
    private readonly Button next = Chevron("\uE76C");
    private readonly Grid cards = new();
    private readonly StackPanel state = new()
    {
        Spacing = 10,
        MaxWidth = 360,
        HorizontalAlignment = HorizontalAlignment.Center,
        VerticalAlignment = VerticalAlignment.Center,
    };
    private readonly TextBlock stateHeading = Parts.Text("", "SubtitleTextBlockStyle");
    private readonly TextBlock stateDetail = Parts.Text("", "Note");
    private readonly ProgressBar progress = new() { Width = 220, Maximum = 1 };
    private readonly TextBlock step = Parts.Text("", "Note");
    private readonly Button stateButton = new() { HorizontalAlignment = HorizontalAlignment.Center };

    private readonly TextBlock periodHead = Parts.Text("", "BodyStrongTextBlockStyle");
    private readonly RadioButtons kinds = new() { MaxColumns = 2 };
    private readonly ComboBox periods = new() { HorizontalAlignment = HorizontalAlignment.Stretch };
    private readonly Button earlier = Chevron("\uE76B");
    private readonly Button later = Chevron("\uE76C");
    private readonly TextBlock priceHead = Parts.Text("", "BodyStrongTextBlockStyle");
    private readonly TextBox price = new() { Width = 96 };
    private readonly TextBlock priceNote = Parts.Text("", "Note");
    private readonly TextBlock privacyHead = Parts.Text("", "BodyStrongTextBlockStyle");
    private readonly ToggleSwitch hides = new() { OnContent = null, OffContent = null };
    private readonly TextBlock hidesName = Parts.Text("", "BodyTextBlockStyle");
    private readonly TextBlock note = Parts.Text("", "Note");
    private readonly Button save = Wide();
    private readonly Button saveAll = Wide();
    private readonly Button copy = Wide();
    private readonly Button share = Wide();
    private readonly RecapShare sharing;

    private readonly Action<object> send;
    private RecapView? told;
    private string drawn = "";
    private string chosen = "";
    private string typed = "";
    private bool telling;
    private bool busy;
    private bool gone;
    private int saying;

    /// <param name="send">Takes a command for the core.</param>
    /// <param name="closed">Called when the window is closed.</param>
    public RecapWindow(Action<object> send, Action closed)
    {
        this.send = send;
        sharing = new RecapShare(window);
        if (MicaController.IsSupported())
        {
            window.SystemBackdrop = new MicaBackdrop();
        }
        else
        {
            root.Style = Parts.Look("Solid");
        }
        Lay();
        Listen();
        window.Closed += (_, _) =>
        {
            gone = true;
            RecapShare.Forget();
            closed();
        };
        window.Content = root;
        window.AppWindow.SetIcon(Path.Combine(AppContext.BaseDirectory, "Pulse.ico"));
        Size();
    }

    public void Show()
    {
        window.Activate();
        if (window.AppWindow.Presenter is OverlappedPresenter { State: OverlappedPresenterState.Minimized } held)
        {
            held.Restore();
        }
    }

    public void Close()
    {
        if (!gone)
        {
            window.Close();
        }
    }

    private void Size()
    {
        var area = DisplayArea.GetFromWindowId(window.AppWindow.Id, DisplayAreaFallback.Primary).WorkArea;
        var scale = SettingsWindow.Scale(window);
        var width = (int)Math.Min(940 * scale, area.Width);
        var height = (int)Math.Min(800 * scale, area.Height);
        window.AppWindow.MoveAndResize(new RectInt32(
            area.X + (area.Width - width) / 2, area.Y + (area.Height - height) / 2, width, height));
        if (window.AppWindow.Presenter is OverlappedPresenter presenter)
        {
            presenter.PreferredMinimumWidth = (int)Math.Min(Narrowest * scale, area.Width);
            presenter.PreferredMinimumHeight = (int)Math.Min(Lowest * scale, area.Height);
        }
    }

    private static Button Chevron(string glyph) => new()
    {
        Content = new FontIcon { Glyph = glyph, FontSize = 14 },
        Width = 32,
        Height = 40,
        Padding = new Thickness(0),
        VerticalAlignment = VerticalAlignment.Center,
    };

    private static Button Wide() => new() { HorizontalAlignment = HorizontalAlignment.Stretch };

    private void Lay()
    {
        cards.Margin = new Thickness(16);
        cards.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        cards.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        cards.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        cards.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        cards.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        Grid.SetColumn(shown, 1);
        Grid.SetColumn(next, 2);
        cards.Children.Add(previous);
        cards.Children.Add(shown);
        cards.Children.Add(next);
        caption.HorizontalAlignment = HorizontalAlignment.Center;
        var below = new StackPanel { Spacing = 6, Margin = new Thickness(0, 12, 0, 0) };
        below.Children.Add(dots);
        below.Children.Add(caption);
        Grid.SetRow(below, 1);
        Grid.SetColumnSpan(below, 3);
        cards.Children.Add(below);

        foreach (var line in new[] { stateHeading, stateDetail, step })
        {
            line.TextAlignment = TextAlignment.Center;
            line.TextWrapping = TextWrapping.Wrap;
        }
        state.Children.Add(progress);
        state.Children.Add(stateHeading);
        state.Children.Add(step);
        state.Children.Add(stateDetail);
        state.Children.Add(stateButton);
        stage.Children.Add(cards);
        stage.Children.Add(state);

        var turn = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
        turn.Children.Add(earlier);
        turn.Children.Add(later);

        var sum = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
        var dollar = Parts.Text("$", "BodyTextBlockStyle");
        dollar.VerticalAlignment = VerticalAlignment.Center;
        sum.Children.Add(dollar);
        sum.Children.Add(price);
        priceNote.TextWrapping = TextWrapping.Wrap;

        var hiding = new Grid { ColumnSpacing = 8 };
        hiding.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        hiding.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        hidesName.TextWrapping = TextWrapping.Wrap;
        hidesName.VerticalAlignment = VerticalAlignment.Center;
        hides.MinWidth = 0;
        Grid.SetColumn(hides, 1);
        hiding.Children.Add(hidesName);
        hiding.Children.Add(hides);

        var settings = new StackPanel { Spacing = 22 };
        settings.Children.Add(Group(periodHead, kinds, periods, turn));
        settings.Children.Add(Group(priceHead, sum, priceNote));
        settings.Children.Add(Group(privacyHead, hiding));

        var buttons = new Grid { ColumnSpacing = 8, RowSpacing = 8 };
        buttons.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        buttons.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        buttons.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        buttons.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        Grid.SetColumn(saveAll, 1);
        Grid.SetRow(copy, 1);
        Grid.SetColumn(share, 1);
        Grid.SetRow(share, 1);
        share.Visibility = RecapShare.Supported ? Visibility.Visible : Visibility.Collapsed;
        buttons.Children.Add(save);
        buttons.Children.Add(saveAll);
        buttons.Children.Add(copy);
        buttons.Children.Add(share);
        var foot = new StackPanel { Spacing = 8 };
        note.TextWrapping = TextWrapping.Wrap;
        foot.Children.Add(note);
        foot.Children.Add(buttons);

        var side = new Grid { Padding = new Thickness(18), RowSpacing = 18 };
        side.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        side.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        side.Children.Add(new ScrollViewer { Content = settings });
        Grid.SetRow(foot, 1);
        side.Children.Add(foot);

        root.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        root.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        root.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(280) });
        var divider = new Border { Style = Parts.Look("Divider"), Width = 1, Height = double.NaN };
        Grid.SetColumn(divider, 1);
        Grid.SetColumn(side, 2);
        root.Children.Add(easel);
        root.Children.Add(stage);
        root.Children.Add(divider);
        root.Children.Add(side);
    }

    private static StackPanel Group(params UIElement[] parts)
    {
        var group = new StackPanel { Spacing = 8 };
        foreach (var part in parts)
        {
            group.Children.Add(part);
        }
        return group;
    }

    private void Command(string id, string value) => send(new { @do = "recap", id, value });

    private void Listen()
    {
        previous.Click += (_, _) => Step(-1);
        next.Click += (_, _) => Step(1);
        earlier.Click += (_, _) => Command("period", told?.Earlier ?? "");
        later.Click += (_, _) => Command("period", told?.Later ?? "");
        kinds.SelectionChanged += (_, _) =>
        {
            if (!telling && told is not null && kinds.SelectedIndex >= 0 && kinds.SelectedIndex < told.Kinds.Count)
            {
                Command("kind", told.Kinds[kinds.SelectedIndex].Id);
            }
        };
        periods.SelectionChanged += (_, _) =>
        {
            if (!telling && told is not null && periods.SelectedIndex >= 0 && periods.SelectedIndex < told.Periods.Count)
            {
                Command("period", told.Periods[periods.SelectedIndex].Id);
            }
        };
        price.KeyDown += (_, key) =>
        {
            if (key.Key == VirtualKey.Enter)
            {
                Price();
            }
        };
        price.LostFocus += (_, _) => Price();
        hides.Toggled += (_, _) =>
        {
            if (!telling)
            {
                Command("hide", hides.IsOn ? "on" : "off");
            }
        };
        stateButton.Click += (_, _) =>
        {
            Command(told?.State == "failed" ? "retry" : "turnOn", "");
        };
        root.KeyDown += (_, key) =>
        {
            // In a field or a list the arrows are its own.
            if (FocusManager.GetFocusedElement(root.XamlRoot) is TextBox or ComboBox or ComboBoxItem or RadioButton)
            {
                return;
            }
            if (key.Key is VirtualKey.Left or VirtualKey.Right)
            {
                Step(key.Key == VirtualKey.Left ? -1 : 1);
                key.Handled = true;
            }
        };
        save.Click += async (_, _) => await Export(SaveOne);
        saveAll.Click += async (_, _) => await Export(SaveEvery);
        copy.Click += async (_, _) => await Export(CopyOne);
        share.Click += async (_, _) => await Export(ShareOne);
    }

    private void Price()
    {
        if (!telling && price.Text != typed)
        {
            typed = price.Text;
            Command("price", price.Text);
        }
    }

    // ---- What Pulse says

    public void Tell(RecapView now)
    {
        if (gone)
        {
            return;
        }
        told = now;
        telling = true;
        window.Title = now.Title;
        var words = now.Labels;
        periodHead.Text = words.Period;
        priceHead.Text = words.Price;
        priceNote.Text = words.PriceNote;
        privacyHead.Text = words.Privacy;
        hidesName.Text = words.HideProjects;
        AutomationProperties.SetName(hides, words.HideProjects);
        AutomationProperties.SetName(price, words.Price);
        AutomationProperties.SetName(periods, words.Period);
        Name(previous, words.Previous);
        Name(next, words.Next);
        Name(earlier, words.Earlier);
        Name(later, words.Later);
        save.Content = words.Save;
        saveAll.Content = words.SaveAll;
        copy.Content = words.Copy;
        share.Content = words.Share;

        var names = now.Kinds.Select(kind => kind.Name).ToList();
        if (!kinds.Items.OfType<string>().SequenceEqual(names))
        {
            kinds.Items.Clear();
            foreach (var name in names)
            {
                kinds.Items.Add(name);
            }
        }
        kinds.SelectedIndex = now.Kinds.FindIndex(kind => kind.Id == now.Kind);

        // Names alone, which the list makes as they are scrolled to: a few years of days are
        // thousands of them.
        var listed = now.Periods.Select(period => period.Name).ToList();
        if (!periods.Items.OfType<string>().SequenceEqual(listed))
        {
            periods.Items.Clear();
            foreach (var name in listed)
            {
                periods.Items.Add(name);
            }
        }
        periods.SelectedIndex = now.Periods.FindIndex(period => period.Id == now.Period);
        earlier.IsEnabled = now.Earlier.Length > 0;
        later.IsEnabled = now.Later.Length > 0;
        if (price.FocusState == FocusState.Unfocused)
        {
            price.Text = now.Price;
            typed = now.Price;
        }
        hides.IsOn = now.Hides;
        telling = false;

        var ready = now.State == "ready" && now.Cards.Count > 0;
        cards.Visibility = ready ? Visibility.Visible : Visibility.Collapsed;
        state.Visibility = ready ? Visibility.Collapsed : Visibility.Visible;
        progress.Visibility = now.State == "loading" ? Visibility.Visible : Visibility.Collapsed;
        progress.IsIndeterminate = now.Progress is null;
        progress.Value = now.Progress ?? 0;
        Say(stateHeading, now.Heading);
        Say(step, now.Step);
        Say(stateDetail, now.Detail);
        stateButton.Content = now.Button;
        stateButton.Visibility = now.Button.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
        Turn();
    }

    private static void Name(Button button, string name)
    {
        AutomationProperties.SetName(button, name);
        ToolTipService.SetToolTip(button, name);
    }

    private static void Say(TextBlock line, string text)
    {
        line.Text = text;
        line.Visibility = text.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
    }

    private int At()
    {
        var at = told?.Cards.FindIndex(card => card.Id == chosen) ?? -1;
        return Math.Max(at, 0);
    }

    private void Step(int by)
    {
        if (told is null || busy)
        {
            return;
        }
        var at = At() + by;
        if (at >= 0 && at < told.Cards.Count)
        {
            chosen = told.Cards[at].Id;
            Turn();
        }
    }

    /// <summary>Puts the chosen card on the stage.</summary>
    private void Turn()
    {
        if (busy)
        {
            return;
        }
        var all = told?.State == "ready" ? told.Cards : new List<RecapCard>();
        save.IsEnabled = saveAll.IsEnabled = copy.IsEnabled = share.IsEnabled = all.Count > 0;
        if (all.Count == 0)
        {
            shown.Child = null;
            drawn = "";
            return;
        }
        var at = At();
        var card = all[at];
        chosen = card.Id;
        var now = JsonSerializer.Serialize(card);
        if (now != drawn)
        {
            drawn = now;
            shown.Child = RecapCards.Draw(card);
        }
        previous.IsEnabled = at > 0;
        next.IsEnabled = at < all.Count - 1;
        caption.Text = card.Caption;
        dots.Children.Clear();
        for (var dot = 0; dot < all.Count; dot++)
        {
            dots.Children.Add(new Microsoft.UI.Xaml.Shapes.Ellipse
            {
                Width = 6,
                Height = 6,
                Style = Parts.Look(dot == at ? "PlainMark" : "QuietMark"),
            });
        }
    }

    // ---- Pictures

    private async Task Export(Func<RecapView, Task<string>> picture)
    {
        if (told is not { State: "ready", Cards.Count: > 0 } now || busy)
        {
            return;
        }
        busy = true;
        save.IsEnabled = saveAll.IsEnabled = copy.IsEnabled = share.IsEnabled = false;
        string said;
        try
        {
            said = await picture(now);
        }
        catch (Exception)
        {
            // A folder that can't be written, or a clipboard another program holds.
            said = now.Labels.Failed;
        }
        busy = false;
        if (gone)
        {
            return;
        }
        Turn();
        note.Text = said;
        var mine = ++saying;
        await Task.Delay(3000);
        if (mine == saying && !gone)
        {
            note.Text = "";
        }
    }

    private async Task<string> SaveOne(RecapView now)
    {
        var card = now.Cards[At()];
        return await RecapPictures.Save(window, card, await Picture(card)) ? now.Labels.Saved : "";
    }

    private async Task<string> SaveEvery(RecapView now)
    {
        var folder = await RecapPictures.Folder(window);
        if (folder is null)
        {
            return "";
        }
        foreach (var card in now.Cards)
        {
            await RecapPictures.Write(folder, card.File, await Picture(card));
        }
        return now.Labels.Saved;
    }

    private async Task<string> CopyOne(RecapView now)
    {
        await RecapPictures.Copy(await Picture(now.Cards[At()]));
        return now.Labels.Copied;
    }

    /// <summary>Opens the share sheet, which says the rest itself.</summary>
    private async Task<string> ShareOne(RecapView now)
    {
        var card = now.Cards[At()];
        var picture = await Picture(card);
        if (!gone)
        {
            await sharing.Show(now.Title, card.File, picture);
        }
        return "";
    }

    /// <summary>A card as pixels. It is drawn at its own size and not at that of the stage, which would
    /// enlarge a small picture. Only what is in a window can be drawn.</summary>
    private async Task<RecapPicture> Picture(RecapCard card)
    {
        var page = RecapCards.Draw(card);
        Canvas.SetLeft(page, -20000);
        easel.Children.Add(page);
        try
        {
            // Laid out, and drawn once.
            await Task.Delay(150);
            page.UpdateLayout();
            return await RecapPictures.Draw(page);
        }
        finally
        {
            easel.Children.Remove(page);
        }
    }

    /// <summary>Every card of what is shown now, into a folder, for checking the design.</summary>
    public async Task Shoot(string folder)
    {
        if (told is not { } now)
        {
            return;
        }
        busy = true;
        foreach (var card in now.Cards)
        {
            var picture = await Picture(card);
            var name = card.File.StartsWith("pulse-", StringComparison.Ordinal) ? card.File[6..] : card.File;
            // A day's files are named by its date alone, which says nothing here.
            if (now.Kind == "day")
            {
                name = name.Replace("recap-", "recap-day-", StringComparison.Ordinal);
            }
            await RecapPictures.Write(Path.Combine(folder, name), picture);
        }
        busy = false;
        Turn();
    }

    /// <summary>The window itself.</summary>
    public Task ShootWindow(string file)
    {
        // Mica is not in a picture of the window.
        root.Style = Parts.Look("Solid");
        return SettingsWindow.Save(file, root);
    }

    public RecapView? Told => told;
}
