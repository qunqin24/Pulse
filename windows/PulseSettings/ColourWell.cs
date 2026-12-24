using System;
using System.Collections.Generic;
using System.Globalization;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Windows.UI;

namespace Pulse.Settings;

/// <summary>A button that shows a colour and opens a picker for another, with a few to start from.</summary>
internal sealed class ColourWell
{
    private readonly Action<string> set;
    private readonly Border shown = Swatch();
    private readonly ColorPicker picker = new()
    {
        IsAlphaEnabled = false,
        IsMoreButtonVisible = true,
    };
    private string now = "";

    public DropDownButton Button { get; }

    /// <param name="suggestions">Colours to choose without the picker.</param>
    /// <param name="set">Receives the chosen colour as "#RRGGBB".</param>
    public ColourWell(IEnumerable<Choice> suggestions, Action<string> set)
    {
        this.set = set;
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
        var inside = new StackPanel { Spacing = 12 };
        inside.Children.Add(row);
        inside.Children.Add(picker);
        var flyout = new Flyout { Content = inside };
        foreach (var suggestion in suggestions)
        {
            var colour = suggestion.Id;
            var swatch = Swatch();
            swatch.Background = new SolidColorBrush(Read(colour));
            var button = new Button { Content = swatch, Padding = new Thickness(6) };
            AutomationProperties.SetName(button, suggestion.Name);
            button.Click += (_, _) =>
            {
                picker.Color = Read(colour);
                flyout.Hide();
            };
            row.Children.Add(button);
        }
        // Once, when a colour has been settled on: every step of a drag would be saved otherwise.
        flyout.Closed += (_, _) =>
        {
            var chosen = Written(picker.Color);
            if (chosen != now)
            {
                this.set(chosen);
            }
        };
        flyout.Opening += (_, _) => picker.Color = Read(now);
        Button = new DropDownButton { Content = shown, Flyout = flyout };
    }

    public void Tell(Option told)
    {
        now = told.Value;
        shown.Background = new SolidColorBrush(Read(now));
        Button.IsEnabled = told.Enabled;
        AutomationProperties.SetName(Button, $"{told.Name} {told.Value}");
    }

    private static Border Swatch() => new() { Width = 36, Height = 18, CornerRadius = new CornerRadius(4) };

    /// <summary>The core has checked that it is "#RRGGBB".</summary>
    private static Color Read(string text)
    {
        var value = uint.Parse(text.AsSpan(1), NumberStyles.HexNumber, CultureInfo.InvariantCulture);
        return Color.FromArgb(255, (byte)(value >> 16), (byte)(value >> 8), (byte)value);
    }

    private static string Written(Color colour) => $"#{colour.R:X2}{colour.G:X2}{colour.B:X2}";
}
