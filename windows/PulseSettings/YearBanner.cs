using System;
using Microsoft.UI;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace Pulse.Settings;

/// <summary>
/// The way into the year in review, above every page while it is offered (YearRecapBanner.swift). Lime, which
/// nothing else in this window is, in light and in dark.
/// </summary>
internal sealed class YearBanner
{
    private readonly TextBlock title = Parts.Text("", "BodyStrongTextBlockStyle");
    private readonly TextBlock text = Parts.Text("", "BodyTextBlockStyle");
    private readonly TextBlock playName = Parts.Text("", "BodyStrongTextBlockStyle");
    private readonly Button play = new() { VerticalAlignment = VerticalAlignment.Center };
    private readonly Button close = new() { VerticalAlignment = VerticalAlignment.Center, Padding = new Thickness(8) };

    public Border Element { get; } = new()
    {
        RequestedTheme = ElementTheme.Light,
        Background = Kit.Brush(Kit.Lime),
        CornerRadius = new CornerRadius(8),
        Padding = new Thickness(18, 14, 12, 14),
        Margin = new Thickness(36, 16, 36, 0),
        Visibility = Visibility.Collapsed,
    };

    public YearBanner(Action<object> send)
    {
        title.FontSize = 17;
        title.FontWeight = FontWeights.ExtraBold;
        title.Foreground = Kit.Brush(Kit.Ink);
        text.Foreground = Kit.Brush(Kit.LimeInk);
        text.TextWrapping = TextWrapping.Wrap;
        playName.Foreground = Kit.Brush(Kit.Lime);

        var name = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8 };
        name.Children.Add(new FontIcon { Glyph = "\uE768", FontSize = 14, Foreground = Kit.Brush(Kit.Lime) });
        name.Children.Add(playName);
        play.Content = name;
        play.Padding = new Thickness(16, 7, 16, 8);
        play.CornerRadius = new CornerRadius(17);
        Fill(play, Kit.Brush(Kit.Ink), Kit.Brush(Kit.BodyInk));
        play.Click += (_, _) => send(new { @do = "yearRecap", id = "open", value = "" });
        close.Content = new FontIcon { Glyph = "\uE711", FontSize = 12, Foreground = Kit.Brush(Kit.LimeInk) };
        Fill(close, new SolidColorBrush(Colors.Transparent), Kit.Brush(Kit.Ink, 0.1));
        close.Click += (_, _) => send(new { @do = "yearRecap", id = "dismiss", value = "" });

        var words = new StackPanel { Spacing = 2, VerticalAlignment = VerticalAlignment.Center };
        words.Children.Add(title);
        words.Children.Add(text);
        var line = new Grid { ColumnSpacing = 14 };
        line.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        line.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        line.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        line.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        line.Children.Add(new FontIcon { Glyph = "\uE787", FontSize = 24, Foreground = Kit.Brush(Kit.Ink) });
        Grid.SetColumn(words, 1);
        Grid.SetColumn(play, 2);
        Grid.SetColumn(close, 3);
        line.Children.Add(words);
        line.Children.Add(play);
        line.Children.Add(close);
        Element.Child = line;
    }

    public void Tell(YearOffer? offer)
    {
        Element.Visibility = offer is { Banner: true } ? Visibility.Visible : Visibility.Collapsed;
        if (offer is null)
        {
            return;
        }
        title.Text = offer.Title;
        text.Text = offer.Text;
        playName.Text = offer.Play;
        AutomationProperties.SetName(play, $"{offer.Play}, {offer.Title}");
        AutomationProperties.SetName(close, offer.Close);
        ToolTipService.SetToolTip(close, offer.Close);
    }

    /// <summary>The button's own colours, also under the pointer.</summary>
    private static void Fill(Button button, Brush usual, Brush over)
    {
        var none = new SolidColorBrush(Colors.Transparent);
        button.Resources["ButtonBackground"] = usual;
        button.Resources["ButtonBackgroundPointerOver"] = over;
        button.Resources["ButtonBackgroundPressed"] = over;
        foreach (var edge in new[] { "ButtonBorderBrush", "ButtonBorderBrushPointerOver", "ButtonBorderBrushPressed" })
        {
            button.Resources[edge] = none;
        }
    }
}
