using System;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace Pulse.Settings;

/// <summary>What the pages are put together from.</summary>
internal static class Parts
{
    /// <summary>A style of this program's (App.xaml) or of WinUI's own.</summary>
    public static Style Look(string name) => (Style)Application.Current.Resources[name];

    /// <summary>The font chosen in the settings, or null for the one of Windows. Set before anything is made.</summary>
    public static FontFamily? Face
    {
        get => face;
        set
        {
            face = value;
            if (value is not null)
            {
                Application.Current.Resources["ContentControlThemeFontFamily"] = value;
            }
        }
    }

    private static FontFamily? face;

    public static TextBlock Text(string text, string look)
    {
        var block = new TextBlock { Text = text, Style = Look(look) };
        if (face is not null)
        {
            block.FontFamily = face;
        }
        return block;
    }

    /// <summary>What a group of settings is about, above its card.</summary>
    public static TextBlock Heading(string text)
    {
        var heading = Text(text, "BodyStrongTextBlockStyle");
        heading.Margin = new Thickness(0, 20, 0, 4);
        return heading;
    }

    /// <summary>An icon, a name with a note under it, and a control on the right.</summary>
    public static Grid Line(FrameworkElement icon, TextBlock name, TextBlock note, FrameworkElement? control)
    {
        var words = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
        words.Children.Add(name);
        words.Children.Add(note);
        var line = new Grid { ColumnSpacing = 16 };
        line.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        line.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        line.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        icon.VerticalAlignment = VerticalAlignment.Center;
        line.Children.Add(icon);
        Grid.SetColumn(words, 1);
        line.Children.Add(words);
        if (control is not null)
        {
            control.VerticalAlignment = VerticalAlignment.Center;
            Grid.SetColumn(control, 2);
            line.Children.Add(control);
        }
        return line;
    }

    public static Border Card(UIElement content, Thickness padding) => new()
    {
        Style = Look("Card"),
        Padding = padding,
        Child = content,
    };

    /// <summary>A page: its name, which stays at the top, and the groups under it, which scroll.</summary>
    public static Grid Page(FrameworkElement title, params UIElement[] groups)
    {
        title.Margin = new Thickness(36, 24, 36, 12);
        var list = new StackPanel { Padding = new Thickness(36, 4, 36, 24) };
        foreach (var group in groups)
        {
            list.Children.Add(group);
        }
        var scroll = new ScrollViewer { Content = list };
        Grid.SetRow(scroll, 1);
        var page = new Grid();
        page.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        page.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        page.Children.Add(title);
        page.Children.Add(scroll);
        return page;
    }
}

/// <summary>A switch that tells the user's changes apart from what Pulse says.</summary>
internal sealed class Switch
{
    private bool known;

    // The words beside a switch would be in the language of Windows, not of Pulse.
    public ToggleSwitch Toggle { get; } = new() { OnContent = "", OffContent = "", MinWidth = 0 };

    public Switch(bool on, Action<bool> choose)
    {
        Tell(on);
        Toggle.Toggled += (_, _) =>
        {
            if (Toggle.IsOn != known)
            {
                known = Toggle.IsOn;
                choose(known);
            }
        };
    }

    public void Tell(bool on)
    {
        known = on;
        Toggle.IsOn = on;
    }

    public void Name(string name) => AutomationProperties.SetName(Toggle, name);
}
