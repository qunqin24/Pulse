using System;
using System.Linq;
using System.Runtime.InteropServices;
using System.Threading.Tasks;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Windows.ApplicationModel.DataTransfer;
using Windows.Storage.Pickers;
using Windows.System;

namespace Pulse.Settings;

/// <summary>
/// One setting: an icon, its name with a note under it, and its control on the right. It stays the same
/// element while its texts and its value change, so that a control in use is not replaced.
/// </summary>
internal sealed class OptionRow
{
    private const double ControlWidth = 200;

    private readonly Action<object> send;
    private readonly TextBlock name = Parts.Text("", "BodyTextBlockStyle");
    private readonly TextBlock note = Parts.Text("", "Note");
    private readonly Switch? toggle;
    private readonly ComboBox? list;
    private readonly TextBox? field;
    private readonly TextBlock? before;
    private readonly TextBlock? after;
    private readonly HyperlinkButton? link;
    private readonly TextBlock? code;
    private readonly TextBlock? said;
    private readonly Button? first;
    private readonly Button? second;
    private readonly ColourWell? well;
    private readonly ShortcutField? shortcut;
    private readonly ComboBox? fromHour;
    private readonly ComboBox? toHour;
    private bool filling;
    private Option now;

    public Grid Element { get; }

    /// <summary>Two pictures speak of the same row when this is the same.</summary>
    public static string Key(Option option) => $"{option.Kind} {option.Id} {option.Account} {option.Icon}";

    public OptionRow(Option option, Action<object> send)
    {
        this.send = send;
        now = option;
        name.TextWrapping = TextWrapping.Wrap;
        FrameworkElement? control = null;
        switch (option.Kind)
        {
            case "switch":
                toggle = new Switch(On(option), on => Set(on ? "on" : "off"));
                control = toggle.Toggle;
                break;
            case "confirm":
                toggle = new Switch(On(option), on =>
                {
                    if (on)
                    {
                        // Off again until the question has been answered.
                        toggle!.Tell(false);
                        _ = Ask();
                    }
                    else
                    {
                        Set("off");
                    }
                });
                control = toggle.Toggle;
                break;
            case "span":
                fromHour = Hour();
                toHour = Hour();
                var dash = Parts.Text("–", "BodyTextBlockStyle");
                dash.VerticalAlignment = VerticalAlignment.Center;
                var span = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
                span.Children.Add(fromHour);
                span.Children.Add(dash);
                span.Children.Add(toHour);
                control = span;
                break;
            case "choice":
                var menu = new ComboBox { MinWidth = ControlWidth, MaxWidth = 280 };
                menu.SelectionChanged += (_, _) =>
                {
                    if (menu.SelectedItem is ComboBoxItem { Tag: string chosen } && chosen != now.Value)
                    {
                        Set(chosen);
                    }
                };
                control = list = menu;
                break;
            case "text":
                var box = new TextBox { Width = ControlWidth, IsSpellCheckEnabled = false, Text = option.Value };
                box.LostFocus += (_, _) =>
                {
                    Write(box.Text);
                    if (box.Text.Trim() == "")
                    {
                        // An empty name is the provider's own again, which Pulse says.
                        box.Text = now.Value;
                    }
                };
                box.KeyDown += (_, pressed) =>
                {
                    if (pressed.Key == VirtualKey.Enter)
                    {
                        pressed.Handled = true;
                        Write(box.Text);
                    }
                };
                control = field = box;
                if (option.Choices.Count > 0)
                {
                    // "1 USD = [7.12] CNY"
                    box.Width = 100;
                    before = Parts.Text("", "BodyTextBlockStyle");
                    after = Parts.Text("", "BodyTextBlockStyle");
                    before.VerticalAlignment = after.VerticalAlignment = VerticalAlignment.Center;
                    var line = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
                    line.Children.Add(before);
                    line.Children.Add(box);
                    line.Children.Add(after);
                    control = line;
                }
                break;
            case "button":
                first = new Button { MinWidth = 80 };
                first.Click += (_, _) => Press(0);
                control = first;
                break;
            case "value":
                said = Parts.Text("", "Note");
                said.IsTextSelectionEnabled = true;
                said.VerticalAlignment = VerticalAlignment.Center;
                control = said;
                break;
            case "link":
                link = new HyperlinkButton();
                control = link;
                break;
            case "order":
                first = new Button { Content = Marks.Draw("line-chevron-up", 16), Padding = new Thickness(8) };
                second = new Button { Content = Marks.Draw("line-chevron-down", 16), Padding = new Thickness(8) };
                first.Click += (_, _) => Press(0);
                second.Click += (_, _) => Press(1);
                var pair = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 4 };
                pair.Children.Add(first);
                pair.Children.Add(second);
                control = pair;
                break;
            case "code":
                code = Parts.Text("", "BodyStrongTextBlockStyle");
                code.FontFamily = new FontFamily("Consolas");
                code.IsTextSelectionEnabled = true;
                code.VerticalAlignment = VerticalAlignment.Center;
                first = new Button();
                second = new Button();
                first.Click += (_, _) => Copy(now.Value);
                second.Click += (_, _) => Press(1);
                var beside = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
                beside.Children.Add(code);
                beside.Children.Add(first);
                beside.Children.Add(second);
                control = beside;
                break;
            case "copy":
                var copy = new Button { MinWidth = 80 };
                copy.Click += (_, _) =>
                {
                    if (Copy(now.Value))
                    {
                        copy.Content = now.Choices[1].Name;
                    }
                };
                control = first = copy;
                break;
            case "folder":
                first = new Button { MinWidth = 80 };
                first.Click += (_, _) => _ = Choose();
                control = first;
                break;
            case "shortcut":
                shortcut = new ShortcutField(option, Set, on => send(new { @do = "recording", on }));
                control = shortcut.Element;
                break;
            case "colour":
                well = new ColourWell(option.Choices, Set);
                control = well.Button;
                break;
        }
        Element = Parts.Line(Marks.Draw(option.Icon, 20), name, note, control);
        Element.Padding = new Thickness(16, 10, 16, 10);
        Element.MinHeight = 56;
        Tell(option);
    }

    public void Tell(Option told)
    {
        var earlier = now;
        now = told;
        name.Text = told.Name;
        note.Text = told.Note ?? "";
        note.Visibility = told.Note is null ? Visibility.Collapsed : Visibility.Visible;
        if (toggle is not null)
        {
            toggle.Tell(On(told));
            toggle.Name(told.Name);
            toggle.Toggle.IsEnabled = told.Enabled;
        }
        if (list is not null)
        {
            if (list.Items.Count == 0 || !told.Choices.SequenceEqual(earlier.Choices))
            {
                list.Items.Clear();
                foreach (var choice in told.Choices)
                {
                    list.Items.Add(new ComboBoxItem { Content = choice.Name, Tag = choice.Id });
                }
            }
            list.SelectedItem = list.Items.OfType<ComboBoxItem>().FirstOrDefault(item => (string)item.Tag == told.Value);
            AutomationProperties.SetName(list, told.Name);
            list.IsEnabled = told.Enabled;
        }
        if (field is not null)
        {
            // What is being typed stays.
            if (field.FocusState == FocusState.Unfocused)
            {
                field.Text = told.Value;
            }
            AutomationProperties.SetName(field, told.Name);
            field.IsEnabled = told.Enabled;
            if (before is not null && after is not null)
            {
                before.Text = told.Choices[0].Name;
                after.Text = told.Choices[1].Name;
                field.PlaceholderText = told.Choices[2].Name;
            }
        }
        if (fromHour is not null && toHour is not null)
        {
            var hours = told.Value.Split('-');
            filling = true;
            Fill(fromHour, told, earlier, hours[0]);
            Fill(toHour, told, earlier, hours[^1]);
            filling = false;
        }
        if (said is not null)
        {
            said.Text = told.Value;
        }
        well?.Tell(told);
        shortcut?.Tell(told);
        if (link is not null)
        {
            link.Content = told.Choices[0].Name;
            link.NavigateUri = new Uri(told.Value);
            AutomationProperties.SetName(link, $"{told.Choices[0].Name} {told.Name}");
        }
        if (first is not null && second is null)
        {
            first.Content = told.Choices[0].Name;
            first.IsEnabled = told.Enabled;
            AutomationProperties.SetName(first, told.Name);
        }
        if (first is not null && second is not null && code is not null)
        {
            first.Content = told.Choices[0].Name;
            second.Content = told.Choices[1].Name;
            if (code.Text != told.Value)
            {
                // The note says that it has been copied.
                code.Text = told.Value;
                Copy(told.Value);
            }
        }
        else if (first is not null && second is not null)
        {
            Direction(first, told.Choices[0].Name, told.Value is not ("first" or "only"));
            Direction(second, told.Choices[1].Name, told.Value is not ("last" or "only"));
        }
    }

    /// <summary>Which of its controls has the focus, for <see cref="Focus"/>. None is -1.</summary>
    public int Focused()
    {
        var controls = Controls();
        return Array.FindIndex(controls, control => control.FocusState != FocusState.Unfocused);
    }

    public void Focus(int which)
    {
        var controls = Controls();
        var chosen = controls[which].IsEnabled ? controls[which] : controls.FirstOrDefault(control => control.IsEnabled);
        chosen?.Focus(FocusState.Programmatic);
    }

    private Control[] Controls() =>
        new Control?[] { toggle?.Toggle, fromHour, toHour, list, field, link, first, second, well?.Button, shortcut?.Keys, shortcut?.Remove }.OfType<Control>().ToArray();

    private static bool On(Option option) => option.Value == "on";

    private static void Direction(Button button, string says, bool enabled)
    {
        button.IsEnabled = enabled;
        AutomationProperties.SetName(button, says);
        ToolTipService.SetToolTip(button, says);
    }

    /// <summary>The question a switch asks before it is turned on: its title, its text and two buttons.</summary>
    internal static ContentDialog Confirmation(Option option, FrameworkElement beside)
    {
        var words = Parts.Text(option.Choices[1].Name, "BodyTextBlockStyle");
        words.TextWrapping = TextWrapping.Wrap;
        return new ContentDialog
        {
            XamlRoot = beside.XamlRoot,
            RequestedTheme = beside.ActualTheme,
            Title = option.Choices[0].Name,
            Content = words,
            PrimaryButtonText = option.Choices[2].Name,
            CloseButtonText = option.Choices[3].Name,
            // Enter must not agree to a risk.
            DefaultButton = ContentDialogButton.Close,
        };
    }

    private async Task Ask()
    {
        try
        {
            if (await Confirmation(now, Element).ShowAsync() == ContentDialogResult.Primary)
            {
                Set("confirmed");
            }
        }
        catch (COMException)
        {
            // Another question is already open, so this one is not agreed to.
        }
    }

    private ComboBox Hour()
    {
        var menu = new ComboBox { MinWidth = 90 };
        menu.SelectionChanged += (_, _) =>
        {
            if (!filling
                && fromHour?.SelectedItem is ComboBoxItem { Tag: string first }
                && toHour?.SelectedItem is ComboBoxItem { Tag: string end }
                && $"{first}-{end}" != now.Value)
            {
                Set($"{first}-{end}");
            }
        };
        return menu;
    }

    private static void Fill(ComboBox menu, Option told, Option earlier, string hour)
    {
        if (menu.Items.Count == 0 || !told.Choices.SequenceEqual(earlier.Choices))
        {
            menu.Items.Clear();
            foreach (var choice in told.Choices)
            {
                menu.Items.Add(new ComboBoxItem { Content = choice.Name, Tag = choice.Id });
            }
        }
        menu.SelectedItem = menu.Items.OfType<ComboBoxItem>().FirstOrDefault(item => (string)item.Tag == hour);
        AutomationProperties.SetName(menu, told.Name);
        menu.IsEnabled = told.Enabled;
    }

    /// <summary>The settings window, which a folder picker has to be told.</summary>
    internal static IntPtr Owner { get; set; }

    private async Task Choose()
    {
        var picker = new FolderPicker { SuggestedStartLocation = PickerLocationId.DocumentsLibrary };
        picker.FileTypeFilter.Add("*");
        WinRT.Interop.InitializeWithWindow.Initialize(picker, Owner);
        try
        {
            if (await picker.PickSingleFolderAsync() is { } folder)
            {
                Set(folder.Path);
            }
        }
        catch (COMException)
        {
            // The picker could not be shown; nothing is exported.
        }
    }

    private void Write(string text)
    {
        if (text.Trim() != now.Value)
        {
            Set(text);
        }
    }

    private void Press(int which)
    {
        // It may open a page in the browser, which only the window in front can let come forward.
        LetOthersForward();
        Set(now.Choices[which].Id);
    }

    internal static void LetOthersForward() => AllowSetForegroundWindow(AnyProgram);

    private const uint AnyProgram = uint.MaxValue;

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool AllowSetForegroundWindow(uint process);

    /// <summary>False when another program holds the clipboard.</summary>
    internal static bool Copy(string text)
    {
        var package = new DataPackage();
        package.SetText(text);
        try
        {
            Clipboard.SetContent(package);
            // Still there once this window is closed.
            Clipboard.Flush();
            return true;
        }
        catch (COMException)
        {
            // The text can be selected, or copied with the button once more.
            return false;
        }
    }

    private void Set(string value) => send(new { @do = "set", id = now.Id, account = now.Account, value });
}
