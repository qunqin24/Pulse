using System;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;

namespace Pulse.Settings;

/// <summary>What the pages are put together from.</summary>
internal static class Parts
{
    /// <summary>A style of this program's (App.xaml) or of WinUI's own.</summary>
    public static Style Look(string name) => (Style)Application.Current.Resources[name];

    public static TextBlock Text(string text, string look) => new() { Text = text, Style = Look(look) };

    /// <summary>An icon, a name with a note under it, and a control on the right.</summary>
    public static Grid Line(FrameworkElement? icon, string name, string? note, FrameworkElement? control)
    {
        var words = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
        var title = Text(name, "BodyTextBlockStyle");
        title.TextWrapping = TextWrapping.Wrap;
        words.Children.Add(title);
        if (note is not null)
        {
            words.Children.Add(Text(note, "Note"));
        }
        var line = new Grid { ColumnSpacing = 16 };
        line.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        line.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        line.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        if (icon is not null)
        {
            icon.VerticalAlignment = VerticalAlignment.Center;
            line.Children.Add(icon);
        }
        else
        {
            line.ColumnDefinitions[0].Width = new GridLength(0);
            line.ColumnSpacing = 0;
        }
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

    /// <summary>A page: its name, whatever stays at the top, and a list that scrolls.</summary>
    public static Grid Page(TextBlock title, FrameworkElement? top, StackPanel list)
    {
        var head = new StackPanel { Spacing = 16, Margin = new Thickness(36, 24, 36, 12) };
        head.Children.Add(title);
        if (top is not null)
        {
            head.Children.Add(top);
        }
        list.Spacing = 4;
        list.Padding = new Thickness(36, 4, 36, 24);
        var scroll = new ScrollViewer { Content = list };
        Grid.SetRow(scroll, 1);
        var page = new Grid();
        page.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        page.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        page.Children.Add(head);
        page.Children.Add(scroll);
        return page;
    }
}

/// <summary>A switch that tells the user's changes apart from what Pulse says.</summary>
internal sealed class Choice
{
    private bool known;

    // The words beside a switch would be in the language of Windows, not of Pulse.
    public ToggleSwitch Toggle { get; } = new() { OnContent = "", OffContent = "", MinWidth = 0 };

    public Choice(bool on, Action<bool> choose)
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
